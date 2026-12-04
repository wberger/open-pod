// SPDX-License-Identifier: GPL-3.0-or-later
//! The simple and custom championships' saves: menu 40 loads one, menu 45 saves one after every
//! fourth race. The front end keeps the championship's own part of a save; the game reads and
//! writes the files and adds the cars' part: their damage, progress and setups.
//!
//! ```text
//! menu 40 ─ init (174): the slots' names ─ a slot (175): tried ─ Load (188) ─▶ menu 60
//! menu 60 ─ Save ─ menu 45 ─ init (177): the slots' names ─ a slot (176): a name ─ saved
//! ```

use open_pod_formats::championship_save::{
    self as save, ChampionshipSave, ChampionshipState, RacerRecord, SaveKind,
};
use open_pod_formats::menu::OptionKind;
use open_pod_formats::track::TrackDirection;
use open_pod_physics::{DamageMode, Difficulty, Gearbox};

use crate::championship::{ChampionshipKind, ChampionshipTrack, Standing, overall_order, score};
use crate::edit::{Edit, Ending, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::handlers::{DISABLED, Flow, SELECTABLE};
use crate::results::RaceResults;
use crate::time_attack::GameMode;

/// The save menu.
pub(crate) const SAVE_MENU: i32 = 45;

const INSTALLE_CHARGEMENT_CHAMPIONNAT: u16 = 174;
const CHOIX_SLOT_CHARGEMENT: u16 = 175;
const SAUVE_CHAMPIONNAT: u16 = 176;
const INSTALLE_SAUVEGARDE_CHAMPIONNAT: u16 = 177;
const CHARGE_CHAMPIONNAT: u16 = 188;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 5] = [
    INSTALLE_CHARGEMENT_CHAMPIONNAT,
    CHOIX_SLOT_CHARGEMENT,
    SAUVE_CHAMPIONNAT,
    INSTALLE_SAUVEGARDE_CHAMPIONNAT,
    CHARGE_CHAMPIONNAT,
];

/// Menu 40's Load button, and menu 45's way back.
const LOAD: usize = 17;
const BACK: usize = 16;
/// A track list's unused entries.
const NO_TRACK: i32 = -1;
/// Saves every fourth race.
const SAVE_EVERY: usize = 4;
/// The second player's gearbox byte, which a single-player championship leaves automatic.
const SECOND_GEARBOX: Gearbox = Gearbox::Automatic;

/// What the front end wants of the championship files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChampionshipRequest {
    /// The slots' saves, by file name, `None` for a slot without one, answered by
    /// [`FrontEnd::show_championship_slots`].
    Slots(Vec<String>),
    /// A save to be completed with the cars' part and written; a failure is answered by
    /// [`FrontEnd::championship_not_saved`].
    Save {
        /// The slot's file name.
        file: String,
        /// The championship's part.
        save: ChampionshipSave,
    },
    /// A save whose championship the front end took: the game takes the cars' part and
    /// answers with the last race's results, [`FrontEnd::championship_loaded`].
    Load(ChampionshipSave),
}

/// The championship files' state in the front end.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChampionshipFiles {
    /// The request not yet taken.
    request: Option<ChampionshipRequest>,
    /// The slots' saves, as last read.
    slots: Vec<Option<ChampionshipSave>>,
    /// The slot chosen.
    chosen: usize,
}

/// The file names of the 16 slots of a kind of championship.
fn file_names(kind: SaveKind) -> Vec<String> {
    (0..save::SLOTS).map(|slot| kind.file_name(slot)).collect()
}

/// The races' directions as the save keeps them: bit i, race i mirrored.
fn mirror_mask(tracks: &[ChampionshipTrack]) -> u16 {
    tracks
        .iter()
        .enumerate()
        .filter(|(_, race)| race.direction == TrackDirection::Mirrored)
        .fold(0, |mask, (race, _)| mask | 1 << race)
}

fn direction(mask: u16, race: usize) -> TrackDirection {
    if mask >> race & 1 == 0 {
        TrackDirection::Forward
    } else {
        TrackDirection::Mirrored
    }
}

