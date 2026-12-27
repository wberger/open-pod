// SPDX-License-Identifier: GPL-3.0-or-later
//! The lobby (menu 51) as split screen has it: the game type, the championship kind and ranking,
//! difficulty, damage and the races, then Continue to the cars.
//!
//! ```text
//!  GAME            centre: the players' rows, or the track's preview        TRACK
//!  SINGLE                  ┌──────────────────────────┐                     1 □  BELTANE
//!  CHPSHIP                 │ preview (MIMG image 0) │                     2 □  ROC
//!  DUEL                    │ name, laps   DELETE ADD  │                     … boxes, race list
//!  NORMAL RANDOM           │              END         │
//!  CUSTOM POINTS           └──────────────────────────┘
//!  − +   EASY NORMAL HARD   OFF GLOBAL SECTOR   REVERSE NEW   Continue QUIT
//! ```
//!
//! DUEL races the humans alone. In split screen the ready boxes, the message boxes and the teams
//! are inert (two players have none), − and + disabled; in a session they are `net_lobby`'s.

use open_pod_formats::menu::{NO_IMAGE, OptionKind};
use open_pod_formats::track::TrackDirection;
use open_pod_options::{DamageMode, Difficulty};

use crate::championship::{ChampionshipKind, ChampionshipTrack, MOST_RACES, Ranking};
use crate::dissolve::{Change, Dissolve, Preview};
use crate::edit::{Edit, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::function::Function;
use crate::handlers::{Flow, track_preview};
use crate::menu_id::MenuId;
use crate::net_lobby::Stage;
use crate::sessions::Role;
use crate::time_attack::GameMode;
use open_pod_formats::menu::OptionState;
use open_pod_frame::{SpriteDraw, TextDraw, UNTINTED};
use open_pod_hud::{FontId, TextSize};
use serde::{Deserialize, Serialize};

/// The functions of this module.
pub(crate) const FUNCTIONS: [Function; 35] = [
    Function::CopyKey,
    Function::LobbyMirrorTrack,
    Function::LobbyTracks17To32,
    Function::LobbyInit,
    Function::LobbySingle,
    Function::LobbyChampionship,
    Function::LobbyDuel,
    Function::LobbyEasy,
    Function::LobbyNormal,
    Function::LobbyHard,
    Function::LobbySelectRace,
    Function::LobbyQuit,
    Function::LobbyConnect,
    Function::LobbyNormalTracks,
    Function::LobbyRandom,
    Function::LobbyCustom,
    Function::LobbyPointsOrTime,
    Function::LobbyDamageOff,
    Function::LobbyDamageGlobal,
    Function::LobbyDamageLocal,
    Function::LobbyAddRace,
    Function::LobbyDeleteRace,
    Function::LobbyMoreCarTime,
    Function::LobbyLessCarTime,
    Function::LobbyConfirmTrack,
    Function::LobbyNew,
    Function::LobbyContinue,
    Function::LobbyRandomTracks,
    Function::LobbyRandomCars,
    Function::LobbyRandomBoth,
    Function::LobbyReady,
    Function::LobbyName,
    Function::LobbySendMessage,
    Function::LobbyEndList,
    Function::LobbyTeamWord,
];

/// The screen's options.
pub(crate) mod options {
    pub(crate) const SINGLE: usize = 0;
    pub(crate) const CHAMPIONSHIP: usize = 1;
    pub(crate) const DUEL: usize = 2;
    pub(crate) const NORMAL: usize = 3;
    pub(crate) const RANDOM: usize = 4;
    pub(crate) const CUSTOM: usize = 5;
    pub(crate) const POINTS: usize = 6;
    /// − and +: the network's.
    pub(crate) const STEPS: [usize; 2] = [7, 8];
    /// EASY, NORMAL, HARD.
    pub(crate) const DIFFICULTY: [usize; 3] = [9, 10, 11];
    /// OFF, GLOBAL, SECTOR.
    pub(crate) const DAMAGE: [usize; 3] = [12, 13, 14];
    /// The DELETE / ADD / END plate.
    pub(crate) const PLATE: usize = 15;
    pub(crate) const DELETE: usize = 16;
    pub(crate) const ADD: usize = 17;
    pub(crate) const NEW: usize = 18;
    pub(crate) const CONTINUE: usize = 19;
    pub(crate) const QUIT: usize = 20;
    /// The page's track boxes 1–16.
    pub(crate) const BOXES: usize = 21;
    /// The race list's names.
    pub(crate) const RACES: usize = 37;
    /// Per player: ready box, name, message box, team.
    pub(crate) const READY: usize = 53;
    pub(crate) const NAMES: usize = 61;
    pub(crate) const MESSAGES: usize = 69;
    pub(crate) const TEAMS: usize = 79;
    pub(crate) const PREVIEW: usize = 77;
    pub(crate) const END: usize = 78;
    pub(crate) const REVERSE: usize = 87;
    /// The boxes' next page.
    pub(crate) const ARROW: usize = 88;
    /// Boxes, list entries and player rows.
    pub(crate) const PER_PAGE: usize = 16;
    pub(crate) const ROWS: usize = 8;
    /// *Port:* the internet host's key copied again.
    pub(crate) const COPY_KEY: usize = 89;
}

/// The poly variables.
mod poly {
    pub(super) const NORMAL: usize = 2;
    pub(super) const RANDOM: usize = 3;
    pub(super) const CUSTOM: usize = 4;
    pub(super) const POINTS: usize = 5;
    /// EASY, NORMAL, HARD.
    pub(super) const DIFFICULTY: usize = 6;
    /// OFF, GLOBAL, SECTOR.
    pub(super) const DAMAGE: usize = 9;
    pub(super) const SINGLE: usize = 12;
    pub(super) const CHAMPIONSHIP: usize = 13;
    pub(super) const DUEL: usize = 14;
    pub(super) const REVERSE: usize = 48;

    /// A button's values: clickable, lit, dimmed.
    pub(super) const OFF: i32 = 0;
    pub(super) const ON: i32 = 1;
    pub(super) const DIM: i32 = 2;
    /// RANDOM's choice open: NORMAL, RANDOM and CUSTOM offer TRACKS, BOTH and CARS.
    pub(super) const CHOOSING: i32 = 100;
    /// RANDOM after the choice: tracks, cars, both.
    pub(super) const RANDOM_TRACKS: i32 = 10_000;
    pub(super) const RANDOM_CARS: i32 = 10_001;
    pub(super) const RANDOM_BOTH: i32 = 10_002;
    /// POINTS: points, or time.
    pub(super) const TIME: i32 = 1000;
    /// REVERSE locked.
    pub(super) const LOCKED: i32 = 10;
}

/// The preview's texts: font 1, from x 215, the name on line 280, the laps on 305.
const PREVIEW_FONT: FontId = FontId(1);
const PREVIEW_TEXT_X: i32 = 215;
const NAME_LINE: i32 = 280;
const LAPS_LINE: i32 = 305;

/// The game the lobby sets up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum LobbyGame {
    #[default]
    Single,
    Championship,
}

