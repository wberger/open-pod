// SPDX-License-Identifier: GPL-3.0-or-later
//! The championships: every listed track in turn, or the player's list, or four random tracks; its
//! laps each, points for the finishers, the standings after each race.
//!
//! ```text
//! race mode ─ 19 / 20 ─ menu 40 ─ New ─ cars ─ GO ─ menu 21 ─ OK (169) ─ race
//!         │            (20: New ─ tracks, listed ─ OK ─ cars)                 │
//!         ├ 21 / 158 ─ cars (four random tracks)                              │
//!         └ 157 ─ tracks, four listed ─ OK ─ cars                             │
//!   ┌──────────────── Continue (171) ─ menu 20 ─ OK (169) ─ race ◄─────────┤
//!   │                                                                      ▼
//!   └─ menu 60: Restart (163), this race (164), overall (165), Continue, Quit (172)
//! ```
//!
//! The last race's Continue ends the championship on the main menu. Menu 40 also loads a saved
//! championship, menu 60's Save saves one (`championship_files`). The track menu lists the tracks
//! of a custom one (`track_list`).

use open_pod_data::Offer;
use open_pod_formats::championship_save::SaveKind;
use open_pod_formats::track::TrackDirection;
use open_pod_math::Fixed;
use serde::{Deserialize, Serialize};

use crate::choice::{Carry, ChampionshipRace, Grid, Outcome, Showing};
use crate::front_end::{FrontEnd, TOP_MENU};
use crate::handlers::{CARS, DISABLED, Flow, HIDDEN, SELECTABLE, TRACKS};
use crate::results::{Finish, ResultRow};
use crate::teams::Team;
use crate::time_attack::GameMode;
use open_pod_frame::{MenuFrame, SpriteDraw};
use open_pod_math::Rand;

/// The menus: load or start, the first race's track, the next race's, the standings.
pub(crate) const START: i32 = 40;
pub(crate) const NEXT_TRACK: i32 = 20;
pub(crate) const FIRST_TRACK: i32 = 21;
pub(crate) const STANDINGS: i32 = 60;

const CHOIX_MODE_COURSE_CHAMPIONNAT_SIMPLE: u16 = 19;
const CHOIX_MODE_COURSE_CHAMPIONNAT_CUSTOM: u16 = 20;
const CHOIX_MODE_COURSE_CHAMPIONNAT_RANDOM: u16 = 21;
const CHOIX_MODE_COURSE_RANDOMCARS: u16 = 157;
const CHOIX_MODE_COURSE_RANDOMTRACK: u16 = 158;
const PASSER_AU_MENU_17: u16 = 245;
const VISUCIRCUIT_OK: u16 = 169;
const FCCHAMP_RESTART: u16 = 163;
const FCCHAMP_SHOW_PILOTSRANKINGS: u16 = 164;
const FCCHAMP_SHOW_PILOTSGENERAL: u16 = 165;
const FCCHAMP_SHOW_TEAMSRANKINGS: u16 = 166;
const FCCHAMP_SHOW_TEAMSGENERAL: u16 = 167;
const FCCHAMP_OK: u16 = 168;
const INIT_MENU_FCCHAMP: u16 = 170;
const FCCHAMP_CONTINUE: u16 = 171;
const FCCHAMP_QUITMAINMENU: u16 = 172;
const FCCHAMP_INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT: u16 = 173;
const PASSER_AU_MENU_24: u16 = 246;
const FAIT_INIT_NEW_CHAMP: u16 = 249;
const FCCHAMP_BACK2MAIN: u16 = 250;
const GOTO_CIRCUIT_VERT: u16 = 254;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 21] = [
    CHOIX_MODE_COURSE_CHAMPIONNAT_SIMPLE,
    CHOIX_MODE_COURSE_CHAMPIONNAT_CUSTOM,
    CHOIX_MODE_COURSE_CHAMPIONNAT_RANDOM,
    CHOIX_MODE_COURSE_RANDOMCARS,
    CHOIX_MODE_COURSE_RANDOMTRACK,
    PASSER_AU_MENU_17,
    VISUCIRCUIT_OK,
    FCCHAMP_RESTART,
    FCCHAMP_SHOW_PILOTSRANKINGS,
    FCCHAMP_SHOW_PILOTSGENERAL,
    FCCHAMP_SHOW_TEAMSRANKINGS,
    FCCHAMP_SHOW_TEAMSGENERAL,
    FCCHAMP_OK,
    INIT_MENU_FCCHAMP,
    FCCHAMP_CONTINUE,
    FCCHAMP_QUITMAINMENU,
    FCCHAMP_INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT,
    PASSER_AU_MENU_24,
    FAIT_INIT_NEW_CHAMP,
    FCCHAMP_BACK2MAIN,
    GOTO_CIRCUIT_VERT,
];

/// A simple championship's most races.
pub(crate) const MOST_RACES: usize = 16;
/// A random championship's races.
pub(crate) const RANDOM_RACES: usize = 4;
/// Menu 40's New (`PV_MENU40_NEW`, variable 47): 0 on to the cars (246), 10 on to the track
/// menu (245) for a custom championship.
const NEW_VARIABLE: usize = 47;
const NEW_TO_CARS: i32 = 0;
const NEW_TO_TRACKS: i32 = 10;
/// A racer who did not finish counts the last finisher's time plus a minute.
const NOT_FINISHED_PENALTY: Fixed = Fixed::from_int(60);

/// Menu 60's Save, which `DFMSAVE` offers.
pub(crate) const SAVE_OPTION: usize = standings::SAVE;

/// Menu 60's options.
mod standings {
    pub(super) const RESTART: usize = 1;
    pub(super) const THIS_RACE: usize = 2;
    pub(super) const OVERALL: usize = 3;
    /// The team pages: shown, not chosen, without teams.
    pub(super) const TEAMS: [usize; 2] = [4, 5];
    pub(super) const CONTINUE: usize = 7;
    pub(super) const SAVE: usize = 9;
    pub(super) const QUIT: usize = 10;
    pub(super) const OK: usize = 11;
    pub(super) const QUESTION: usize = 12;
    pub(super) const YES: usize = 13;
    pub(super) const NO: usize = 14;
    /// The panel's pictures, shown on page 0.
    pub(super) const PANEL: [usize; 3] = [0, 6, 8];
    /// Pictures 22 and 23, always hidden.
    pub(super) const UNUSED: [usize; 2] = [16, 17];
    pub(super) const COUNT: usize = 18;
}

/// Menus 20 and 21: the preview's frame, the setup screen's button.
mod preview {
    pub(super) const FRAME: usize = 1;
    /// Disabled with a random car.
    pub(super) const SETUP: usize = 2;
    /// Menu 20's edit box, "100" top left.
    pub(super) const VALUE: usize = 3;
    /// A preview's size (`MIMG\PREVIEW`): 288 × 167.
    pub(super) const SIZE: (i32, i32) = (288, 167);
}

