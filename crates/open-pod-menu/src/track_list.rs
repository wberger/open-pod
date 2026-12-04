// SPDX-License-Identifier: GPL-3.0-or-later
//! The track menu (17) making a championship's list: custom, up to 16 tracks, or four with random
//! cars.
//!
//! The rows swap roles: the top row pages through the tracks, the grid of boxes and names holds the
//! list. Add puts the chosen track at the list's end, mirrored as the mirror button left it; a box
//! picks a listed track, Delete takes it out.
//!
//! ```text
//!  row   [1][2][3] … [16]          ◄ ►    the tracks, a page of 16 (12–23, 55–58)
//!  grid  [■] BELTANE  [■] …               the list (boxes 0–11, 51–54; names)
//!        Delete  Add  mirror  Back  OK    OK once the list may race
//! ```

use open_pod_formats::menu::{NO_IMAGE, OptionKind};
use open_pod_formats::track::TrackDirection;

use crate::championship::{ChampionshipKind, ChampionshipTrack};
use crate::front_end::FrontEnd;
use crate::handlers::tracks::{
    ADD, BACK, BOX_IMAGES, BOXES, CHAMPIONSHIP_BOXES, COVERS, DELETE, EMPTY_BOX, NAMES, NEXT_PAGE,
    OK, PER_PAGE, PREVIEW, PREVIOUS_PAGE, TITLE,
};
use crate::handlers::{CARS, Flow, HIDDEN, SELECTABLE, SHOWN, TRACK_BOX, TRACKS};
use crate::time_attack::GameMode;

const CHOIX_CIRCUIT_POUR_SINGLE_RACE: u16 = 65;
const MIRROR_TRACK: u16 = 66;
const INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT: u16 = 76;
const CHOIX_SELECTION_CAR_OU_TYPE: u16 = 159;
const CHOIX_CIRCUIT: u16 = 189;
const CUSTOM_DELETE: u16 = 190;
const CUSTOM_ADD: u16 = 191;
const CHOIX_CIRCUITS_SUIVANTS: u16 = 252;
const CHOIX_CIRCUITS_PRECEDENTS: u16 = 253;

/// The functions only this module runs.
pub(crate) const FUNCTIONS: [u16; 2] = [CUSTOM_DELETE, CUSTOM_ADD];

/// A list races with two tracks or more.
const FEWEST_RACES: usize = 2;

/// The links the init points at Delete, Add, Back and OK: (option, down).
const DOWN_LINKS: [(usize, usize); 5] = [
    (BOXES[3], DELETE),
    (BOXES[7], ADD),
    (BOXES[11], BACK),
    (BOXES[15], BACK),
    (NAMES[11], OK),
];

/// The list's state beside the championship's tracks.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TrackList {
    /// How the next added track runs: the mirror bit past the list's end.
    pending: TrackDirection,
    /// The listed track whose box is checked.
    selected: Option<usize>,
}

impl FrontEnd {
    /// The track menu makes a championship's list.
    pub(crate) fn listing(&self) -> bool {
        self.mode == GameMode::Championship && self.championship.kind.most_listed().is_some()
    }