/// DUEL: the humans race alone; the race loads no computer drivers for it, as for
/// Time Attack and teams.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Duel {
    #[default]
    Off,
    On,
}

/// The row beside each game type (SINGLE … POINTS), by height.
const GAME_TYPES_ROWS: [usize; 7] = [0, 1, 2, 5, 5, 6, 7];

/// What the centre shows (poly 50).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Centre {
    /// The players' rows.
    #[default]
    Players,
    /// The previewed track.
    Track,
}

/// The lobby's state (the session block and its menu globals).
#[derive(Clone, Debug, Default)]
pub(crate) struct Lobby {
    pub(crate) game: LobbyGame,
    pub(crate) kind: ChampionshipKind,
    pub(crate) ranking: Ranking,
    pub(crate) duel: Duel,
    pub(crate) centre: Centre,
    /// The previewed track.
    pub(crate) preview: Option<usize>,
    /// The boxes' first track.
    pub(crate) page: usize,
    /// The races.
    pub(crate) races: Vec<ChampionshipTrack>,
    /// The race the list's name chose.
    pub(crate) selected: Option<usize>,
    /// REVERSE's flag: the single race's direction, a custom race's to add.
    pub(crate) reverse: TrackDirection,
    /// RANDOM's choice is open: the states it saved.
    pub(crate) random_choice: Option<Vec<OptionState>>,
    /// The preview's image and its change.
    pub(crate) dissolve: Dissolve,
    /// Time not yet stepped into the dissolve.
    elapsed_ms: u32,
}

impl FrontEnd {
    pub(crate) fn run_lobby(&mut self, function: Function) -> Option<Flow> {
        match function {
            Function::LobbyConnect | Function::LobbyInit | Function::LobbyNew => self.init_lobby(),
            Function::LobbySingle => self.choose_single(),
            Function::LobbyChampionship => self.choose_lobby_championship(),
            Function::LobbyDuel => self.toggle_duel(),
            Function::LobbyNormalTracks => self.choose_normal(),
            Function::LobbyRandom => self.open_random_choice(),
            Function::LobbyRandomTracks => self.choose_random(ChampionshipKind::RandomTracks),
            Function::LobbyRandomCars => self.choose_random(ChampionshipKind::RandomCars),
            Function::LobbyRandomBoth => self.choose_random(ChampionshipKind::Random),
            Function::LobbyCustom => self.choose_custom(),
            Function::LobbyPointsOrTime => self.toggle_ranking(),
            Function::LobbyEasy => self.choose_lobby_difficulty(Difficulty::Easy),
            Function::LobbyNormal => self.choose_lobby_difficulty(Difficulty::Normal),
            Function::LobbyHard => self.choose_lobby_difficulty(Difficulty::Hard),
            Function::LobbyDamageOff => self.choose_lobby_damage(DamageMode::Off),
            Function::LobbyDamageGlobal => self.choose_lobby_damage(DamageMode::Global),
            Function::LobbyDamageLocal => self.choose_lobby_damage(DamageMode::Local),
            Function::LobbyConfirmTrack => self.preview_box(),
            Function::LobbyAddRace => self.add_race(),
            Function::LobbySelectRace => self.select_race(),
            Function::LobbyDeleteRace => self.delete_race(),
            Function::LobbyEndList => {
                self.show_centre(Centre::Players);
                self.focus_on(options::READY);
            }
            Function::LobbyMirrorTrack => self.reverse_preview(),
            Function::LobbyTracks17To32 => self.next_lobby_page(),
            Function::LobbyContinue => {
                self.continue_lobby();
                return Some(Flow::Handled);
            }
            Function::LobbyQuit => {
                if self.networked() {
                    self.leave_session();
                }
                self.back();
                return Some(Flow::Handled);
            }
            Function::LobbyReady if self.networked() => {
                self.toggle_own_ready(self.focus - options::READY);
            }
            Function::LobbyReady => self.toggle_ready(),
            Function::LobbySendMessage => self.type_message(),
            Function::LobbyName if self.networked() => {
                self.click_name(self.focus - options::NAMES);
            }
            Function::LobbyTeamWord if self.networked() => {
                self.type_word(self.focus - options::TEAMS);
            }
            Function::CopyKey => self.copy_key(),
            Function::LobbyMoreCarTime => self.step_countdown(1),
            Function::LobbyLessCarTime => self.step_countdown(-1),
            // Network only.
            Function::LobbyName | Function::LobbyTeamWord => {}
            _ => return None,
        }
        self.show_continue();
        Some(Flow::Handled)
    }

    /// `MJ_INSTALLE_COMM_MAITRE_ESCLAVES` (97), `MJ_INIT_ECRAN` (88) and the game's reset for a
    /// fresh lobby: a single race without races, the players' rows. *Port:* NEW does the same; the
    /// original keeps the game type, leaving a championship without its kinds.
    fn init_lobby(&mut self) {
        self.lobby = Lobby {
            dissolve: Dissolve::new(self.option(options::PREVIEW).frame),
            ..Lobby::default()
        };
        self.poly[poly::DUEL] = poly::OFF;
        self.poly[poly::POINTS] = poly::OFF;
        for option in [options::SINGLE, options::CHAMPIONSHIP, options::DUEL] {
            self.set_state(option, OptionState::Selectable);
        }
        self.set_state(options::POINTS, OptionState::Selectable);
        let steps = match self.net.role {
            Role::Host => OptionState::Selectable,
            Role::Alone | Role::Client => OptionState::Disabled,
        };
        for option in options::STEPS {
            self.set_state(option, steps);
        }
        self.reset_room();
        for row in 0..options::ROWS {
            if let OptionKind::CheckBox { checked, .. } =
                &mut self.option_mut(options::READY + row).kind
            {
                *checked = false;
            }
        }
        self.show_reverse();
        self.lobby_levels();
        // *Port:* the race list's Right leads to its box. The original's leads up the list
        // to the first entry, which leads to itself: with the list hidden (a single race)
        // Right from the game types went nowhere.
        for k in 0..options::PER_PAGE {
            self.option_mut(options::RACES + k).links.right = (options::BOXES + k) as i16;
        }
        self.choose_single();
        self.show_centre(Centre::Players);
        if self.net.role == Role::Client {
            self.show_lobby_game();
        }
    }