/// What menu 60 shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    /// The buttons.
    #[default]
    Buttons,
    /// The race's ranking.
    ThisRace,
    /// The standings.
    Overall,
    /// The teams' race.
    TeamsThisRace,
    /// The teams' standings.
    TeamsOverall,
    /// Quit to the main menu? (5)
    Quit,
}

/// The kinds of championship: who lists the tracks, who picks the car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ChampionshipKind {
    /// Every listed track (`0x0A`).
    #[default]
    Simple,
    /// The player lists up to 16 (`0x8A`).
    Custom,
    /// Four random tracks, a random car (`0x180A`).
    Random,
    /// The player lists four; a random car (`0x100A`).
    RandomCars,
    /// Four random tracks (`0x80A`).
    RandomTracks,
}

impl ChampionshipKind {
    const KINDS: [Self; 5] = [
        Self::Simple,
        Self::Custom,
        Self::Random,
        Self::RandomCars,
        Self::RandomTracks,
    ];

    /// The game mode word.
    pub(crate) fn mode(self) -> u32 {
        match self {
            Self::Simple => 0x0A,
            Self::Custom => 0x8A,
            Self::Random => 0x180A,
            Self::RandomCars => 0x100A,
            Self::RandomTracks => 0x80A,
        }
    }

    pub(crate) fn from_mode(mode: u32) -> Option<Self> {
        Self::KINDS.into_iter().find(|kind| kind.mode() == mode)
    }

    /// Its saves' extension.
    pub(crate) fn save_kind(self) -> SaveKind {
        match self {
            Self::Simple => SaveKind::Simple,
            Self::Custom => SaveKind::Custom,
            Self::Random => SaveKind::RandomBoth,
            Self::RandomCars => SaveKind::RandomCars,
            Self::RandomTracks => SaveKind::RandomTracks,
        }
    }

    /// The game draws the player's car (`0x1000`).
    pub(crate) fn random_car(self) -> bool {
        matches!(self, Self::Random | Self::RandomCars)
    }

    /// The most tracks the player lists in the track menu, none when the game lists them.
    pub(crate) fn most_listed(self) -> Option<usize> {
        match self {
            Self::Custom => Some(MOST_RACES),
            Self::RandomCars => Some(RANDOM_RACES),
            Self::Simple | Self::Random | Self::RandomTracks => None,
        }
    }

    /// Only the simple and custom ones save.
    pub(crate) fn saves(self) -> bool {
        matches!(self, Self::Simple | Self::Custom)
    }
}

/// How the standings rank: the lobby's POINTS button chooses; every other championship counts
/// points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Ranking {
    /// Points, then time.
    #[default]
    Points,
    /// Total time, then points.
    Time,
}

/// A championship race's track and direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChampionshipTrack {
    /// By catalog place.
    pub(crate) track: usize,
    #[serde(with = "crate::net_lobby::DirectionDef")]
    pub(crate) direction: TrackDirection,
}

impl ChampionshipTrack {
    pub(crate) fn forward(track: usize) -> Self {
        Self {
            track,
            direction: TrackDirection::Forward,
        }
    }
}

/// A racer's championship: name, points and time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Standing {
    pub(crate) name: String,
    pub(crate) points: i32,
    pub(crate) time: Fixed,
}

/// What a race gave a racer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Score {
    pub(crate) racer: usize,
    pub(crate) points: i32,
    pub(crate) time: Fixed,
}

/// The championship's state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Championship {
    pub(crate) kind: ChampionshipKind,
    pub(crate) ranking: Ranking,
    /// The races' tracks.
    pub(crate) tracks: Vec<ChampionshipTrack>,
    /// Races done.
    pub(crate) done: usize,
    /// By racer slot.
    pub(crate) standings: Vec<Standing>,
    /// The last race's scores, by finishing order, which a restart takes back.
    pub(crate) scores: Vec<Score>,
    /// The racers by standing.
    pub(crate) overall: Vec<usize>,
    pub(crate) page: Page,
    /// The racers of this machine's humans, player 1 first.
    pub(crate) mine: Vec<usize>,
    /// Team play: each racer's team number; empty without teams.
    pub(crate) team_of: Vec<u8>,
    /// The teams: this race's, the championship's.
    pub(crate) race_teams: Vec<Team>,
    pub(crate) overall_teams: Vec<Team>,
    /// The damage the next race starts with.
    carry: Carry,
    /// The next race's grid.
    grid: Grid,
}

/// A race's scores: a finisher `racers − rank + 1` points and its total; a racer still driving no
/// points and the last finisher's total plus a minute, or 0 when nobody finished.
pub(crate) fn score(rows: &[ResultRow]) -> Vec<Score> {
    let racers = rows.len() as i32;
    let last_finish = rows.iter().rev().find_map(|row| match row.finish {
        Finish::Finished(total) => Some(total),
        Finish::Running => None,
    });
    rows.iter()
        .enumerate()
        .map(|(rank, row)| match row.finish {
            Finish::Finished(total) => Score {
                racer: row.racer,
                points: racers - rank as i32,
                time: total,
            },
            Finish::Running => Score {
                racer: row.racer,
                points: 0,
                time: last_finish.map_or(Fixed::ZERO, |t| t + NOT_FINISHED_PENALTY),
            },
        })
        .collect()
}

/// The time a racer who did not finish is shown and counted with.
pub(crate) fn penalty_time(rows: &[ResultRow]) -> Fixed {
    score(rows)
        .into_iter()
        .zip(rows)
        .find(|(_, row)| row.finish == Finish::Running)
        .map_or(Fixed::ZERO, |(s, _)| s.time)
}

/// The standings' order: by points, more first, then time, less first; or by time, then points;
/// then the order before *(inferred)*.
pub(crate) fn overall_order(
    standings: &[Standing],
    before: &[usize],
    ranking: Ranking,
) -> Vec<usize> {
    let place = |racer: usize| before.iter().position(|&r| r == racer).unwrap_or(racer);
    let mut order: Vec<usize> = (0..standings.len()).collect();
    order.sort_by(|&a, &b| {
        let (sa, sb) = (&standings[a], &standings[b]);
        let points = sb.points.cmp(&sa.points);
        let time = sa.time.cmp(&sb.time);
        match ranking {
            Ranking::Points => points.then(time),
            Ranking::Time => time.then(points),
        }
        .then(place(a).cmp(&place(b)))
    });
    order
}

impl Championship {
    /// A new championship of its tracks: no points, no times.
    pub(crate) fn new(kind: ChampionshipKind, tracks: Vec<ChampionshipTrack>) -> Self {
        Self {
            kind,
            tracks,
            ..Self::default()
        }
    }

    /// `FAIT_INIT_NEW_CHAMP`: the same tracks, the points and times cleared.
    fn restart(&mut self) {
        *self = Self {
            ranking: self.ranking,
            team_of: std::mem::take(&mut self.team_of),
            ..Self::new(self.kind, std::mem::take(&mut self.tracks))
        };
    }