    /// The track menu's functions while it makes a list; `None` otherwise.
    pub(crate) fn run_track_list(&mut self, function: u16) -> Option<Flow> {
        if self.menu_id() != TRACKS || !self.listing() {
            return None;
        }
        match function {
            INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT => {
                self.init_track_list();
                return Some(Flow::Continue);
            }
            CHOIX_CIRCUIT | CHOIX_CIRCUIT_POUR_SINGLE_RACE => self.choose_listed(),
            CUSTOM_ADD => self.add_track(),
            CUSTOM_DELETE => self.delete_track(),
            MIRROR_TRACK => self.mirror_next(),
            CHOIX_CIRCUITS_SUIVANTS => self.next_list_page(),
            CHOIX_CIRCUITS_PRECEDENTS => self.previous_list_page(),
            // OK: the first race next, on to the cars.
            CHOIX_SELECTION_CAR_OU_TYPE => {
                self.championship.done = 0;
                self.menu_mut(CARS).previous = TRACKS;
                self.enter(CARS);
            }
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// `INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT` for a list: empty, the first page's first track chosen;
    /// Delete and Add shown, OK not until the list may race.
    fn init_track_list(&mut self) {
        self.patch_track_links();
        for (option, down) in DOWN_LINKS {
            self.option_mut(option).links.down = down as i16;
        }
        self.option_mut(OK).links.up = CHAMPIONSHIP_BOXES[0] as i16;

        for option in COVERS {
            self.set_state(option, HIDDEN);
        }
        self.set_state(DELETE, SELECTABLE);
        self.set_state(ADD, SELECTABLE);
        self.set_state(BACK, SELECTABLE);
        self.set_state(OK, HIDDEN);
        self.option_mut(TITLE).label.text = " ".into();
        // The squeeze draws the preview (`squeeze.rs`).
        self.option_mut(PREVIEW).kind = OptionKind::Image {
            images: [NO_IMAGE; 3],
        };
        self.show_mirror_button();

        // The races go *(port: the next added track forward; the original keeps the mask's bit 0)*.
        self.championship.tracks.clear();
        self.track_list = TrackList::default();
        self.page = 0;
        self.track = 0;
        self.direction = TrackDirection::Forward;
        self.show_list();
    }

    /// `CHOIX_CIRCUIT`: a track of the row is chosen for the next Add, forward; a listed one is
    /// picked, with its direction, for Delete.
    fn choose_listed(&mut self) {
        let focus = self.focus;
        if let Some(slot) = CHAMPIONSHIP_BOXES.iter().position(|&o| o == focus) {
            let track = self.page + slot;
            if track >= self.catalog.tracks.len() {
                return;
            }
            self.track = track;
            self.track_list.pending = TrackDirection::Forward;
            self.direction = TrackDirection::Forward;
            self.track_list.selected = None;
        } else if let Some(slot) = BOXES
            .iter()
            .position(|&o| o == focus)
            .or_else(|| NAMES.iter().position(|&o| o == focus))
        {
            let Some(&race) = self.championship.tracks.get(slot) else {
                return;
            };
            self.track_list.selected = Some(slot);
            self.pick(race);
        }
        self.show_list();
    }

    /// A listed track becomes the chosen one, its page shown.
    fn pick(&mut self, race: ChampionshipTrack) {
        self.track = race.track;
        self.direction = race.direction;
        self.page = race.track / PER_PAGE * PER_PAGE;
    }

    /// `CUSTOM_ADD`: the chosen track at the end, as the mirror left it, until the list is full; OK
    /// once it may race: two tracks, or with random cars all four.
    fn add_track(&mut self) {
        let kind = self.championship.kind;
        let Some(most) = kind.most_listed() else {
            return;
        };
        let tracks = &mut self.championship.tracks;
        if tracks.len() < most {
            tracks.push(ChampionshipTrack {
                track: self.track,
                direction: self.track_list.pending,
            });
        }
        let count = tracks.len();
        let ready = count >= FEWEST_RACES && (kind == ChampionshipKind::Custom || count == most);
        self.set_state(OK, if ready { SELECTABLE } else { SHOWN });
        self.option_mut(OK).links.up = BOXES[count - 1] as i16;
        self.show_list();
    }

    /// `CUSTOM_DELETE`: the picked track out; the one moving into its place is picked. OK goes
    /// below two tracks, and with random cars below four.
    fn delete_track(&mut self) {
        let Some(slot) = self.track_list.selected else {
            return;
        };
        let tracks = &mut self.championship.tracks;
        tracks.remove(slot);
        let count = tracks.len();
        match tracks.get(slot).copied() {
            Some(race) => {
                // The track moves, its direction stays shown.
                let direction = self.direction;
                self.pick(race);
                self.direction = direction;
            }
            None => self.track_list.selected = None,
        }
        if count < FEWEST_RACES || self.championship.kind == ChampionshipKind::RandomCars {
            self.set_state(OK, HIDDEN);
        }
        self.show_list();
    }

    /// `MIRROR_TRACK`: the next added track's direction turns, if the chosen track has a mirrored
    /// version.
    fn mirror_next(&mut self) {
        if !self.catalog.tracks[self.track].mirrored {
            return;
        }
        let pending = match self.track_list.pending {
            TrackDirection::Forward => TrackDirection::Mirrored,
            TrackDirection::Mirrored => TrackDirection::Forward,
        };
        self.track_list.pending = pending;
        self.direction = pending;
    }

    /// `CHOIX_CIRCUITS_SUIVANTS`: the next page; the chosen track moves along, the pick goes.
    fn next_list_page(&mut self) {
        let count = self.catalog.tracks.len();
        if self.page + PER_PAGE >= count {
            return;
        }
        self.track = (self.track + PER_PAGE).min(count - 1);
        self.track_list.selected = None;
        self.page += PER_PAGE;
        self.page_turned();
        self.show_list();
    }

    /// `CHOIX_CIRCUITS_PRECEDENTS`: the page before, the chosen track with it.
    fn previous_list_page(&mut self) {
        if self.page == 0 {
            return;
        }
        self.page -= PER_PAGE;
        self.track -= PER_PAGE;
        self.page_turned();
        self.show_list();
    }

    /// The page: the list in the boxes and names, mirrored names reversed; the row's tracks of the
    /// page, the chosen one checked; the preview.
    fn show_list(&mut self) {
        let names: Vec<String> = self
            .championship
            .tracks
            .iter()
            .map(|race| {
                let name = &self.catalog.tracks[race.track].name;
                match race.direction {
                    TrackDirection::Forward => name.clone(),
                    TrackDirection::Mirrored => name.chars().rev().collect(),
                }
            })
            .collect();
        for slot in 0..PER_PAGE {
            let (name_state, name, box_state, images) = match names.get(slot) {
                Some(name) => (SELECTABLE, name.clone(), TRACK_BOX, [BOX_IMAGES[slot]; 2]),
                None => (SHOWN, String::new(), SHOWN, EMPTY_BOX),
            };
            let label = self.option_mut(NAMES[slot]);
            label.label.text = name;
            label.state = name_state;
            let picked = self.track_list.selected == Some(slot);
            let checkbox = self.option_mut(BOXES[slot]);
            checkbox.state = box_state;
            if let OptionKind::CheckBox {
                images: pictures,
                checked,
            } = &mut checkbox.kind
            {
                *pictures = images;
                *checked = picked;
            }
        }
        self.checked = self.track_list.selected.map(|slot| BOXES[slot]);

        let count = self.catalog.tracks.len();
        let shown = (count - self.page).min(PER_PAGE);
        let chosen = self.track % PER_PAGE;
        for (slot, option) in CHAMPIONSHIP_BOXES.into_iter().enumerate() {
            let checkbox = self.option_mut(option);
            checkbox.state = if slot < shown { SELECTABLE } else { SHOWN };
            if let OptionKind::CheckBox { checked, .. } = &mut checkbox.kind {
                *checked = slot == chosen;
            }
        }
        let previous = if self.page == 0 { SHOWN } else { SELECTABLE };
        self.set_state(PREVIOUS_PAGE, previous);
        let next = if self.page + PER_PAGE < count {
            SELECTABLE
        } else {
            SHOWN
        };
        self.set_state(NEXT_PAGE, next);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::choice::{Carry, Outcome, RaceChoice, RaceTrack};
    use crate::front_end::MenuInput;
    use crate::handlers::tracks::MIRROR;
    use crate::handlers::{CHECKED, DISABLED};
    use crate::navigation::tests::{click, front_end};
    use crate::results::{Finish, RaceResults, ResultRow};

    const RACE_MODE_CUSTOM: usize = 2;
    const RACE_MODE_RANDOM_CARS: usize = 4;
    const NEW: usize = 16;
    const CAR_GO: usize = 0;
    /// Setup, next and previous car.
    const CAR_CHOOSING: [usize; 3] = [1, 4, 5];
    const TRACK_OK: usize = 0;
    const TRACK_SETUP: usize = 2;
    const CONTINUE: usize = 7;

    fn race(fe: &mut FrontEnd, option: usize) -> RaceChoice {
        match click(fe, option) {
            Some(Outcome::Race(choice)) => *choice,
            other => panic!("no race: {other:?}"),
        }
    }

    /// The race run, the player winning: back on menu 60.
    pub(crate) fn finish(fe: &mut FrontEnd) {
        let row = |racer| ResultRow {
            racer,
            name: format!("R{racer}"),
            player: racer == 0,
            finish: Finish::Finished(open_pod_math::Fixed::from_int(100 + racer as i32)),
            best_lap: None,
        };
        fe.after_race(Some(RaceResults {
            rows: vec![row(0), row(1)],
            best_lap: None,
            player_best: None,
            second: None,
            records: Vec::new(),
            lap_record: None,
            player: "R0".into(),
            laps: 3,
            attack: None,
        }));
        fe.update(&MenuInput::default());
    }

    fn state(fe: &FrontEnd, option: usize) -> i32 {
        fe.option(option).state
    }

    /// The custom championship: New opens the track menu, whose row adds tracks to the list in its
    /// grid; Delete takes the picked one out; OK, with two tracks or more, the cars; the races
    /// follow the list, mirrored as added.
    #[test]
    fn a_custom_championship_races_the_listed_tracks() {
        let Some(mut fe) = front_end() else {
            return;
        };
        click(&mut fe, 0);
        click(&mut fe, RACE_MODE_CUSTOM);
        assert_eq!(fe.menu_id(), crate::championship::START);
        click(&mut fe, NEW);
        assert_eq!(fe.menu_id(), TRACKS);
        assert_eq!(fe.focus, BACK);
        assert_eq!(state(&fe, OK), HIDDEN);
        assert_eq!(state(&fe, BOXES[0]), SHOWN);

        // Track 1, track 2 mirrored, track 3: three listed. Even tracks have a mirror.
        click(&mut fe, CHAMPIONSHIP_BOXES[1]);
        click(&mut fe, ADD);
        assert_eq!(state(&fe, OK), SHOWN);
        click(&mut fe, CHAMPIONSHIP_BOXES[2]);
        click(&mut fe, MIRROR);
        click(&mut fe, ADD);
        assert_eq!(state(&fe, OK), SELECTABLE);
        click(&mut fe, CHAMPIONSHIP_BOXES[3]);
        click(&mut fe, ADD);
        let names: Vec<&str> = NAMES[..3]
            .iter()
            .map(|&o| fe.option(o).label.text.as_str())
            .collect();
        assert_eq!(names, ["Track 1", "2 kcarT", "Track 3"]);

        // The first picked and deleted: the mirrored one moves up.
        click(&mut fe, BOXES[0]);
        click(&mut fe, DELETE);
        assert_eq!(state(&fe, BOXES[1]), CHECKED);
        assert_eq!(state(&fe, BOXES[2]), SHOWN);
        assert_eq!(fe.track, 2);

        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), CARS);
        click(&mut fe, CAR_GO);
        let first = race(&mut fe, TRACK_OK);
        assert_eq!(
            (first.track, first.direction),
            (RaceTrack::Listed(2), TrackDirection::Mirrored)
        );
        finish(&mut fe);
        click(&mut fe, CONTINUE);
        let second = race(&mut fe, TRACK_OK);
        assert_eq!(
            (second.track, second.direction),
            (RaceTrack::Listed(3), TrackDirection::Forward)
        );
        // Two races: the last ends on the main menu.
        finish(&mut fe);
        click(&mut fe, CONTINUE);
        assert_eq!(fe.menu_id(), crate::front_end::TOP_MENU);
    }

    /// Random cars (`0x100A`): exactly four listed tracks; the car menu draws the car and
    /// offers neither another nor its setup; the races run it as built, undamaged.
    #[test]
    fn random_cars_race_four_listed_tracks_with_a_drawn_car() {
        let Some(mut fe) = front_end() else {
            return;
        };
        click(&mut fe, 0);
        click(&mut fe, RACE_MODE_RANDOM_CARS);
        assert_eq!(fe.menu_id(), TRACKS);
        for added in 1..=5 {
            click(&mut fe, ADD);
            let ok = if added < 4 { SHOWN } else { SELECTABLE };
            assert_eq!(state(&fe, OK), ok, "{added} added");
        }
        // Full at four.
        assert_eq!(fe.championship.tracks.len(), 4);
        click(&mut fe, BOXES[1]);
        click(&mut fe, DELETE);
        assert_eq!(state(&fe, OK), HIDDEN);
        click(&mut fe, ADD);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), CARS);
        for option in CAR_CHOOSING {
            assert_eq!(state(&fe, option), DISABLED);
        }
        fe.setups[open_pod_input::Player::One.index()][fe.car].speed += 1;
        click(&mut fe, CAR_GO);
        assert_eq!(state(&fe, TRACK_SETUP), DISABLED);
        let first = race(&mut fe, TRACK_OK);
        assert_eq!(first.settings, fe.catalog.cars[first.car].defaults);
        finish(&mut fe);
        click(&mut fe, CONTINUE);
        let second = race(&mut fe, TRACK_OK);
        assert_eq!(second.championship.map(|c| c.carry), Some(Carry::Fresh));
        assert_eq!(second.car, first.car);
    }
}