    /// The game's buttons from the lobby's state: a client's, as the host set them.
    pub(crate) fn show_lobby_settings(&mut self) {
        let lit = |on: bool| if on { poly::ON } else { poly::OFF };
        let single = self.lobby.game == LobbyGame::Single;
        self.poly[poly::SINGLE] = lit(single);
        self.poly[poly::CHAMPIONSHIP] = lit(!single);
        self.poly[poly::DUEL] = lit(self.lobby.duel == Duel::On);
        self.poly[poly::POINTS] = match self.lobby.ranking {
            Ranking::Points => poly::OFF,
            Ranking::Time => poly::TIME,
        };
        if single {
            for variable in [poly::NORMAL, poly::RANDOM, poly::CUSTOM] {
                self.poly[variable] = poly::DIM;
            }
        } else {
            self.set_kind(self.lobby.kind);
        }
        self.lobby_levels();
        self.show_races();
    }

    /// `MJ_CHOIX_SINGLE` (89): one race; no kinds; the listed tracks' boxes.
    fn choose_single(&mut self) {
        self.lobby.game = LobbyGame::Single;
        self.lobby.ranking = Ranking::Points;
        self.poly[poly::POINTS] = poly::OFF;
        self.poly[poly::SINGLE] = poly::ON;
        self.poly[poly::CHAMPIONSHIP] = poly::OFF;
        for (option, variable) in [
            (options::NORMAL, poly::NORMAL),
            (options::RANDOM, poly::RANDOM),
            (options::CUSTOM, poly::CUSTOM),
        ] {
            self.set_state(option, OptionState::Disabled);
            self.poly[variable] = poly::DIM;
        }
        self.lobby.races.clear();
        self.show_races();
        self.show_boxes(OptionState::Selectable);
    }

    /// `MJ_CHOIX_CHAMP` (90): the normal championship, every kind open.
    fn choose_lobby_championship(&mut self) {
        self.lobby.game = LobbyGame::Championship;
        self.poly[poly::SINGLE] = poly::OFF;
        self.poly[poly::CHAMPIONSHIP] = poly::ON;
        for option in [options::NORMAL, options::RANDOM, options::CUSTOM] {
            self.set_state(option, OptionState::Selectable);
        }
        self.normal_championship();
        self.show_boxes(OptionState::Selectable);
    }

    /// `MJ_CHOIX_DUEL` (91): the duel on or off.
    fn toggle_duel(&mut self) {
        (self.lobby.duel, self.poly[poly::DUEL]) = match self.lobby.duel {
            Duel::Off => (Duel::On, poly::ON),
            Duel::On => (Duel::Off, poly::OFF),
        };
    }

    /// `MJ_CHOIX_CLASSIQUE_ON` (98): the first 16 tracks; the boxes disabled.
    fn choose_normal(&mut self) {
        self.normal_championship();
        self.show_boxes(OptionState::Disabled);
        let centre = self.lobby.centre;
        self.show_centre(centre);
    }

    /// The normal championship: every listed track up to 16, points.
    fn normal_championship(&mut self) {
        self.set_kind(ChampionshipKind::Simple);
        self.lobby.ranking = Ranking::Points;
        self.poly[poly::POINTS] = poly::OFF;
        let count = self.catalog.tracks.len().min(MOST_RACES);
        self.lobby.races = (0..count).map(ChampionshipTrack::forward).collect();
        self.show_races();
    }

    /// The kind and its three buttons' images.
    pub(crate) fn set_kind(&mut self, kind: ChampionshipKind) {
        self.lobby.kind = kind;
        let lit = |on: bool| if on { poly::ON } else { poly::OFF };
        self.poly[poly::NORMAL] = lit(kind == ChampionshipKind::Simple);
        self.poly[poly::CUSTOM] = lit(kind == ChampionshipKind::Custom);
        self.poly[poly::RANDOM] = match kind {
            ChampionshipKind::RandomTracks => poly::RANDOM_TRACKS,
            ChampionshipKind::RandomCars => poly::RANDOM_CARS,
            ChampionshipKind::Random => poly::RANDOM_BOTH,
            ChampionshipKind::Simple | ChampionshipKind::Custom => poly::OFF,
        };
    }

    /// `MJ_CHOIX_RANDOM_ON` (99): every option disabled but NORMAL, RANDOM and CUSTOM, which offer
    /// TRACKS, BOTH and CARS.
    fn open_random_choice(&mut self) {
        let states: Vec<OptionState> = (self.menus[self.current].options.iter())
            .map(|option| option.state)
            .collect();
        for (index, &state) in states.iter().enumerate() {
            if state == OptionState::Selectable {
                self.set_state(index, OptionState::Disabled);
            }
        }
        for (option, variable) in [
            (options::NORMAL, poly::NORMAL),
            (options::RANDOM, poly::RANDOM),
            (options::CUSTOM, poly::CUSTOM),
        ] {
            self.set_state(option, OptionState::Selectable);
            self.poly[variable] = poly::CHOOSING;
        }
        self.lobby.random_choice = Some(states);
    }

    /// TRACKS, CARS, BOTH: the states back; four random tracks with random mirrors, or for CARS
    /// none yet. *Port:* BOTH draws from every track; the original from the first 16.
    fn choose_random(&mut self, kind: ChampionshipKind) {
        if let Some(states) = self.lobby.random_choice.take() {
            for (index, state) in states.into_iter().enumerate() {
                self.set_state(index, state);
            }
        }
        self.set_kind(kind);
        self.lobby.races = match kind {
            ChampionshipKind::RandomCars => Vec::new(),
            _ => self.random_tracks(),
        };
        self.show_races();
        self.show_boxes(OptionState::Selectable);
        let centre = self.lobby.centre;
        self.show_centre(centre);
    }

    /// `MJ_CHOIX_CUSTOM_ON` (100): no races yet; the boxes to list them.
    fn choose_custom(&mut self) {
        self.set_kind(ChampionshipKind::Custom);
        self.lobby.races.clear();
        self.show_races();
        self.show_boxes(OptionState::Selectable);
        let centre = self.lobby.centre;
        self.show_centre(centre);
    }

    /// `MJ_CHOIX_POINTSTEMPS` (101): points or time.
    fn toggle_ranking(&mut self) {
        (self.lobby.ranking, self.poly[poly::POINTS]) = match self.lobby.ranking {
            Ranking::Points => (Ranking::Time, poly::TIME),
            Ranking::Time => (Ranking::Points, poly::OFF),
        };
    }

    /// EASY, NORMAL, HARD (92–94): the damage with it, as the options' cycle.
    fn choose_lobby_difficulty(&mut self, difficulty: Difficulty) {
        if self.settings.difficulty == difficulty {
            return;
        }
        self.settings.difficulty = difficulty;
        self.settings.damage = difficulty.default_damage();
        self.lobby_levels();
    }

    /// OFF, GLOBAL, SECTOR (102–104).
    fn choose_lobby_damage(&mut self, damage: DamageMode) {
        self.settings.damage = damage;
        self.lobby_levels();
    }