    /// The damage a race starts with: none with a random car, whose damage is not restored.
    fn carry(&self, carry: Carry) -> Carry {
        if self.kind.random_car() {
            Carry::Fresh
        } else {
            carry
        }
    }

    /// The race's scores entered: names and sums by racer, the standings sorted.
    pub(crate) fn enter(&mut self, rows: &[ResultRow]) {
        let scores = score(rows);
        for (score, row) in scores.iter().zip(rows) {
            if self.standings.len() <= score.racer {
                self.standings.resize(score.racer + 1, Standing::default());
            }
            let standing = &mut self.standings[score.racer];
            standing.name.clone_from(&row.name);
            standing.points += score.points;
            standing.time += score.time;
        }
        self.scores = scores;
        self.mine = (rows.iter())
            .filter(|row| row.player)
            .map(|row| row.racer)
            .collect();
        self.mine.sort_unstable();
        self.overall = overall_order(&self.standings, &self.overall, self.ranking);
        self.rank_teams();
    }

    /// The teams of this race and of the championship.
    fn rank_teams(&mut self) {
        if self.team_of.is_empty() {
            return;
        }
        let before = std::mem::take(&mut self.overall_teams);
        self.race_teams =
            crate::teams::race_teams(&self.team_of, &self.scores, self.ranking, &before);
        self.overall_teams = crate::teams::overall_teams(
            &self.team_of,
            &self.standings,
            &self.scores,
            self.ranking,
            &before,
        );
    }

    /// `FCCHAMP_RESTART`: the race's scores taken back.
    fn take_back(&mut self) {
        for score in std::mem::take(&mut self.scores) {
            let standing = &mut self.standings[score.racer];
            standing.points -= score.points;
            standing.time -= score.time;
        }
        self.overall = overall_order(&self.standings, &self.overall, self.ranking);
    }

    /// The last race is done.
    pub(crate) fn last_race(&self) -> bool {
        self.done + 1 == self.tracks.len()
    }
}