impl FrontEnd {
    pub(crate) fn run_championship_files(&mut self, function: u16) -> Option<Flow> {
        match function {
            INSTALLE_CHARGEMENT_CHAMPIONNAT => self.init_load_menu(),
            CHOIX_SLOT_CHARGEMENT => self.try_slot(),
            CHARGE_CHAMPIONNAT => self.load_chosen(),
            INSTALLE_SAUVEGARDE_CHAMPIONNAT => self.init_save_menu(),
            SAUVE_CHAMPIONNAT => self.name_save(),
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// What the front end wants of the championship files, once.
    pub fn take_championship_request(&mut self) -> Option<ChampionshipRequest> {
        self.championship_files.request.take()
    }

    /// The slots' saves, read: menu 40 offers the named ones, menu 45 shows every slot's name.
    pub fn show_championship_slots(&mut self, saves: Vec<Option<ChampionshipSave>>) {
        let names: Vec<String> = saves
            .iter()
            .map(|save| save.as_ref().map(|s| s.name.clone()).unwrap_or_default())
            .collect();
        self.championship_files.slots = saves;
        match self.menu_id() {
            crate::championship::START => {
                for (slot, name) in names.into_iter().enumerate() {
                    let state = if name.is_empty() {
                        DISABLED
                    } else {
                        SELECTABLE
                    };
                    self.set_state(slot, state);
                    self.option_mut(slot).label.text = name;
                }
                let states = self.menus[self.current].options.iter().map(|o| o.state);
                self.focus = crate::handlers::first_focus(crate::championship::START, states);
            }
            SAVE_MENU => {
                for (slot, name) in names.into_iter().enumerate() {
                    if let OptionKind::EditBox(edit) = &mut self.option_mut(slot).kind {
                        edit.text = name;
                    }
                }
            }
            _ => {}
        }
    }

    /// The save could not be written: its slot's name goes.
    pub fn championship_not_saved(&mut self) {
        let slot = self.championship_files.chosen;
        if self.menu_id() == SAVE_MENU
            && let OptionKind::EditBox(edit) = &mut self.option_mut(slot).kind
        {
            edit.text.clear();
        }
    }

    /// The loaded championship's last race: its scores again, then the standings.
    pub fn championship_loaded(&mut self, results: RaceResults) {
        self.championship.scores = score(&results.rows);
        self.results = Some(results);
        self.enter(crate::championship::STANDINGS);
    }

    /// `INSTALLE_CHARGEMENT_CHAMPIONNAT`: the slots empty and disabled, Load too, until the names
    /// are read.
    fn init_load_menu(&mut self) {
        for slot in 0..save::SLOTS {
            self.set_state(slot, DISABLED);
            self.option_mut(slot).label.text.clear();
        }
        self.set_state(LOAD, DISABLED);
        // Split screen loads none: the lobby's Load does nothing (`MJ_CHOIX_LOAD`).
        if self.views == open_pod_physics::Views::Single {
            self.championship_files.request = Some(ChampionshipRequest::Slots(self.file_names()));
        }
    }

    /// A slot: tried; a save that loads makes Load usable and focused.
    fn try_slot(&mut self) {
        let slot = self.focus;
        self.championship_files.chosen = slot;
        if self.loadable(slot).is_some() {
            self.set_state(LOAD, SELECTABLE);
            self.focus_on(LOAD);
        }
    }

    /// `CHARGE_CHAMPIONNAT`: the chosen save taken; the game adds the cars' part.
    fn load_chosen(&mut self) {
        self.set_state(LOAD, DISABLED);
        let Some(save) = self.loadable(self.championship_files.chosen).cloned() else {
            return;
        };
        self.take_championship(&save);
        self.championship_files.request = Some(ChampionshipRequest::Load(save));
    }

    /// The slots' files of the championship's kind.
    fn file_names(&self) -> Vec<String> {
        file_names(self.championship.kind.save_kind())
    }

    /// A slot's save if the game would load it: named, its tracks listed, a race to come; mirrored
    /// races only with mirrored tracks unlocked.
    fn loadable(&self, slot: usize) -> Option<&ChampionshipSave> {
        let save = self.championship_files.slots.get(slot)?.as_ref()?;
        let state = &save.state;
        let races = state.races as usize;
        let tracks = state.tracks.get(..races)?;
        let listed = tracks
            .iter()
            .all(|&t| usize::try_from(t).is_ok_and(|t| t < self.catalog.tracks.len()));
        let fits = !save.name.is_empty()
            && (save.mirrored == 0 || self.mirrors_unlocked())
            && ChampionshipKind::from_mode(state.mode).is_some()
            && listed
            && (state.done as usize) < races
            && !save.racers.is_empty()
            && Difficulty::from_flag(state.difficulty).is_some()
            && DamageMode::from_code(state.damage).is_some();
        fits.then_some(save)
    }

    /// The save's championship becomes the front end's: tracks, races done, standings,
    /// options, the player's car, setups and gearbox.
    fn take_championship(&mut self, save: &ChampionshipSave) {
        let state = &save.state;
        self.mode = GameMode::Championship;
        self.one_player();
        if let Some(difficulty) = Difficulty::from_flag(state.difficulty) {
            self.settings.difficulty = difficulty;
        }
        if let Some(damage) = DamageMode::from_code(state.damage) {
            self.settings.damage = damage;
        }
        self.settings.opponents = u8::try_from(state.computers).unwrap_or_default();
        self.settings.players[0].clone_from(&save.racers[0].name);

        let championship = &mut self.championship;
        championship.kind = ChampionshipKind::from_mode(state.mode).unwrap_or_default();
        championship.tracks = state.tracks[..state.races as usize]
            .iter()
            .enumerate()
            .map(|(race, &track)| ChampionshipTrack {
                track: track as usize,
                direction: direction(save.mirrored, race),
            })
            .collect();
        championship.done = state.done as usize;
        championship.standings = save
            .racers
            .iter()
            .map(|r| Standing {
                name: r.name.clone(),
                points: r.points,
                time: r.time,
            })
            .collect();
        championship.overall = overall_order(&championship.standings, &[], championship.ranking);

        let player = &save.racers[0];
        if let Ok(car) = usize::try_from(player.car)
            && car < self.catalog.cars.len()
        {
            self.car = car;
        }
        // Each player's table.
        for (setups, table) in self.setups.iter_mut().zip(&save.setups) {
            for (car, (record, stored)) in table.cars.iter().zip(table.stored).enumerate() {
                if stored && let Some(setup) = setups.get_mut(car) {
                    *setup = record.settings;
                }
            }
        }
        self.gearbox = Gearbox::from_mode(save.gearboxes[0]);
    }

    /// Save is offered after every fourth race but the last, not in a random championship
    ///  *(port: whether the game has its configuration, is not asked, as for the setups)*.
    pub(crate) fn may_save_championship(&self) -> bool {
        let championship = &self.championship;
        let done = championship.done;
        // A single player's.
        self.views == open_pod_physics::Views::Single
            && championship.kind.saves()
            && done > 0
            && (done + 1).is_multiple_of(SAVE_EVERY)
            && !championship.last_race()
    }

    /// `INSTALLE_SAUVEGARDE_CHAMPIONNAT`: every slot can be named.
    fn init_save_menu(&mut self) {
        for slot in 0..save::SLOTS {
            self.set_state(slot, SELECTABLE);
        }
        self.championship_files.request = Some(ChampionshipRequest::Slots(self.file_names()));
    }

    /// `SAUVE_CHAMPIONNAT`: the slot's name is typed, from its own if it has one.
    fn name_save(&mut self) {
        let slot = self.focus;
        self.championship_files.chosen = slot;
        let OptionKind::EditBox(edit) = &self.option(slot).kind else {
            return;
        };
        let length = usize::try_from(edit.length).unwrap_or(1);
        let text = if edit.text.len() <= length {
            edit.text.clone()
        } else {
            String::new()
        };
        let before = edit.text.clone();
        self.start_typing(Edit::new(
            slot,
            Purpose::ChampionshipName(slot),
            text,
            before,
            length,
            Filter::Text,
        ));
    }

    /// The name typed: kept and not empty, the slot takes it and the championship is to be saved;
    /// either way the focus goes back.
    pub(crate) fn name_championship(&mut self, slot: usize, edit: &Edit, ending: Ending) {
        if ending == Ending::Kept && !edit.text.is_empty() {
            if let OptionKind::EditBox(box_text) = &mut self.option_mut(slot).kind {
                box_text.text.clone_from(&edit.text);
            }
            self.championship_files.request = Some(ChampionshipRequest::Save {
                file: self.championship.kind.save_kind().file_name(slot),
                save: self.championship_save(&edit.text),
            });
        }
        self.focus_on(BACK);
    }

    /// The championship's part of a save: the state, the standings, the player's settings and
    /// gearbox.
    fn championship_save(&self, name: &str) -> ChampionshipSave {
        let championship = &self.championship;
        let mut tracks = [NO_TRACK; save::RACES];
        for (entry, race) in tracks.iter_mut().zip(&championship.tracks) {
            *entry = race.track as i32;
        }
        let laps = self.catalog.tracks[championship.tracks[championship.done].track].laps;
        let mut result = ChampionshipSave {
            name: name.to_owned(),
            state: ChampionshipState {
                races: championship.tracks.len() as u32,
                done: championship.done as u32,
                humans: 1,
                computers: championship.standings.len().saturating_sub(1) as u32,
                mode: championship.kind.mode(),
                laps: u32::from(laps),
                difficulty: self.settings.difficulty.flag(),
                damage: self.settings.damage.code(),
                tracks,
            },
            gearboxes: [self.gearbox.mode(), SECOND_GEARBOX.mode()],
            mirrored: mirror_mask(&championship.tracks),
            racers: championship
                .standings
                .iter()
                .map(|s| RacerRecord {
                    name: s.name.clone(),
                    points: s.points,
                    time: s.time,
                    ..RacerRecord::default()
                })
                .collect(),
            ..ChampionshipSave::default()
        };
        for (table, setups) in result.setups.iter_mut().zip(&self.setups) {
            for (car, choice) in self.catalog.cars.iter().enumerate().take(save::CARS) {
                let settings = setups[car];
                table.stored[car] = settings != choice.defaults;
                table.cars[car].settings = settings;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_math::Fixed;

    fn standing(name: &str, points: i32) -> Standing {
        Standing {
            name: name.into(),
            points,
            time: Fixed::from_int(points * 10),
        }
    }

    /// A custom championship saved after race 4 of 16, its second race mirrored, loaded
    /// back: the same championship.
    #[test]
    fn a_saved_championship_loads_back() {
        let Some(mut front_end) = crate::navigation::tests::front_end() else {
            return;
        };
        front_end.mode = GameMode::Championship;
        let championship = &mut front_end.championship;
        championship.kind = ChampionshipKind::Custom;
        championship.tracks = (0..16).map(ChampionshipTrack::forward).collect();
        championship.tracks[1].direction = TrackDirection::Mirrored;
        championship.done = 3;
        championship.standings = vec![standing("Player", 32), standing("Slate", 15)];
        championship.overall = vec![0, 1];
        front_end.settings.difficulty = Difficulty::Hard;
        front_end.setups[0][1].speed += 1;
        front_end.setups[1][0].grip += 1;
        assert!(front_end.may_save_championship());

        let saved = ChampionshipSave::parse(&front_end.championship_save("part1").to_bytes())
            .expect("a save");
        assert_eq!(saved.state.difficulty, 4);
        assert_eq!((saved.state.mode, saved.mirrored), (0x8A, 0b10));
        assert_eq!(saved.setups[0].stored[..2], [false, true]);
        // Player 2's own table too.
        assert_eq!(saved.setups[1].stored[..2], [true, false]);

        let mut loaded = crate::navigation::tests::front_end().expect("game data");
        loaded.championship_files.slots = vec![Some(saved)];
        let save = loaded.loadable(0).cloned().expect("loadable");
        loaded.take_championship(&save);
        assert_eq!(loaded.championship.done, 3);
        assert_eq!(loaded.championship.kind, ChampionshipKind::Custom);
        assert_eq!(loaded.championship.tracks, front_end.championship.tracks);
        assert_eq!(
            loaded.championship.standings,
            front_end.championship.standings
        );
        assert_eq!(loaded.championship.overall, [0, 1]);
        assert_eq!(loaded.settings.difficulty, Difficulty::Hard);
        assert_eq!(loaded.setups, front_end.setups);
    }

    /// Unnamed saves, or of an unknown mode, are not offered; mirrored races are, as the
    /// port has mirrored tracks unlocked.
    #[test]
    fn unnamed_saves_do_not_load() {
        let Some(mut front_end) = crate::navigation::tests::front_end() else {
            return;
        };
        let good = ChampionshipSave {
            name: "A".into(),
            state: ChampionshipState {
                races: 1,
                mode: ChampionshipKind::Simple.mode(),
                difficulty: 1,
                tracks: [0; save::RACES],
                ..ChampionshipState::default()
            },
            racers: vec![RacerRecord::default()],
            ..ChampionshipSave::default()
        };
        let unnamed = ChampionshipSave {
            name: String::new(),
            ..good.clone()
        };
        let mirrored = ChampionshipSave {
            mirrored: 1,
            ..good.clone()
        };
        let mut unknown = good.clone();
        unknown.state.mode = 0x4;
        front_end.championship_files.slots = vec![
            Some(good),
            Some(unnamed),
            Some(mirrored),
            Some(unknown),
            None,
        ];
        let loadable: Vec<bool> = (0..5).map(|s| front_end.loadable(s).is_some()).collect();
        assert_eq!(loadable, [true, false, true, false, false]);
    }
}