    /// The levels' buttons: the difficulty lit; the damage lit, the others clickable as far as the
    /// difficulty lets them, else dimmed: easy all, normal not OFF, hard none (and SECTOR).
    fn lobby_levels(&mut self) {
        if self.settings.difficulty == Difficulty::Hard {
            self.settings.damage = DamageMode::Local;
        }
        let levels = options::DIFFICULTY.into_iter().zip(Difficulty::ALL);
        for (k, (option, level)) in levels.enumerate() {
            self.set_state(option, OptionState::Selectable);
            self.poly[poly::DIFFICULTY + k] = if level == self.settings.difficulty {
                poly::ON
            } else {
                poly::OFF
            };
        }
        for (k, (option, level)) in options::DAMAGE.into_iter().zip(DamageMode::ALL).enumerate() {
            let open = self.settings.difficulty.lets_choose(level);
            self.set_state(
                option,
                if open {
                    OptionState::Selectable
                } else {
                    OptionState::Disabled
                },
            );
            self.poly[poly::DAMAGE + k] = match (level == self.settings.damage, open) {
                (true, _) => poly::ON,
                (false, true) => poly::OFF,
                (false, false) => poly::DIM,
            };
        }
    }

    /// The page's track boxes, unchecked: the listed tracks in this state, the rest hidden.
    fn show_boxes(&mut self, state: OptionState) {
        let count = self.catalog.tracks.len();
        let page = self.lobby.page;
        for slot in 0..options::PER_PAGE {
            let option = self.option_mut(options::BOXES + slot);
            option.state = if page + slot < count {
                state
            } else {
                OptionState::Hidden
            };
            if let OptionKind::CheckBox { checked, .. } = &mut option.kind {
                *checked = false;
            }
        }
    }

    /// The race list: each race's handwritten name, mirrored when it is (MIMG images 1, 2;
    /// the original's `258`, `259 + 3·track`).
    pub(crate) fn show_races(&mut self) {
        let races = self.lobby.races.clone();
        for slot in 0..options::PER_PAGE {
            let option = self.option_mut(options::RACES + slot);
            match races.get(slot) {
                Some(race) => {
                    let name = track_preview(race.track)
                        + match race.direction {
                            TrackDirection::Forward => 1,
                            TrackDirection::Mirrored => 2,
                        };
                    option.state = OptionState::Selectable;
                    if let OptionKind::Image { images } = &mut option.kind {
                        *images = [NO_IMAGE, name, name];
                    }
                }
                None => option.state = OptionState::Hidden,
            }
        }
    }

    /// REVERSE: with the difficulty's mirrored tracks open it can be chosen; locked it is not.
    pub(crate) fn show_reverse(&mut self) {
        let (reverse, state) = if self.mirrors_unlocked() {
            (poly::OFF, OptionState::Selectable)
        } else {
            (poly::LOCKED, OptionState::Disabled)
        };
        self.poly[poly::REVERSE] = reverse;
        self.set_state(options::REVERSE, state);
    }

    /// The centre: the players' rows or the previewed track.
    fn show_centre(&mut self, centre: Centre) {
        if centre == Centre::Players {
            self.lobby.dissolve.hold();
        }
        self.lobby.centre = centre;
        if self.networked() {
            self.show_room();
        } else {
            self.show_split_rows(centre);
        }
        self.show_plate(centre);
        self.link_centre(centre);
    }

    /// *Port:* the arrows into the centre. The original's lead from the game types to the
    /// race list, past the centre, and from a box Left to its row, hidden with a track shown:
    /// neither the rows nor the plate could be reached. Now Right from the game types leads
    /// to the rows (a hidden row on to the boxes), with a track to DELETE; a box's Left to
    /// ADD; Up from REVERSE to the last row's message.
    fn link_centre(&mut self, centre: Centre) {
        let link = |option: usize| option as i16;
        for (option, row) in GAME_TYPES_ROWS.into_iter().enumerate() {
            self.option_mut(option).links.right = match centre {
                Centre::Players => link(options::READY + row),
                Centre::Track => link(options::DELETE),
            };
        }
        for k in 0..options::PER_PAGE {
            let box_ = options::BOXES + k;
            self.option_mut(box_).links.left = match centre {
                Centre::Players if k < options::ROWS => link(options::READY + k),
                Centre::Players => link(box_),
                Centre::Track => link(options::ADD),
            };
        }
        self.option_mut(options::REVERSE).links.up = match centre {
            Centre::Players => link(options::MESSAGES + options::ROWS - 1),
            Centre::Track => link(options::END),
        };
        // A client chooses only its rows and QUIT, the host's game between them disabled.
        if self.net.role == Role::Client
            && let Some(&row) = self.net.room.mine.first()
        {
            self.option_mut(options::QUIT).links.left = link(options::READY + usize::from(row));
        }
    }

    /// Split screen's rows: the humans', named.
    fn show_split_rows(&mut self, centre: Centre) {
        let humans = self.humans();
        let names = self.settings.players.clone();
        for row in 0..options::ROWS {
            let own = centre == Centre::Players && row < humans;
            let state = |on: OptionState| if own { on } else { OptionState::Hidden };
            self.set_state(options::READY + row, state(OptionState::Selectable));
            self.set_state(options::MESSAGES + row, state(OptionState::Selectable));
            self.set_state(options::TEAMS + row, state(OptionState::Selectable));
            let name = self.option_mut(options::NAMES + row);
            name.state = state(OptionState::Disabled);
            if let Some(text) = names.get(row).filter(|_| own) {
                name.label.text.clone_from(text);
            }
        }
    }

    /// The track's plate and its buttons, or none.
    fn show_plate(&mut self, centre: Centre) {
        let track = centre == Centre::Track;
        let edits = match (self.lobby.game, self.lobby.kind) {
            (LobbyGame::Single, _)
            | (LobbyGame::Championship, ChampionshipKind::Custom | ChampionshipKind::RandomCars) => {
                OptionState::Selectable
            }
            (LobbyGame::Championship, _) => OptionState::Disabled,
        };
        let shown = |on: OptionState| if track { on } else { OptionState::Hidden };
        self.set_state(options::PLATE, shown(OptionState::Disabled));
        self.set_state(options::END, shown(OptionState::Selectable));
        self.set_state(options::ADD, shown(edits));
        self.set_state(options::DELETE, shown(edits));
        // The image is the dissolve's to draw.
        let preview = self.lobby.preview.filter(|_| track);
        let option = self.option_mut(options::PREVIEW);
        option.state = if preview.is_some() {
            OptionState::Disabled
        } else {
            OptionState::Hidden
        };
        if let OptionKind::Image { images } = &mut option.kind {
            *images = [NO_IMAGE; 3];
        }
    }

    /// How a new preview comes: at once over the players' rows, else dissolving.
    fn preview_change(&self) -> Change {
        match self.lobby.centre {
            Centre::Players => Change::AtOnce,
            Centre::Track => Change::Dissolving,
        }
    }