impl FrontEnd {
    pub(crate) fn run_championship(&mut self, function: u16) -> Option<Flow> {
        if self.choose_championship(function) {
            return Some(Flow::Continue);
        }
        match function {
            // New: the championship reset, on to the cars or, custom, to the track menu.
            FAIT_INIT_NEW_CHAMP | PASSER_AU_MENU_24 => {
                self.championship.restart();
                self.first_turn();
                self.menu_mut(CARS).previous = START;
                self.enter(CARS);
                return Some(Flow::Handled);
            }
            PASSER_AU_MENU_17 => {
                self.championship.restart();
                self.first_turn();
                self.menu_mut(TRACKS).previous = START;
                self.menu_mut(CARS).previous = TRACKS;
                self.enter(TRACKS);
                return Some(Flow::Handled);
            }
            GOTO_CIRCUIT_VERT | FCCHAMP_INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT => {
                self.init_preview();
                return Some(Flow::Continue);
            }
            VISUCIRCUIT_OK => return Some(Flow::Outcome(self.see_track())),
            INIT_MENU_FCCHAMP => {
                self.show_page(Page::Buttons);
                self.show_timer();
                return Some(Flow::Continue);
            }
            // The race taken back and run again, from its start's damage.
            FCCHAMP_RESTART => {
                self.championship.take_back();
                self.championship.carry = self.championship.carry(Carry::RaceStart);
                self.championship.grid = Grid::Again;
                return Some(Flow::Outcome(Outcome::Race(Box::new(self.race_choice()))));
            }
            FCCHAMP_SHOW_PILOTSRANKINGS => self.show_page(Page::ThisRace),
            FCCHAMP_SHOW_PILOTSGENERAL => self.show_page(Page::Overall),
            FCCHAMP_SHOW_TEAMSRANKINGS => self.show_page(Page::TeamsThisRace),
            FCCHAMP_SHOW_TEAMSGENERAL => self.show_page(Page::TeamsOverall),
            FCCHAMP_OK => {
                self.show_page(Page::Buttons);
                self.focus_on(standings::CONTINUE);
            }
            FCCHAMP_CONTINUE => return Some(self.next_race()),
            FCCHAMP_QUITMAINMENU => {
                self.show_page(Page::Quit);
                self.focus_on(standings::NO);
            }
            // Yes: the main menu, no outro; out of the session.
            FCCHAMP_BACK2MAIN => {
                if self.focus == standings::YES {
                    self.leave_championship();
                    self.quit_session();
                } else {
                    self.show_page(Page::Buttons);
                    self.focus_on(standings::CONTINUE);
                }
            }
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// The race mode's championships; their buttons then open menu 40, the cars or the tracks.
    /// False for other functions.
    fn choose_championship(&mut self, function: u16) -> bool {
        match function {
            CHOIX_MODE_COURSE_CHAMPIONNAT_SIMPLE => {
                let tracks = (0..self.catalog.tracks.len().min(MOST_RACES))
                    .map(ChampionshipTrack::forward)
                    .collect();
                self.start_championship(ChampionshipKind::Simple, tracks);
                self.poly[NEW_VARIABLE] = NEW_TO_CARS;
                self.menu_mut(CARS).previous = START;
            }
            CHOIX_MODE_COURSE_CHAMPIONNAT_CUSTOM => {
                self.start_championship(ChampionshipKind::Custom, Vec::new());
                self.poly[NEW_VARIABLE] = NEW_TO_TRACKS;
                self.menu_mut(CARS).previous = TRACKS;
                self.menu_mut(TRACKS).previous = START;
            }
            CHOIX_MODE_COURSE_RANDOMCARS => {
                self.start_championship(ChampionshipKind::RandomCars, Vec::new());
                self.menu_mut(CARS).previous = TRACKS;
            }
            CHOIX_MODE_COURSE_CHAMPIONNAT_RANDOM | CHOIX_MODE_COURSE_RANDOMTRACK => {
                let kind = if function == CHOIX_MODE_COURSE_RANDOMTRACK {
                    ChampionshipKind::RandomTracks
                } else {
                    ChampionshipKind::Random
                };
                self.random = Rand::from_clock();
                let tracks = self.random_tracks();
                self.start_championship(kind, tracks);
            }
            _ => return false,
        }
        true
    }

    /// A championship of these tracks begins, for the humans on the screen; player 1 chooses
    /// a car first.
    pub(crate) fn start_championship(
        &mut self,
        kind: ChampionshipKind,
        tracks: Vec<ChampionshipTrack>,
    ) {
        self.mode = GameMode::Championship;
        self.one_player();
        self.first_turn();
        self.championship = Championship::new(kind, tracks);
    }

    /// Four random tracks, each mirrored at random where it can be.
    pub(crate) fn random_tracks(&mut self) -> Vec<ChampionshipTrack> {
        let count = self.catalog.tracks.len();
        let mut tracks: Vec<ChampionshipTrack> = (0..RANDOM_RACES)
            .map(|_| ChampionshipTrack::forward(self.random.below(count)))
            .collect();
        if self.mirrors_unlocked() {
            for race in &mut tracks {
                if self.catalog.tracks[race.track].mirrored && self.random.below(2) == 1 {
                    race.direction = TrackDirection::Mirrored;
                }
            }
        }
        tracks
    }

    /// Menus 20 and 21's init: the preview's frame shown, the setup button, disabled with a random
    /// car. Menu 20's edit box is hidden *(port: the original does not show it; what hides it is
    /// not traced, as its init and drawing leave it)*.
    fn init_preview(&mut self) {
        self.split_setup = crate::handlers::SplitSetup::Closed;
        self.set_state(preview::FRAME, DISABLED);
        let setup = if self.championship.kind.random_car() {
            DISABLED
        } else {
            SELECTABLE
        };
        self.set_state(preview::SETUP, setup);
        if self.menu_id() == NEXT_TRACK {
            self.set_state(preview::VALUE, HIDDEN);
        }
        // In a session the box is the timer's.
        self.show_timer();
    }

    /// `VISUCIRCUIT_OK`: the track seen, the race; its damage is the last race's, kept now. In a
    /// session the timer is armed again.
    pub(crate) fn see_track(&mut self) -> Outcome {
        let championship = &mut self.championship;
        (championship.carry, championship.grid) = if championship.done == 0 {
            (Carry::Fresh, Grid::Standard)
        } else {
            (championship.carry(Carry::LastRace), Grid::Reversed)
        };
        self.arm_timer();
        Outcome::Race(Box::new(self.race_choice()))
    }

    /// `FCCHAMP_CONTINUE`: one more race done; on to the next track, or after the last, the outro
    /// and the main menu.
    pub(crate) fn next_race(&mut self) -> Flow {
        let championship = &mut self.championship;
        championship.done += 1;
        if championship.done < championship.tracks.len() {
            return Flow::Continue;
        }
        self.end_championship();
        Flow::Handled
    }

    /// The outro follows a championship that is not custom or random, won when a human leads the
    /// standings. Won, it opens the difficulty's mirrored tracks and keeps those `MIROR` opened.
    fn end_championship(&mut self) {
        // A session's goes back to its lobby: no outro, nothing opened.
        if self.networked() {
            self.mode = GameMode::SingleRace;
            self.race_over();
            self.enter(crate::lobby::LOBBY);
            return;
        }
        let championship = &self.championship;
        if championship.kind == ChampionshipKind::Simple {
            let leader = championship.overall.first().copied();
            let won = leader.is_some_and(|racer| racer < self.humans());
            self.requests.showing = Some(if won {
                let settings = &mut self.settings;
                settings.mirrors = settings
                    .mirrors
                    .union(self.cheats.mirrors)
                    .with(settings.difficulty);
                Showing::ChampionshipWon
            } else {
                Showing::ChampionshipLost
            });
        }
        self.leave_championship();
    }

    /// The difficulty's mirrored tracks are open: a championship won at it, or `MIROR` typed this
    /// session; if the release has them.
    pub(crate) fn mirrors_unlocked(&self) -> bool {
        self.catalog.features.mirrors == Offer::Offered
            && self
                .settings
                .mirrors
                .union(self.cheats.mirrors)
                .contains(self.settings.difficulty)
    }

    /// Back to the main menu, out of the championship.
    fn leave_championship(&mut self) {
        self.mode = GameMode::SingleRace;
        self.enter(TOP_MENU);
    }

    /// The race now: its track and the damage it starts with.
    pub(crate) fn championship_race(&self) -> (ChampionshipTrack, ChampionshipRace) {
        let championship = &self.championship;
        let race = championship.done;
        (
            championship.tracks[race],
            ChampionshipRace {
                race,
                carry: championship.carry,
                grid: championship.grid,
            },
        )
    }

    /// The `CHAMP` cheat: in a championship, the race running becomes its last, so the standings'
    /// Continue ends it.
    pub fn make_last_championship_race(&mut self) {
        if self.mode == GameMode::Championship {
            self.championship.done = self.championship.tracks.len().saturating_sub(1);
        }
    }

    /// The menu a championship race starts from, which the pause menu's quit goes back to:
    /// the first track's, or the next's.
    pub(crate) fn championship_preview(&self) -> i32 {
        if self.championship.done == 0 {
            FIRST_TRACK
        } else {
            NEXT_TRACK
        }
    }

    /// A championship race's results entered; the standings menu, Continue focused.
    pub(crate) fn championship_results(&mut self) {
        if let Some(results) = &self.results {
            let rows = results.rows.clone();
            self.championship.enter(&rows);
        }
        self.enter(STANDINGS);
        self.focus_on(standings::CONTINUE);
    }

    /// Menu 60's page and the options it shows.
    fn show_page(&mut self, page: Page) {
        use standings::{
            CONTINUE, COUNT, NO, OK, OVERALL, PANEL, QUESTION, QUIT, RESTART, SAVE, TEAMS,
            THIS_RACE, UNUSED, YES,
        };
        self.championship.page = page;
        let mut states = [HIDDEN; COUNT];
        match page {
            Page::Buttons => {
                for option in PANEL {
                    states[option] = DISABLED;
                }
                for option in [RESTART, THIS_RACE, OVERALL, CONTINUE, QUIT] {
                    states[option] = SELECTABLE;
                }
                let teams = if self.championship.team_of.is_empty() {
                    DISABLED
                } else {
                    SELECTABLE
                };
                for option in TEAMS {
                    states[option] = teams;
                }
                states[SAVE] = if self.may_save_championship() {
                    SELECTABLE
                } else {
                    DISABLED
                };
                // A session neither restarts nor saves.
                if self.networked() {
                    states[RESTART] = DISABLED;
                    states[SAVE] = DISABLED;
                }
                // The champion stays: player 1 leading, or in split screen player 2 second, as the
                // original tests the next place. In a session player 1 is this machine's first.
                let overall = &self.championship.overall;
                let first = self.championship.mine.first().copied();
                let leads = overall.first().copied() == first
                    || (self.views == open_pod_physics::Views::Split
                        && overall.get(1) == self.championship.mine.get(1));
                if self.championship.last_race() && leads {
                    states[QUIT] = DISABLED;
                }
            }
            Page::ThisRace | Page::Overall | Page::TeamsThisRace | Page::TeamsOverall => {
                states[OK] = SELECTABLE;
            }
            Page::Quit => {
                states[QUESTION] = DISABLED;
                states[YES] = SELECTABLE;
                states[NO] = SELECTABLE;
            }
        }
        for option in UNUSED {
            states[option] = HIDDEN;
        }
        for (option, state) in states.into_iter().enumerate() {
            self.set_state(option, state);
        }
        self.write_timer();
        match page {
            Page::Buttons => self.focus_on(CONTINUE),
            Page::ThisRace | Page::Overall | Page::TeamsThisRace | Page::TeamsOverall => {
                self.focus_on(OK);
            }
            Page::Quit => {}
        }
    }

    /// What menus 20, 21 and 60 draw over their pictures: the track's preview and the tracks'
    /// names; the standings' pages.
    pub(crate) fn championship_extras(&self, menu: i32, frame: &mut MenuFrame) {
        if self.mode != GameMode::Championship {
            return;
        }
        let championship = &self.championship;
        // Mirrored, the name reversed.
        let name = |race: &ChampionshipTrack| {
            let name = &self.catalog.tracks[race.track].name;
            match race.direction {
                TrackDirection::Forward => name.clone(),
                TrackDirection::Mirrored => name.chars().rev().collect(),
            }
        };
        match menu {
            NEXT_TRACK | FIRST_TRACK => {
                frame.sprites.push(self.championship_preview_sprite(menu));
                let done: Vec<String> = championship.tracks[..championship.done]
                    .iter()
                    .map(name)
                    .collect();
                let next = name(&championship.tracks[championship.done]);
                frame
                    .texts
                    .extend(crate::championship_pages::track_names(&done, &next));
            }
            STANDINGS => {
                let page = match (championship.page, &self.results) {
                    (Page::ThisRace, Some(results)) => {
                        let track = name(&championship.tracks[championship.done]);
                        crate::championship_pages::this_race(
                            &self.fonts,
                            &self.result_texts,
                            &track,
                            results,
                            &championship.scores,
                            championship.ranking,
                        )
                    }
                    (Page::Overall, _) => crate::championship_pages::overall(
                        &self.fonts,
                        &self.result_texts,
                        championship,
                    ),
                    (Page::TeamsThisRace, Some(results)) => {
                        let track = name(&championship.tracks[championship.done]);
                        crate::championship_pages::teams_this_race(
                            &self.fonts,
                            &self.result_texts,
                            &track,
                            results,
                            championship,
                        )
                    }
                    (Page::TeamsOverall, _) => crate::championship_pages::teams_overall(
                        &self.fonts,
                        &self.result_texts,
                        championship,
                    ),
                    _ => return,
                };
                frame.texts.extend(page.texts);
                frame.tints.extend(page.tints);
                frame.spans.extend(page.spans);
            }
            _ => {}
        }
    }

    /// The preview of the race's track in menus 20 and 21, centred in its frame, flipped when
    /// mirrored.
    fn championship_preview_sprite(&self, menu: i32) -> SpriteDraw {
        let (ChampionshipTrack { track, direction }, _) = self.championship_race();
        let frame = &self.menus[self.by_id[&menu]].options[preview::FRAME].frame;
        let (w, h) = preview::SIZE;
        SpriteDraw {
            id: crate::handlers::track_preview(track),
            x: frame.left + ((frame.right - frame.left - w) >> 1),
            y: frame.top + ((frame.bottom - frame.top - h) >> 1),
            mirror: match direction {
                TrackDirection::Forward => open_pod_frame::SpriteMirror::None,
                TrackDirection::Mirrored => open_pod_frame::SpriteMirror::Horizontal,
            },
            part: None,
            size: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The player's racer.
    const PLAYER: usize = 0;

    fn row(racer: usize, finish: Finish) -> ResultRow {
        ResultRow {
            racer,
            name: format!("R{racer}"),
            player: racer == 0,
            finish,
            best_lap: None,
        }
    }

    fn s(seconds: i32) -> Fixed {
        Fixed::from_int(seconds)
    }

    /// Eight racers: 8 points for the winner down to 1; a racer still driving none, and the
    /// last finisher's time plus a minute.
    #[test]
    fn finishers_score_by_rank() {
        let rows = vec![
            row(3, Finish::Finished(s(150))),
            row(0, Finish::Finished(s(155))),
            row(1, Finish::Running),
        ];
        let scores = score(&rows);
        assert_eq!(
            scores.iter().map(|s| s.points).collect::<Vec<_>>(),
            [3, 2, 0]
        );
        assert_eq!(scores[2].time, s(215));
        assert_eq!(penalty_time(&rows), s(215));
        assert_eq!(score(&[row(0, Finish::Running)])[0].time, Fixed::ZERO);
    }

    /// The random championship (`0x180A`) and random tracks (`0x80A`): four random tracks,
    /// straight to the cars, mirrored only where they can be; random tracks keep the car
    /// choice and carry the damage; neither saves.
    #[test]
    fn random_championships_race_four_random_tracks() {
        use crate::handlers::CARS;
        use crate::navigation::tests::{click, front_end};
        const RANDOM: usize = 3;
        const RANDOM_TRACKS: usize = 5;
        const CAR_GO: usize = 0;
        const CAR_NEXT: usize = 4;
        const TRACK_OK: usize = 0;
        let Some(mut fe) = front_end() else {
            return;
        };
        for (button, choosing, carry) in [
            (RANDOM, DISABLED, Carry::Fresh),
            (RANDOM_TRACKS, SELECTABLE, Carry::LastRace),
        ] {
            click(&mut fe, 0);
            click(&mut fe, button);
            assert_eq!(fe.menu_id(), CARS);
            assert_eq!(fe.option(CAR_NEXT).state, choosing);
            click(&mut fe, CAR_GO);
            for race in 0..RANDOM_RACES {
                if race > 0 {
                    click(&mut fe, standings::CONTINUE);
                }
                let Some(crate::choice::Outcome::Race(choice)) = click(&mut fe, TRACK_OK) else {
                    panic!("no race {race}");
                };
                let crate::choice::RaceTrack::Listed(track) = choice.track else {
                    panic!("not listed");
                };
                assert!(track < fe.catalog.tracks.len());
                if choice.direction == TrackDirection::Mirrored {
                    assert!(fe.catalog.tracks[track].mirrored);
                }
                if race > 0 {
                    assert_eq!(choice.championship.map(|c| c.carry), Some(carry));
                }
                crate::track_list::tests::finish(&mut fe);
                assert_eq!(fe.option(standings::SAVE).state, DISABLED);
            }
            click(&mut fe, standings::CONTINUE);
            assert_eq!(fe.menu_id(), TOP_MENU);
        }
    }

    /// After the last race the outro: won when the player leads; none after a custom or a random
    /// championship.
    #[test]
    fn a_finished_championship_shows_its_outro() {
        use crate::navigation::tests::front_end;
        let Some(mut fe) = front_end() else {
            return;
        };
        for (kind, winner, showing) in [
            (
                ChampionshipKind::Simple,
                PLAYER,
                Some(Showing::ChampionshipWon),
            ),
            (ChampionshipKind::Simple, 1, Some(Showing::ChampionshipLost)),
            (ChampionshipKind::Custom, PLAYER, None),
            (ChampionshipKind::Random, PLAYER, None),
        ] {
            fe.championship = Championship::new(kind, vec![ChampionshipTrack::forward(0)]);
            fe.championship.enter(&[
                row(winner, Finish::Finished(s(100))),
                row(1 - winner, Finish::Finished(s(110))),
            ]);
            assert_eq!(fe.take_showing(), None);
            fe.next_race();
            assert_eq!(fe.take_showing(), showing, "{kind:?} won by {winner}");
            assert_eq!(fe.menu_id(), TOP_MENU);
        }
    }

    /// A won simple championship opens the difficulty's mirrored tracks and keeps those `MIROR`
    /// opened; a lost or custom one opens none.
    #[test]
    fn a_won_championship_opens_the_mirrored_tracks() {
        use crate::MirrorUnlocks;
        use crate::navigation::tests::front_end;
        use open_pod_physics::Difficulty;
        let Some(mut fe) = front_end() else {
            return;
        };
        for (kind, winner, opened) in [
            (ChampionshipKind::Simple, 1, MirrorUnlocks::NONE),
            (ChampionshipKind::Custom, PLAYER, MirrorUnlocks::NONE),
            (
                ChampionshipKind::Simple,
                PLAYER,
                MirrorUnlocks::NONE
                    .with(Difficulty::Hard)
                    .with(Difficulty::Easy),
            ),
        ] {
            fe.settings.mirrors = MirrorUnlocks::NONE;
            fe.settings.difficulty = Difficulty::Hard;
            fe.cheats.mirrors = MirrorUnlocks::NONE.with(Difficulty::Easy);
            fe.championship = Championship::new(kind, vec![ChampionshipTrack::forward(0)]);
            fe.championship.enter(&[
                row(winner, Finish::Finished(s(100))),
                row(1 - winner, Finish::Finished(s(110))),
            ]);
            fe.next_race();
            assert_eq!(fe.settings.mirrors, opened, "{kind:?} won by {winner}");
        }
    }

    /// `DFMSAVE` offers the standings' Save, which is off after the first race.
    #[test]
    fn dfmsave_offers_the_standings_save() {
        use crate::edit::EditKey;
        use crate::navigation::tests::front_end;
        let Some(mut fe) = front_end() else {
            return;
        };
        fe.championship = Championship::new(
            ChampionshipKind::Simple,
            vec![ChampionshipTrack::forward(0); 2],
        );
        fe.mode = GameMode::Championship;
        fe.enter(STANDINGS);
        assert_eq!(fe.option(SAVE_OPTION).state, DISABLED);

        let keys: Vec<EditKey> = "DFMSAVE".chars().map(EditKey::Char).collect();
        fe.type_codes(&keys);
        assert_eq!(fe.option(SAVE_OPTION).state, SELECTABLE);
    }

    /// Quit, Yes: the main menu, no outro (loop mode 6).
    #[test]
    fn quitting_a_championship_shows_no_outro() {
        use crate::navigation::tests::{click, front_end};
        const CHAMPIONSHIP: usize = 1;
        const NEW: usize = 16;
        const CAR_GO: usize = 0;
        const TRACK_OK: usize = 0;
        let Some(mut fe) = front_end() else {
            return;
        };
        click(&mut fe, 0);
        click(&mut fe, CHAMPIONSHIP);
        click(&mut fe, NEW);
        click(&mut fe, CAR_GO);
        click(&mut fe, TRACK_OK);
        crate::track_list::tests::finish(&mut fe);

        click(&mut fe, standings::QUIT);
        click(&mut fe, standings::YES);
        assert_eq!(fe.menu_id(), TOP_MENU);
        assert_eq!(fe.take_showing(), None);
    }

    /// `CHAMP`: the first of three races becomes the last; Continue then ends the
    /// championship with its outro. Outside a championship nothing changes.
    #[test]
    fn the_champ_cheat_makes_the_race_the_last() {
        use crate::navigation::tests::front_end;
        let Some(mut fe) = front_end() else {
            return;
        };
        let tracks = (0..3).map(ChampionshipTrack::forward).collect();
        fe.championship = Championship::new(ChampionshipKind::Simple, tracks);
        fe.make_last_championship_race();
        assert_eq!(fe.championship.done, 0);

        fe.mode = GameMode::Championship;
        fe.make_last_championship_race();
        fe.championship.enter(&[
            row(PLAYER, Finish::Finished(s(100))),
            row(1, Finish::Finished(s(110))),
        ]);
        fe.next_race();
        assert_eq!(fe.take_showing(), Some(Showing::ChampionshipWon));
        assert_eq!(fe.menu_id(), TOP_MENU);
    }

    /// A split-screen race's results: player 2 wins, player 1 third.
    fn finish_split(fe: &mut FrontEnd) {
        let row = |racer, rank| ResultRow {
            racer,
            name: format!("R{racer}"),
            player: racer < 2,
            finish: Finish::Finished(s(100 + rank)),
            best_lap: None,
        };
        fe.after_race(Some(crate::results::RaceResults {
            rows: vec![row(1, 0), row(2, 1), row(0, 2)],
            best_lap: None,
            player_best: None,
            second: None,
            records: Vec::new(),
            lap_record: None,
            player: "R0".into(),
            laps: 3,
            attack: None,
        }));
        fe.update(&crate::front_end::MenuInput::default());
    }

    /// Split screen, from the lobby: player 1 then player 2 choose a car, whose GO starts the first
    /// race, no track menu (two humans); both humans' rows banded; no saving (single player).
    #[test]
    fn split_screen_runs_a_championship() {
        use crate::choice::Outcome;
        use crate::lobby::options;
        use crate::navigation::tests::click;
        const CAR_GO: usize = 0;
        const CAR_NEXT: usize = 4;
        let Some(mut fe) = crate::lobby::tests::lobby() else {
            return;
        };
        click(&mut fe, options::CHAMPIONSHIP);
        click(&mut fe, options::CONTINUE);
        assert_eq!(fe.menu_id(), CARS);
        assert!(click(&mut fe, CAR_GO).is_none());
        assert_eq!(
            (fe.menu_id(), fe.turns.chooser),
            (CARS, open_pod_input::Player::Two)
        );
        click(&mut fe, CAR_NEXT);
        let Some(Outcome::Race(choice)) = click(&mut fe, CAR_GO) else {
            panic!("no race");
        };
        assert_eq!((choice.car, choice.second.map(|c| c.car)), (0, Some(1)));
        assert_eq!(choice.championship.map(|c| c.carry), Some(Carry::Fresh));

        finish_split(&mut fe);
        assert_eq!(fe.menu_id(), STANDINGS);
        for page in [standings::THIS_RACE, standings::OVERALL] {
            click(&mut fe, page);
            assert_eq!(fe.frame().tints.len(), 2, "page {page}");
            click(&mut fe, standings::OK);
        }
        fe.championship.done = 3;
        assert!(!fe.may_save_championship());
    }

    /// Split screen, between races: menu 20's setup button opens the setup for player 1, its name
    /// button switches to player 2 and back (`AS_SPECIAL_SPLIT`); no test drive; each visit starts
    /// with player 1.
    #[test]
    fn split_screen_sets_up_either_players_car() {
        use crate::handlers::SETUP;
        use crate::lobby::options;
        use crate::navigation::tests::click;
        const CAR_GO: usize = 0;
        const CAR_NEXT: usize = 4;
        const SPLIT: usize = 29;
        const TEST: usize = 4;
        let Some(mut fe) = crate::lobby::tests::lobby() else {
            return;
        };
        click(&mut fe, options::CHAMPIONSHIP);
        click(&mut fe, options::CONTINUE);
        click(&mut fe, CAR_GO);
        click(&mut fe, CAR_NEXT);
        click(&mut fe, CAR_GO);
        finish_split(&mut fe);
        click(&mut fe, standings::CONTINUE);
        assert_eq!(fe.menu_id(), NEXT_TRACK);

        let players = fe.settings.players.clone();
        for _ in 0..2 {
            click(&mut fe, preview::SETUP);
            assert_eq!(fe.menu_id(), SETUP);
            assert_eq!(fe.option(SPLIT).state, SELECTABLE);
            assert_eq!(fe.option(TEST).state, DISABLED);
            assert_eq!(
                (fe.option(SPLIT).label.text.clone(), fe.car),
                (players[0].clone(), 0)
            );
            click(&mut fe, SPLIT);
            assert_eq!(
                (fe.option(SPLIT).label.text.clone(), fe.car),
                (players[1].clone(), 1)
            );
            fe.back();
            assert_eq!(fe.menu_id(), NEXT_TRACK);
        }
        let Some(crate::choice::Outcome::Race(choice)) = click(&mut fe, 0) else {
            panic!("no race");
        };
        assert_eq!((choice.car, choice.second.map(|c| c.car)), (0, Some(1)));
        // The second race starts with the first's damage, both humans' too (no check of the
        // humans).
        assert_eq!(choice.championship.map(|c| c.carry), Some(Carry::LastRace));
    }

    /// Each player keeps their own setup of a car: both in the same car, player 1's raised value
    /// leaves player 2's as built; the race takes each one's.
    #[test]
    fn each_player_keeps_their_own_setup() {
        use crate::lobby::options;
        use crate::navigation::tests::click;
        const CAR_GO: usize = 0;
        const SPLIT: usize = 29;
        const RAISE_ACCELERATE: usize = 5;
        let Some(mut fe) = crate::lobby::tests::lobby() else {
            return;
        };
        click(&mut fe, options::CHAMPIONSHIP);
        click(&mut fe, options::CONTINUE);
        click(&mut fe, CAR_GO);
        click(&mut fe, CAR_GO);
        finish_split(&mut fe);
        click(&mut fe, standings::CONTINUE);

        click(&mut fe, preview::SETUP);
        let built = fe.catalog.cars[0].defaults;
        click(&mut fe, RAISE_ACCELERATE);
        click(&mut fe, SPLIT);
        assert_eq!(fe.setup(), built, "player 2's as built");
        click(&mut fe, SPLIT);
        assert_eq!(fe.setup().accelerate, built.accelerate + 1);
        fe.back();
        let Some(crate::choice::Outcome::Race(choice)) = click(&mut fe, 0) else {
            panic!("no race");
        };
        assert_eq!(choice.settings.accelerate, built.accelerate + 1);
        assert_eq!(choice.second.map(|c| c.settings), Some(built));
    }

    /// Split screen's random car (the lobby's RANDOM, BOTH): one for each human, neither to be
    /// changed.
    #[test]
    fn split_screen_random_cars_for_both() {
        use crate::lobby::options;
        use crate::navigation::tests::click;
        const CAR_GO: usize = 0;
        const CAR_NEXT: usize = 4;
        let Some(mut fe) = crate::lobby::tests::lobby() else {
            return;
        };
        click(&mut fe, options::CHAMPIONSHIP);
        click(&mut fe, options::RANDOM);
        click(&mut fe, options::RANDOM);
        click(&mut fe, options::CONTINUE);
        assert_eq!(fe.option(CAR_NEXT).state, DISABLED);
        click(&mut fe, CAR_GO);
        assert_eq!(fe.turns.chooser, open_pod_input::Player::Two);
        assert_eq!(fe.option(CAR_NEXT).state, DISABLED);
        let Some(crate::choice::Outcome::Race(choice)) = click(&mut fe, CAR_GO) else {
            panic!("no race");
        };
        let second = choice.second.expect("player 2");
        assert_eq!(second.settings, fe.catalog.cars[second.car].defaults);
    }

    /// Split screen: won when either human leads; after the last race Quit is off when player 1
    /// leads, or, as the original tests, player 2 is second.
    #[test]
    fn split_screen_champions() {
        use crate::navigation::tests::front_end;
        let Some(mut fe) = front_end() else {
            return;
        };
        fe.views = open_pod_physics::Views::Split;
        fe.mode = GameMode::Championship;
        for (order, quit) in [([1, 2, 0], SELECTABLE), ([2, 1, 0], DISABLED)] {
            fe.championship = Championship::new(
                ChampionshipKind::Simple,
                vec![ChampionshipTrack::forward(0)],
            );
            let rows: Vec<ResultRow> = order
                .iter()
                .enumerate()
                .map(|(rank, &racer)| ResultRow {
                    player: racer < 2,
                    ..row(racer, Finish::Finished(s(100 + rank as i32)))
                })
                .collect();
            fe.championship.enter(&rows);
            fe.enter(STANDINGS);
            assert_eq!(fe.option(standings::QUIT).state, quit, "{order:?}");
        }
        fe.championship.overall = vec![1, 0, 2];
        fe.next_race();
        assert_eq!(fe.take_showing(), Some(Showing::ChampionshipWon));
    }

    /// Points first, then time; a restart takes the race back.
    #[test]
    fn the_standings_sort_by_points_then_time() {
        let mut c = Championship::default();
        c.enter(&[
            row(1, Finish::Finished(s(100))),
            row(0, Finish::Finished(s(101))),
        ]);
        c.enter(&[
            row(0, Finish::Finished(s(90))),
            row(1, Finish::Finished(s(120))),
        ]);
        // 3 points each; racer 0 took 191 s, racer 1 220 s.
        assert_eq!(c.overall, [0, 1]);
        c.take_back();
        assert_eq!(c.overall, [1, 0]);
        assert_eq!(c.standings[0].points, 1);
    }

    /// The time ranking: time first, then points; a restart keeps it.
    #[test]
    fn the_time_ranking_sorts_by_time_then_points() {
        let mut c = Championship {
            ranking: Ranking::Time,
            ..Championship::default()
        };
        c.enter(&[
            row(1, Finish::Finished(s(100))),
            row(0, Finish::Finished(s(101))),
        ]);
        c.enter(&[
            row(1, Finish::Finished(s(100))),
            row(0, Finish::Finished(s(102))),
        ]);
        // Racer 1: 4 points, 200 s; racer 0: 2 points, 203 s.
        assert_eq!(c.overall, [1, 0]);
        c.standings[0].time = s(150);
        c.standings[1].points = 0;
        c.overall = overall_order(&c.standings, &c.overall, c.ranking);
        assert_eq!(c.overall, [0, 1]);
        c.restart();
        assert_eq!(c.ranking, Ranking::Time);
    }

    /// The time ranking's pages have no points column.
    #[test]
    fn the_time_ranking_pages_show_no_points() {
        use crate::navigation::tests::front_end;
        let Some(mut fe) = front_end() else {
            return;
        };
        for (ranking, shown) in [(Ranking::Points, true), (Ranking::Time, false)] {
            fe.championship = Championship::new(
                ChampionshipKind::Simple,
                vec![ChampionshipTrack::forward(0)],
            );
            fe.championship.ranking = ranking;
            fe.mode = GameMode::Championship;
            crate::track_list::tests::finish(&mut fe);
            let points = "POINTS".to_owned();
            fe.result_texts.columns.points.clone_from(&points);
            for page in [Page::ThisRace, Page::Overall] {
                fe.championship.page = page;
                let texts: Vec<String> = fe.frame().texts.into_iter().map(|t| t.text).collect();
                assert_eq!(texts.contains(&points), shown, "{ranking:?} {page:?}");
            }
        }
    }

    /// Ann's championship with Bob's machine: GO races at once (two humans); the standings neither
    /// restart nor save, and race on after the countdown and a minute, or with Continue, after the
    /// time left on menu 20; the last race's Continue goes back to the lobby, no outro.
    #[test]
    fn a_session_runs_a_championship_on_the_timer() {
        use crate::front_end::MenuInput;
        use crate::lobby::options;
        use crate::navigation::tests::click;
        use crate::net_lobby::Stage;
        const TIMER: usize = 15;
        const BOX: usize = preview::VALUE;
        let Some((mut host, mut client)) = crate::net_lobby::tests::session() else {
            return;
        };
        let wait = |fe: &mut FrontEnd, elapsed_ms| {
            fe.update(&MenuInput {
                elapsed_ms,
                ..MenuInput::default()
            })
        };
        let finish = |fe: &mut FrontEnd| {
            let row = |racer: usize, rank| ResultRow {
                racer,
                name: format!("R{racer}"),
                player: racer == 0,
                finish: Finish::Finished(s(100 + rank)),
                best_lap: None,
            };
            fe.after_race(Some(crate::results::RaceResults {
                rows: vec![row(1, 0), row(0, 1), row(2, 2)],
                best_lap: None,
                player_best: None,
                second: None,
                records: Vec::new(),
                lap_record: None,
                player: "R0".into(),
                laps: 3,
                attack: None,
            }));
        };
        let text = |fe: &FrontEnd, option| fe.option(option).label.text.clone();

        click(&mut client, options::READY + 1);
        host.set_seats(&[1], client.seats());
        host.set_roster(&[(0, "Ann".into()), (1, "Bob".into())]);
        click(&mut host, options::CHAMPIONSHIP);
        click(&mut host, options::CONTINUE);
        assert!(matches!(wait(&mut host, 30_000), Some(Outcome::Race(_))));

        finish(&mut host);
        assert_eq!(host.menu_id(), STANDINGS);
        assert_eq!(host.stage(), Stage::Cars, "no joining between races");
        assert_eq!(host.option(standings::RESTART).state, DISABLED);
        assert_eq!(host.option(standings::SAVE).state, DISABLED);
        assert_eq!(text(&host, TIMER), "90");
        assert!(wait(&mut host, 89_500).is_none());
        assert!(matches!(wait(&mut host, 500), Some(Outcome::Race(_))));
        assert_eq!(host.championship.done, 1);

        finish(&mut host);
        assert!(wait(&mut host, 10_000).is_none());
        click(&mut host, standings::CONTINUE);
        assert_eq!(host.menu_id(), NEXT_TRACK);
        assert_eq!(text(&host, BOX), "80");
        assert!(matches!(wait(&mut host, 80_000), Some(Outcome::Race(_))));
        assert_eq!(host.championship.done, 2);

        host.championship.done = host.championship.tracks.len() - 1;
        finish(&mut host);
        assert_eq!(host.option(TIMER).state, HIDDEN);
        assert!(wait(&mut host, 100_000).is_none());
        click(&mut host, standings::CONTINUE);
        assert_eq!(host.menu_id(), crate::lobby::LOBBY);
        assert_eq!(host.stage(), Stage::Lobby);
        assert_eq!(host.take_showing(), None);
    }

    /// Four humans in two teams: no computer drivers; the team pages open, each team's sum on its
    /// last racer's row.
    #[test]
    fn a_session_races_in_teams() {
        use crate::front_end::MenuInput;
        use crate::navigation::tests::click;
        let Some((mut host, _)) = crate::net_lobby::tests::session() else {
            return;
        };
        let names = ["Ann", "Bob", "Cid", "Dan"];
        let roster: Vec<(u8, String)> = (0..).zip(names.map(String::from)).collect();
        host.set_roster(&roster);
        for (player, team) in host.net.room.players.iter_mut().flatten().zip([1, 2, 1, 2]) {
            player.team = team;
        }
        click(&mut host, crate::lobby::options::CHAMPIONSHIP);
        host.continue_lobby();
        assert_eq!(host.championship.team_of, [1, 2, 1, 2]);
        let race = host.update(&MenuInput {
            elapsed_ms: 30_000,
            ..MenuInput::default()
        });
        let Some(Outcome::Race(choice)) = race else {
            panic!("no race");
        };
        assert_eq!(choice.options.opponents, 0);

        let row = |racer: usize, rank| ResultRow {
            racer,
            name: names[racer].into(),
            player: racer == 0,
            finish: Finish::Finished(s(100 + rank)),
            best_lap: None,
        };
        host.after_race(Some(crate::results::RaceResults {
            rows: vec![row(1, 0), row(2, 1), row(0, 2), row(3, 3)],
            best_lap: None,
            player_best: None,
            second: None,
            records: Vec::new(),
            lap_record: None,
            player: "Ann".into(),
            laps: 3,
            attack: None,
        }));
        host.update(&MenuInput::default());
        for (option, sums) in [
            (standings::TEAMS[0], "  2   5"),
            (standings::TEAMS[1], "  2   5"),
        ] {
            assert_eq!(host.option(option).state, SELECTABLE);
            click(&mut host, option);
            let texts: Vec<String> = host.frame().texts.into_iter().map(|t| t.text).collect();
            assert!(texts.contains(&sums.to_owned()), "{texts:?}");
            assert_eq!(host.frame().tints.len(), 1, "Ann's row");
            click(&mut host, standings::OK);
        }
    }
}