    /// The previewed track to the dissolve.
    fn show_preview(&mut self, change: Change) {
        if let Some(track) = self.lobby.preview {
            let direction = self.lobby.reverse;
            (self.lobby.dissolve).show(Preview { track, direction }, change);
        }
    }

    /// `MJ_VALIDATION_CIRCUIT` (109): the box's track previewed, forward.
    fn preview_box(&mut self) {
        let slot = self.focus - options::BOXES;
        let change = self.preview_change();
        self.lobby.preview = Some(self.lobby.page + slot);
        self.lobby.reverse = TrackDirection::Forward;
        self.show_preview(change);
        for box_slot in 0..options::PER_PAGE {
            if let OptionKind::CheckBox { checked, .. } =
                &mut self.option_mut(options::BOXES + box_slot).kind
            {
                *checked = box_slot == slot;
            }
        }
        self.show_centre(Centre::Track);
    }

    /// `MJ_EMPILE_CIRCUIT` (105): the previewed track joins a championship's list, reversed in a
    /// custom one when REVERSE is on, or becomes the single race.
    fn add_race(&mut self) {
        let Some(track) = self.lobby.preview else {
            return;
        };
        let lobby = &mut self.lobby;
        match lobby.game {
            LobbyGame::Championship => {
                if lobby.races.len() >= MOST_RACES {
                    return;
                }
                let direction = match lobby.kind {
                    ChampionshipKind::Custom => lobby.reverse,
                    _ => TrackDirection::Forward,
                };
                lobby.races.push(ChampionshipTrack { track, direction });
            }
            LobbyGame::Single => {
                lobby.races = vec![ChampionshipTrack {
                    track,
                    direction: lobby.reverse,
                }];
            }
        }
        self.show_races();
        self.set_state(options::DELETE, OptionState::Selectable);
    }

    /// `MJ_SUPPRESSION_CIRCUIT` (95): a listed race chosen, and previewed.
    fn select_race(&mut self) {
        let slot = self.focus - options::RACES;
        let Some(&race) = self.lobby.races.get(slot) else {
            return;
        };
        let change = self.preview_change();
        self.lobby.selected = Some(slot);
        self.lobby.preview = Some(race.track);
        self.lobby.reverse = race.direction;
        self.show_preview(change);
        self.show_centre(Centre::Track);
    }

    /// `MJ_DEPILE_CIRCUIT` (106): a championship loses the chosen race, a single race its track.
    /// *(The choice before any: not traced; the first.)*
    fn delete_race(&mut self) {
        let lobby = &mut self.lobby;
        match lobby.game {
            LobbyGame::Championship => {
                let slot = lobby.selected.take().unwrap_or(0);
                if slot < lobby.races.len() {
                    lobby.races.remove(slot);
                }
            }
            LobbyGame::Single => lobby.races.clear(),
        }
        self.show_races();
        self.set_state(options::DELETE, OptionState::Disabled);
    }

    /// `MJ_MIRROR_TRACK` (69): on the preview of a track with a mirrored version, the single race
    /// turns, or a custom championship's next race.
    fn reverse_preview(&mut self) {
        let Some(track) = self
            .lobby
            .preview
            .filter(|_| self.lobby.centre == Centre::Track)
        else {
            return;
        };
        if !self.catalog.tracks[track].mirrored {
            return;
        }
        let lobby = &mut self.lobby;
        let turns = match lobby.game {
            LobbyGame::Single => true,
            LobbyGame::Championship => lobby.kind == ChampionshipKind::Custom,
        };
        if !turns {
            return;
        }
        lobby.reverse = match lobby.reverse {
            TrackDirection::Forward => TrackDirection::Mirrored,
            TrackDirection::Mirrored => TrackDirection::Forward,
        };
        if lobby.game == LobbyGame::Single
            && let Some(race) = lobby.races.first_mut()
        {
            race.direction = lobby.reverse;
        }
        let preview = Preview {
            track,
            direction: lobby.reverse,
        };
        lobby.dissolve.show_again(preview);
        self.show_races();
    }

    /// `MJ_CIRCUITS_1732` (70): with more than 16 tracks, the next 16, wrapping, and the previewed
    /// track with them, dissolving in: page 1's track 1 becomes page 2's (BELTANE, AZTHEC); past
    /// the last, the first page's (`% 16`), or the last track. Without a preview the 16th track (−1
    /// + 16). The boxes selectable, the checked one kept.
    fn next_lobby_page(&mut self) {
        let count = self.catalog.tracks.len();
        if count <= options::PER_PAGE {
            return;
        }
        let per_page = options::PER_PAGE as isize;
        let mut preview = self.lobby.preview.map_or(-1, |t| t as isize) + per_page;
        self.lobby.page += options::PER_PAGE;
        if self.lobby.page >= count {
            self.lobby.page = 0;
            preview %= per_page;
        } else if preview >= count as isize {
            preview = count as isize - 1;
        }
        self.lobby.preview = usize::try_from(preview).ok();
        self.show_boxes(OptionState::Selectable);
        let checked = self
            .lobby
            .preview
            .and_then(|t| t.checked_sub(self.lobby.page))
            .filter(|&slot| slot < options::PER_PAGE);
        if let Some(slot) = checked
            && let OptionKind::CheckBox { checked, .. } =
                &mut self.option_mut(options::BOXES + slot).kind
        {
            *checked = true;
        }
        self.show_preview(Change::Dissolving);
        self.show_centre(Centre::Track);
    }

    /// The dissolve's frames, one per 60 Hz frame passed (`focus::STEP_MS`).
    pub(crate) fn step_lobby(&mut self, elapsed_ms: u32) {
        if self.menu_id() != MenuId::Lobby {
            return;
        }
        self.lobby.elapsed_ms += elapsed_ms;
        while self.lobby.elapsed_ms >= crate::focus::STEP_MS {
            self.lobby.elapsed_ms -= crate::focus::STEP_MS;
            self.lobby.dissolve.step(&mut self.random);
        }
    }

    /// The preview's image, whole or in blocks, over the plate (option 77).
    pub(crate) fn lobby_preview(&self, menu: MenuId) -> Vec<SpriteDraw> {
        if menu != MenuId::Lobby
            || self.lobby.centre != Centre::Track
            || self.lobby.preview.is_none()
        {
            return Vec::new();
        }
        self.lobby.dissolve.sprites(track_preview)
    }

    /// `MJ_OK_POUR_JOUER` (117): the box ticks; only remote players' count.
    fn toggle_ready(&mut self) {
        if let OptionKind::CheckBox { checked, .. } = &mut self.option_mut(self.focus).kind {
            *checked = !*checked;
        }
    }

    /// A message box: typed, then kept, as nobody receives it (`MJ_ENVOIE_MESSAGE`, 119).
    fn type_message(&mut self) {
        let option = self.focus;
        let OptionKind::EditBox(edit) = &self.option(option).kind else {
            return;
        };
        let (before, length) = (edit.text.clone(), edit.length);
        self.start_typing(Edit::new(
            option,
            Purpose::Message,
            String::new(),
            before,
            usize::try_from(length).unwrap_or(1),
            Filter::Text,
        ));
    }

    /// A message typed: it stays in its box, and in a session goes to the recipients.
    pub(crate) fn keep_message(&mut self, edit: &Edit) {
        if let OptionKind::EditBox(text) = &mut self.option_mut(edit.option).kind {
            text.text.clone_from(&edit.text);
        }
        if self.networked() {
            self.say(edit.option - options::MESSAGES, &edit.text);
        }
    }

    /// Continue (poly 17), as the frame callback enables it: a single race with its race, the
    /// random kinds with four, a custom one with two or more, the normal one always; not while
    /// RANDOM's choice is open.
    pub(crate) fn show_continue(&mut self) {
        if self.menu_id() != MenuId::Lobby {
            return;
        }
        let lobby = &self.lobby;
        let races = lobby.races.len();
        let ready = lobby.random_choice.is_none()
            && match lobby.game {
                LobbyGame::Single => races == 1,
                LobbyGame::Championship => match lobby.kind {
                    ChampionshipKind::Simple => races > 0,
                    ChampionshipKind::Custom => races >= 2,
                    ChampionshipKind::Random
                    | ChampionshipKind::RandomCars
                    | ChampionshipKind::RandomTracks => races == crate::championship::RANDOM_RACES,
                },
            };
        let ready = ready
            && match self.net.role {
                Role::Alone => true,
                Role::Host => self.others_ready(),
                Role::Client => false,
            };
        self.set_state(
            options::CONTINUE,
            if ready {
                OptionState::Selectable
            } else {
                OptionState::Disabled
            },
        );
    }

    /// `MJ_CHOIX_CONT` (112): the lobby's game to the menus; the car menu for both humans. *Port:*
    /// the car menu returns here; where the original's does is not traced.
    pub(crate) fn continue_lobby(&mut self) {
        if self.net.role == Role::Host {
            self.net.room.stage = Stage::Cars;
        }
        self.arm_timer();
        let lobby = self.lobby.clone();
        match lobby.game {
            LobbyGame::Single => {
                let Some(race) = lobby.races.first() else {
                    return;
                };
                self.mode = GameMode::SingleRace;
                self.one_player();
                self.track = race.track;
                self.direction = race.direction;
                self.first_turn();
            }
            LobbyGame::Championship => {
                self.start_championship(lobby.kind, lobby.races);
                self.championship.ranking = lobby.ranking;
                self.championship.team_of = self.session_teams().unwrap_or_default();
            }
        }
        self.duel = lobby.duel;
        self.menu_mut(MenuId::Cars).previous = MenuId::Lobby.id();
        self.enter(MenuId::Cars);
    }

    /// The preview's name, reversed when mirrored, and laps.
    pub(crate) fn lobby_texts(&self, menu: MenuId) -> Vec<TextDraw> {
        let mut texts = self.preview_texts(menu);
        texts.extend(self.countdown_text(menu));
        texts.extend(self.key_texts(menu));
        texts
    }

    fn preview_texts(&self, menu: MenuId) -> Vec<TextDraw> {
        let Some(track) = self
            .lobby
            .preview
            .filter(|_| menu == MenuId::Lobby && self.lobby.centre == Centre::Track)
        else {
            return Vec::new();
        };
        let entry = &self.catalog.tracks[track];
        let name = match self.lobby.reverse {
            TrackDirection::Forward => entry.name.clone(),
            TrackDirection::Mirrored => entry.name.chars().rev().collect(),
        };
        let laps = format!("{} {}", entry.laps, self.track_info.texts.laps);
        [(name, NAME_LINE), (laps, LAPS_LINE)]
            .into_iter()
            .map(|(text, y)| TextDraw {
                font: PREVIEW_FONT,
                size: TextSize::Full,
                x: PREVIEW_TEXT_X,
                y,
                text,
                tint: UNTINTED,
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::choice::{Outcome, RaceTrack};
    use crate::handlers::cars;
    use crate::navigation::tests::{click, front_end, unreached};
    use open_pod_input::Player;
    use options::*;

    const NEW: usize = 18;
    const MAIN_MENU: MenuId = MenuId::Main;
    const ARROW: usize = 88;

    /// Main menu → Multi Player → Split → OK: the lobby.
    pub(crate) fn lobby() -> Option<FrontEnd> {
        const MULTI_PLAYER: usize = 1;
        const SPLIT: usize = 0;
        const OK: usize = 27;
        let mut fe = front_end()?;
        click(&mut fe, MULTI_PLAYER);
        click(&mut fe, SPLIT);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), MenuId::Lobby);
        Some(fe)
    }

    fn state(fe: &FrontEnd, option: usize) -> OptionState {
        fe.option(option).state
    }

    /// The focus after an arrow from `from`.
    pub(crate) fn arrow(fe: &mut FrontEnd, from: usize, action: crate::front_end::Action) -> usize {
        fe.focus_on(from);
        fe.step(action);
        fe.focus
    }

    /// *Port:* the arrows reach the centre: from the game types Right, the players' rows, or
    /// the plate's DELETE with a track shown, whose ADD a box's Left reaches.
    #[test]
    fn the_arrows_reach_the_centre() {
        use crate::front_end::Action::{Left, Right};
        let Some(mut fe) = lobby() else {
            return;
        };
        assert_eq!(arrow(&mut fe, SINGLE, Right), READY);
        assert_eq!(arrow(&mut fe, CHAMPIONSHIP, Right), READY + 1);
        assert_eq!(
            arrow(&mut fe, POINTS, Right),
            BOXES + 7,
            "rows hidden: on to the boxes"
        );
        assert_eq!(unreached(&mut fe), [] as [usize; 0]);

        click(&mut fe, BOXES + 4);
        assert_eq!(unreached(&mut fe), [] as [usize; 0]);
        assert_eq!(arrow(&mut fe, SINGLE, Right), DELETE);
        assert_eq!(arrow(&mut fe, BOXES + 4, Left), ADD);
        assert_eq!(arrow(&mut fe, BOXES + 12, Left), ADD);

        click(&mut fe, END);
        assert_eq!(arrow(&mut fe, SINGLE, Right), READY);
        assert_eq!(arrow(&mut fe, BOXES, Left), READY);
    }

    fn images(fe: &FrontEnd, option: usize) -> [i32; 3] {
        match fe.option(option).kind {
            OptionKind::Image { images } => images,
            _ => panic!("not an image"),
        }
    }

    /// A fresh lobby: a single race, no kinds, no race, Continue off; a row for each human, named;
    /// − and + off.
    #[test]
    fn a_fresh_lobby_is_a_single_race() {
        let Some(fe) = lobby() else {
            return;
        };
        assert_eq!(fe.poly[poly::SINGLE], poly::ON);
        for option in [NORMAL, RANDOM, CUSTOM, CONTINUE] {
            assert_eq!(state(&fe, option), OptionState::Disabled, "option {option}");
        }
        for option in STEPS {
            assert_eq!(state(&fe, option), OptionState::Disabled);
        }
        for row in 0..2 {
            assert_eq!(state(&fe, READY + row), OptionState::Selectable);
            assert_eq!(state(&fe, NAMES + row), OptionState::Disabled);
            assert_eq!(fe.option(NAMES + row).label.text, fe.settings.players[row]);
        }
        assert_eq!(state(&fe, READY + 2), OptionState::Hidden);
        for option in [PREVIEW, PLATE, ADD, DELETE, END, RACES] {
            assert_eq!(state(&fe, option), OptionState::Hidden, "option {option}");
        }
        assert_eq!(state(&fe, BOXES), OptionState::Selectable);
    }

    /// A single race: a box previews, ADD takes it, REVERSE turns it, Continue opens the cars
    /// for player 1 then 2, and the race runs on it.
    #[test]
    fn a_single_race_runs_on_the_added_track() {
        let Some(mut fe) = lobby() else {
            return;
        };
        let track = 2;
        click(&mut fe, BOXES + track);
        assert_eq!(fe.lobby.centre, Centre::Track);
        assert_eq!(state(&fe, READY), OptionState::Hidden);
        // From the players' rows at once, whole.
        let whole = |track, mirror| SpriteDraw {
            id: track_preview(track),
            x: 188,
            y: 70,
            mirror,
            part: None,
            size: None,
        };
        assert_eq!(
            fe.lobby_preview(MenuId::Lobby),
            [whole(track, open_pod_frame::SpriteMirror::None)]
        );
        assert_eq!(fe.lobby_texts(MenuId::Lobby).len(), 2);

        click(&mut fe, ADD);
        assert_eq!(state(&fe, CONTINUE), OptionState::Selectable);
        assert_eq!(images(&fe, RACES)[1], track_preview(track) + 1);
        click(&mut fe, REVERSE);
        assert_eq!(fe.lobby.races[0].direction, TrackDirection::Mirrored);
        // REVERSE flips the preview, dissolving it in.
        settle(&mut fe);
        assert_eq!(
            fe.lobby_preview(MenuId::Lobby),
            [whole(track, open_pod_frame::SpriteMirror::Horizontal)]
        );
        assert_eq!(images(&fe, RACES)[1], track_preview(track) + 2);
        click(&mut fe, DELETE);
        assert_eq!(state(&fe, CONTINUE), OptionState::Disabled);
        click(&mut fe, ADD);
        click(&mut fe, END);
        assert_eq!(state(&fe, READY), OptionState::Selectable);

        click(&mut fe, CONTINUE);
        assert_eq!(
            (fe.menu_id(), fe.turns.chooser),
            (MenuId::Cars, Player::One)
        );
        assert!(click(&mut fe, cars::GO).is_none());
        assert_eq!(fe.turns.chooser, Player::Two);
        click(&mut fe, cars::NEXT);
        let Some(Outcome::Race(choice)) = click(&mut fe, cars::GO) else {
            panic!("no race");
        };
        assert_eq!(
            (choice.track, choice.direction, choice.championship),
            (RaceTrack::Listed(track), TrackDirection::Mirrored, None)
        );
        assert!(choice.second.is_some());
    }

    /// CHPSHIP: the normal championship of the first 16 tracks; NORMAL disables the boxes and
    /// counts points; POINTS turns the ranking to time; Continue starts it.
    #[test]
    fn a_normal_championship_of_sixteen() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, CHAMPIONSHIP);
        assert_eq!(fe.lobby.races.len(), MOST_RACES);
        assert_eq!(state(&fe, RACES + 15), OptionState::Selectable);
        assert_eq!(state(&fe, CONTINUE), OptionState::Selectable);
        for option in [NORMAL, RANDOM, CUSTOM] {
            assert_eq!(state(&fe, option), OptionState::Selectable);
        }
        click(&mut fe, POINTS);
        assert_eq!(fe.poly[poly::POINTS], poly::TIME);
        // Lit, NORMAL does nothing; after CUSTOM it is the normal one again, by points.
        click(&mut fe, NORMAL);
        assert_eq!(fe.lobby.ranking, Ranking::Time);
        click(&mut fe, CUSTOM);
        click(&mut fe, NORMAL);
        assert_eq!(state(&fe, BOXES), OptionState::Disabled);
        assert_eq!(fe.lobby.ranking, Ranking::Points);
        click(&mut fe, POINTS);

        click(&mut fe, CONTINUE);
        assert_eq!(fe.menu_id(), MenuId::Cars);
        assert_eq!(fe.championship.tracks.len(), MOST_RACES);
        assert_eq!(fe.championship.ranking, Ranking::Time);
    }

    /// CUSTOM: two races at least; a chosen race is deleted; REVERSE turns the next one.
    #[test]
    fn a_custom_championship_lists_its_races() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, CHAMPIONSHIP);
        click(&mut fe, CUSTOM);
        assert_eq!(fe.lobby.races, []);
        assert_eq!(state(&fe, CONTINUE), OptionState::Disabled);
        click(&mut fe, BOXES);
        click(&mut fe, REVERSE);
        click(&mut fe, ADD);
        assert_eq!(state(&fe, CONTINUE), OptionState::Disabled);
        click(&mut fe, BOXES + 1);
        click(&mut fe, ADD);
        click(&mut fe, BOXES + 3);
        click(&mut fe, ADD);
        assert_eq!(
            fe.lobby.races,
            [
                ChampionshipTrack {
                    track: 0,
                    direction: TrackDirection::Mirrored
                },
                ChampionshipTrack::forward(1),
                ChampionshipTrack::forward(3),
            ]
        );
        assert_eq!(state(&fe, CONTINUE), OptionState::Selectable);
        click(&mut fe, RACES + 1);
        assert_eq!(fe.lobby.preview, Some(1));
        click(&mut fe, DELETE);
        assert_eq!(fe.lobby.races.len(), 2);
        assert_eq!(fe.lobby.races[1].track, 3);
        assert_eq!(state(&fe, RACES + 2), OptionState::Hidden);
    }

    /// RANDOM's choice: only TRACKS, BOTH and CARS selectable; TRACKS draws four races and
    /// puts the states back; CARS waits for four listed.
    #[test]
    fn random_offers_tracks_both_and_cars() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, CHAMPIONSHIP);
        click(&mut fe, RANDOM);
        for option in [NORMAL, RANDOM, CUSTOM] {
            assert_eq!(state(&fe, option), OptionState::Selectable);
            assert_eq!(fe.poly[option - 1], poly::CHOOSING);
        }
        for option in [SINGLE, CHAMPIONSHIP, NEW, CONTINUE, QUIT, BOXES] {
            assert_eq!(state(&fe, option), OptionState::Disabled, "option {option}");
        }
        click(&mut fe, NORMAL);
        assert_eq!(fe.lobby.kind, ChampionshipKind::RandomTracks);
        assert_eq!(fe.poly[poly::RANDOM], poly::RANDOM_TRACKS);
        assert_eq!(fe.lobby.races.len(), 4);
        assert_eq!(state(&fe, QUIT), OptionState::Selectable);
        assert_eq!(state(&fe, CONTINUE), OptionState::Selectable);

        click(&mut fe, RANDOM);
        click(&mut fe, CUSTOM);
        assert_eq!(fe.lobby.kind, ChampionshipKind::RandomCars);
        assert_eq!(state(&fe, CONTINUE), OptionState::Disabled);
        for track in 0..4 {
            click(&mut fe, BOXES + track);
            click(&mut fe, ADD);
        }
        assert_eq!(state(&fe, CONTINUE), OptionState::Selectable);

        click(&mut fe, RANDOM);
        click(&mut fe, RANDOM);
        assert_eq!(fe.lobby.kind, ChampionshipKind::Random);
        assert_eq!(fe.poly[poly::RANDOM], poly::RANDOM_BOTH);
    }

    /// DUEL: the race without computer drivers, a single race's and a
    /// championship's; off, the options' number, but every one in a normal championship.
    #[test]
    fn a_duel_races_without_computer_drivers() {
        const SETTING: u8 = 2;
        let race = |duel: bool, championship: bool| {
            let mut fe = lobby()?;
            fe.settings.opponents = SETTING;
            if championship {
                click(&mut fe, CHAMPIONSHIP);
            } else {
                click(&mut fe, BOXES);
                click(&mut fe, ADD);
            }
            if duel {
                click(&mut fe, DUEL);
            }
            click(&mut fe, CONTINUE);
            click(&mut fe, cars::GO);
            click(&mut fe, cars::NEXT);
            let choice = match click(&mut fe, cars::GO) {
                Some(Outcome::Race(choice)) => choice,
                _ => match click(&mut fe, 0) {
                    Some(Outcome::Race(choice)) => choice,
                    _ => panic!("no race"),
                },
            };
            Some(choice.options.opponents)
        };
        for championship in [false, true] {
            let Some(opponents) = race(true, championship) else {
                return;
            };
            assert_eq!(opponents, 0, "championship {championship}");
        }
        assert_eq!(race(false, false), Some(SETTING));
        assert_eq!(race(false, true), Some(crate::handlers::ALL_OPPONENTS));
    }

    /// The levels: hard forces SECTOR and locks the damage; easy frees it.
    #[test]
    fn the_difficulty_brings_its_damage() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, DIFFICULTY[2]);
        assert_eq!(fe.settings.damage, DamageMode::Local);
        for option in DAMAGE {
            assert_eq!(state(&fe, option), OptionState::Disabled);
        }
        click(&mut fe, DIFFICULTY[0]);
        assert_eq!(fe.settings.damage, DamageMode::Off);
        click(&mut fe, DAMAGE[2]);
        assert_eq!(fe.settings.damage, DamageMode::Local);
        click(&mut fe, DIFFICULTY[1]);
        assert_eq!(state(&fe, DAMAGE[0]), OptionState::Disabled);
        assert_eq!(fe.poly[poly::DAMAGE], poly::DIM);
    }

    /// Frames of 60 Hz until the dissolve rests.
    fn settle(fe: &mut FrontEnd) {
        for _ in 0..120 {
            fe.update(&crate::front_end::MenuInput {
                elapsed_ms: crate::focus::STEP_MS,
                ..crate::front_end::MenuInput::default()
            });
        }
    }

    /// Another box over a shown track: the old image falls out in blocks, the new one rises in;
    /// the arrow takes the preview to the next page's.
    #[test]
    fn the_preview_dissolves_and_the_arrow_takes_it_along() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, BOXES);
        click(&mut fe, BOXES + 1);
        fe.update(&crate::front_end::MenuInput {
            elapsed_ms: crate::focus::STEP_MS,
            ..crate::front_end::MenuInput::default()
        });
        let blocks = fe.lobby_preview(MenuId::Lobby);
        assert!(blocks.len() > 1, "in blocks");
        assert!(blocks.iter().all(|s| s.id == track_preview(0)));
        settle(&mut fe);
        assert_eq!(fe.lobby_preview(MenuId::Lobby).len(), 1);
        assert_eq!(fe.lobby_preview(MenuId::Lobby)[0].id, track_preview(1));

        click(&mut fe, ARROW);
        assert_eq!(fe.lobby.preview, Some(PER_PAGE + 1));
        assert!(matches!(
            fe.option(BOXES + 1).kind,
            OptionKind::CheckBox { checked: true, .. }
        ));
        settle(&mut fe);
        assert_eq!(
            fe.lobby_preview(MenuId::Lobby)[0].id,
            track_preview(PER_PAGE + 1)
        );
        // Past the last track: the first page's.
        click(&mut fe, ARROW);
        assert_eq!((fe.lobby.page, fe.lobby.preview), (0, Some(1)));
    }

    /// The arrow pages the boxes, wrapping; NEW starts over; QUIT leaves for the main menu.
    #[test]
    fn the_arrow_pages_and_quit_leaves() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, ARROW);
        assert_eq!(fe.lobby.page, PER_PAGE);
        assert_eq!(state(&fe, BOXES + 3), OptionState::Selectable);
        assert_eq!(state(&fe, BOXES + 4), OptionState::Hidden);
        click(&mut fe, BOXES + 1);
        assert_eq!(fe.lobby.preview, Some(PER_PAGE + 1));
        click(&mut fe, ARROW);
        assert_eq!((fe.lobby.page, fe.lobby.preview), (0, Some(1)));

        click(&mut fe, CHAMPIONSHIP);
        click(&mut fe, NEW);
        assert_eq!(fe.lobby.game, LobbyGame::Single);
        assert_eq!(fe.lobby.races, []);
        click(&mut fe, QUIT);
        assert_eq!(fe.menu_id(), MAIN_MENU);
    }

    /// Right from the game types beside a hidden row (split screen's third) passes it to
    /// the boxes.
    #[test]
    fn right_from_the_game_types_reaches_the_boxes() {
        let Some(mut fe) = lobby() else {
            return;
        };
        click(&mut fe, SINGLE);
        click(&mut fe, DUEL);
        let boxes = BOXES..BOXES + PER_PAGE;
        for option in [DUEL, POINTS] {
            fe.focus = option;
            fe.step(crate::Action::Right);
            assert!(boxes.contains(&fe.focus), "from {option}: {}", fe.focus);
        }
    }
}
