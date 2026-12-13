// SPDX-License-Identifier: GPL-3.0-or-later
//! Time Attack's menu (18, "Choix du type de time attack"): the kind of run, then the cars.
//!
//! ```text
//! race mode ─ Time Attack ─ tracks ─ OK ─ Time Attack menu ─ GO ─ cars ─ race
//! ```

use open_pod_data::{ResultsExit, Seats};
use open_pod_formats::menu::OptionKind;
use open_pod_physics::RunKind;

use crate::attack_results;
use crate::choice::Outcome;
use crate::front_end::{FrontEnd, TOP_MENU};
use crate::handlers::{CARS, CHECKED, Flow, Function, HIDDEN, SELECTABLE, SHOWN};
use crate::results::{self, Page};
use open_pod_frame::{SpriteDraw, SpriteMirror};

/// The menu.
pub(crate) const TIME_ATTACK: i32 = 18;

const CHOIX_TIME_ATTACK_FREE: u16 = 14;
const CHOIX_TIME_ATTACK_3LAPS: u16 = 15;
const CHOIX_TIME_ATTACK_GHOST: u16 = 77;
const TIME_ATTACK_GHOST_MODE: u16 = 155;
const TIME_ATTACK_CHOIX_GHOST: u16 = 156;
pub(crate) const CHOIX_MENU_TIME_ATTACK: u16 = 154;
const TIME_ATTACK_MENU_PREC: u16 = 192;
const INSTALLE_CHOIX_TIME_ATTACK: u16 = 193;
const TIME_ATTACK_GHOST_LOAD: u16 = 194;
const TIME_ATTACK_GHOST_EXPORT: u16 = 195;
const TIME_ATTACK_GO: u16 = 256;
const FC_INIT_TAFREE: u16 = 148;
const FC_INIT_TA3LAPS: u16 = 149;
const FC_TAFREE_OK: u16 = 152;
const FC_TA3LAPS_OK: u16 = 153;
const FC_TA3LAPS_CONTINUE: u16 = 259;
const FC_INIT_GHOST: u16 = 147;
const FC_GHOST_OK: u16 = 151;
const FC_GHOST_CONTINUE: u16 = 197;
const FC_GHOST_LAP: u16 = 196;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 20] = [
    FC_INIT_GHOST,
    TIME_ATTACK_GHOST_LOAD,
    TIME_ATTACK_GHOST_EXPORT,
    FC_GHOST_LAP,
    FC_GHOST_OK,
    FC_GHOST_CONTINUE,
    CHOIX_TIME_ATTACK_FREE,
    CHOIX_TIME_ATTACK_3LAPS,
    CHOIX_TIME_ATTACK_GHOST,
    TIME_ATTACK_GHOST_MODE,
    TIME_ATTACK_CHOIX_GHOST,
    CHOIX_MENU_TIME_ATTACK,
    TIME_ATTACK_MENU_PREC,
    INSTALLE_CHOIX_TIME_ATTACK,
    TIME_ATTACK_GO,
    FC_INIT_TAFREE,
    FC_INIT_TA3LAPS,
    FC_TAFREE_OK,
    FC_TA3LAPS_OK,
    FC_TA3LAPS_CONTINUE,
];

/// The results' menus: free practice; three laps, page 0 then the others. The ghost run's results
/// (`FC_INIT_GHOST`).
pub(crate) const GHOST_RESULTS: i32 = 5;
pub(crate) const FREE_RESULTS: i32 = 6;
pub(crate) const THREE_LAPS_RESULTS: i32 = 7;
pub(crate) const THREE_LAPS_MORE: i32 = 3;
/// Their page variables, OK's poly variables: 0, 10, 100.
pub(crate) const FREE_PAGE_VARIABLE: usize = 37;
pub(crate) const THREE_LAPS_PAGE_VARIABLE: usize = 38;
pub(crate) const GHOST_PAGE_VARIABLE: usize = 36;
/// The ghost results' lap buttons and Continue, shown on page 0 only.
const GHOST_PAGE_BUTTONS: std::ops::RangeInclusive<usize> = 1..=4;
/// The ghost results' lap buttons (options 1–3), each pressed or not by its poly variable.
const GHOST_LAP_BUTTONS: std::ops::RangeInclusive<usize> = 1..=3;
const GHOST_LAP_VARIABLES: [usize; 3] = [39, 40, 41];
/// The ghost results' statistics picture.
const GHOST_STATISTICS_PICTURE: i32 = 10;
pub(crate) const RECORDS_PAGE: i32 = 10;
pub(crate) const ALL_TIME_PAGE: i32 = 100;
/// Free practice's statistics picture, the screen file's second: pages 10 and 100 stand on it, page
/// 0 on the grid.
const FREE_STATISTICS_PICTURE: i32 = 3;

/// Menu 18's GO.
pub(crate) const GO_OPTION: usize = options::GO;

/// Menu 18's options.
mod options {
    pub(super) const RECORDS: usize = 3;
    pub(super) const TRACK: usize = 4;
    pub(super) const GO: usize = 8;
    pub(super) const BACK: usize = 9;
    /// The Top 5's lines (`ghost_menu`).
    pub(super) const LINES: std::ops::Range<usize> = 20..30;
    /// Two players, for three laps and for ghosts.
    pub(super) const TWO_PLAYERS: [usize; 2] = [30, 31];
}

/// What the menus lead to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GameMode {
    SingleRace,
    /// With the kind of run chosen, if any.
    TimeAttack(Option<AttackRun>),
    /// A championship, of any kind (`championship::ChampionshipKind`).
    Championship,
}

/// A kind of run of the menu, a radio button each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttackRun {
    ThreeLaps,
    Free,
    /// Three laps against ghosts.
    Ghosts,
}

impl AttackRun {
    /// Its button.
    fn option(self) -> usize {
        match self {
            Self::ThreeLaps => 0,
            Self::Free => 1,
            Self::Ghosts => 2,
        }
    }

    /// Its button's pictures, raised and chosen.
    fn pictures(self) -> ([i32; 2], [i32; 2]) {
        match self {
            Self::ThreeLaps => ([0xB9, 0xBA], [0xBB; 2]),
            Self::Free => ([0xBC, 0xBD], [0xBE; 2]),
            Self::Ghosts => ([0xBF, 0xC0], [0xC1; 2]),
        }
    }

    /// The race's kind and laps.
    pub(crate) fn race(self) -> (RunKind, u8) {
        match self {
            Self::ThreeLaps | Self::Ghosts => (RunKind::TimeAttack, 3),
            Self::Free => (RunKind::FreePractice, 1),
        }
    }
}

impl FrontEnd {
    /// Time Attack's functions; `None` for others.
    pub(crate) fn run_time_attack(&mut self, function: Function) -> Option<Flow> {
        match function.0 {
            CHOIX_MENU_TIME_ATTACK => {
                // On to the tracks, as a single race goes.
                self.start_time_attack();
                return Some(Flow::Continue);
            }
            INSTALLE_CHOIX_TIME_ATTACK => {
                self.init_time_attack();
                return Some(Flow::Continue);
            }
            CHOIX_TIME_ATTACK_3LAPS => self.choose_run(AttackRun::ThreeLaps),
            CHOIX_TIME_ATTACK_FREE => self.choose_run(AttackRun::Free),
            CHOIX_TIME_ATTACK_GHOST => self.choose_run(AttackRun::Ghosts),
            TIME_ATTACK_GHOST_MODE => self.switch_ghost_view(),
            TIME_ATTACK_CHOIX_GHOST => self.toggle_rank(),
            TIME_ATTACK_GHOST_LOAD => self.import_ghosts(),
            TIME_ATTACK_GHOST_EXPORT => self.export_ghosts(),
            TIME_ATTACK_GO => {
                self.settle_ghosts();
                self.first_turn();
                self.menu_mut(CARS).previous = TIME_ATTACK;
                self.enter(CARS);
            }
            TIME_ATTACK_MENU_PREC => self.back(),
            FC_INIT_TAFREE => {
                let page = &mut self.poly[FREE_PAGE_VARIABLE];
                *page = if *page == ALL_TIME_PAGE {
                    RECORDS_PAGE
                } else {
                    0
                };
                return Some(Flow::Continue);
            }
            FC_INIT_TA3LAPS => {
                // Back on page 0's menu, a page back.
                if self.menu_id() == THREE_LAPS_RESULTS {
                    let page = &mut self.poly[THREE_LAPS_PAGE_VARIABLE];
                    *page = match *page {
                        RECORDS_PAGE => 0,
                        ALL_TIME_PAGE => RECORDS_PAGE,
                        other => other,
                    };
                }
                return Some(Flow::Continue);
            }
            FC_TAFREE_OK => self.turn_free_results(),
            FC_INIT_GHOST => {
                // Page 0 with its buttons; from page 100 back to 10.
                let page = &mut self.poly[GHOST_PAGE_VARIABLE];
                if *page == ALL_TIME_PAGE {
                    *page = RECORDS_PAGE;
                } else {
                    *page = 0;
                    for option in GHOST_PAGE_BUTTONS {
                        self.set_state(option, SELECTABLE);
                    }
                    self.choose_ghost_results_lap(1);
                }
                return Some(Flow::Continue);
            }
            // The lap of the button pressed heads page 0.
            FC_GHOST_LAP => {
                if GHOST_LAP_BUTTONS.contains(&self.focus) {
                    self.choose_ghost_results_lap(self.focus);
                }
            }
            FC_GHOST_OK => self.turn_ghost_results(),
            FC_TA3LAPS_OK => return Some(self.turn_three_laps_results()),
            // Race again at once (menu mode 1); with two players the turn passes.
            FC_TA3LAPS_CONTINUE | FC_GHOST_CONTINUE => {
                if function.0 == FC_TA3LAPS_CONTINUE {
                    self.pass_turn();
                } else {
                    self.ghost_turn();
                }
                return Some(Flow::Outcome(Outcome::Race(Box::new(self.race_choice()))));
            }
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// The lap heading the ghost page, its button pressed and the others raised.
    fn choose_ghost_results_lap(&mut self, lap: usize) {
        self.ghost_results_lap = lap;
        for (k, &variable) in GHOST_LAP_VARIABLES.iter().enumerate() {
            self.poly[variable] = i32::from(k + 1 == lap);
        }
    }

    /// The `LAP n` digits over page 0's rows, the chosen lap's first.
    pub(crate) fn ghost_lap_digits(&self, menu: i32) -> Vec<SpriteDraw> {
        if menu != GHOST_RESULTS || self.poly[GHOST_PAGE_VARIABLE] != 0 {
            return Vec::new();
        }
        attack_results::lap_order(self.ghost_results_lap)
            .iter()
            .zip(attack_results::LAP_DIGIT_PLACES)
            .map(|(&lap, (x, y))| SpriteDraw {
                id: attack_results::LAP_DIGITS[lap - 1],
                x,
                y,
                mirror: SpriteMirror::None,
                part: None,
                size: None,
            })
            .collect()
    }

    /// `FC_TAFREE_OK`: pages 0, 10, 100, then the main menu.
    fn turn_free_results(&mut self) {
        let page = &mut self.poly[FREE_PAGE_VARIABLE];
        match *page {
            0 => *page = RECORDS_PAGE,
            RECORDS_PAGE => *page = ALL_TIME_PAGE,
            _ => {
                *page = 0;
                self.enter(TOP_MENU);
            }
        }
    }

    /// `FC_GHOST_OK`: page 0's buttons go for page 10, then 100, then out.
    fn turn_ghost_results(&mut self) {
        match self.poly[GHOST_PAGE_VARIABLE] {
            0 => {
                for option in GHOST_PAGE_BUTTONS {
                    self.set_state(option, HIDDEN);
                }
                self.poly[GHOST_PAGE_VARIABLE] = RECORDS_PAGE;
            }
            RECORDS_PAGE => self.poly[GHOST_PAGE_VARIABLE] = ALL_TIME_PAGE,
            _ => {
                self.poly[GHOST_PAGE_VARIABLE] = 0;
                self.restart_turns();
                self.leave_results();
            }
        }
    }

    /// `FC_TA3LAPS_OK`: from page 0 its sub-menu, 3, shows page 10; then 100; then out, for the
    /// next run.
    fn turn_three_laps_results(&mut self) -> Flow {
        let page = &mut self.poly[THREE_LAPS_PAGE_VARIABLE];
        match *page {
            0 => {
                *page = RECORDS_PAGE;
                return Flow::Continue;
            }
            RECORDS_PAGE => *page = ALL_TIME_PAGE,
            _ => {
                *page = 0;
                self.leave_results();
            }
        }
        Flow::Handled
    }

    /// Three laps' and ghosts' results left: Time Attack's menu, or the release's main menu.
    fn leave_results(&mut self) {
        match self.catalog.features.results_exit {
            ResultsExit::TimeAttack => self.enter(TIME_ATTACK),
            ResultsExit::MainMenu => self.enter(TOP_MENU),
        }
    }

    /// The page a Time Attack results menu shows, by its page variable.
    pub(crate) fn attack_page(&self, menu: i32) -> Option<Page> {
        let results = self.results.as_ref()?;
        let run = results.attack.as_ref()?;
        let track = &self.track_title();
        let fonts = &self.fonts;
        let texts = &self.result_texts;
        let page = match menu {
            THREE_LAPS_RESULTS | THREE_LAPS_MORE => match self.poly[THREE_LAPS_PAGE_VARIABLE] {
                0 => attack_results::three_laps(fonts, track, &results.player, run),
                RECORDS_PAGE => attack_results::records(fonts, texts, track, run),
                _ => results::records(fonts, texts, track, results),
            },
            GHOST_RESULTS => match self.poly[GHOST_PAGE_VARIABLE] {
                0 => attack_results::ghost(fonts, &results.player, run, self.ghost_results_lap),
                RECORDS_PAGE => attack_results::records(fonts, texts, track, run),
                _ => results::records(fonts, texts, track, results),
            },
            FREE_RESULTS => match self.poly[FREE_PAGE_VARIABLE] {
                0 => attack_results::free(fonts, track, &results.player, run),
                RECORDS_PAGE => attack_results::records(fonts, texts, track, run),
                _ => attack_results::best_laps(fonts, texts, track, run),
            },
            _ => return None,
        };
        Some(page)
    }

    /// The background a results page puts in place of its menu's, if any.
    pub(crate) fn results_background(&self, menu: i32) -> Option<i32> {
        match menu {
            FREE_RESULTS => (self.poly[FREE_PAGE_VARIABLE] != 0).then_some(FREE_STATISTICS_PICTURE),
            GHOST_RESULTS => {
                (self.poly[GHOST_PAGE_VARIABLE] != 0).then_some(GHOST_STATISTICS_PICTURE)
            }
            _ => None,
        }
    }

    /// The results menu of the run just ended.
    pub(crate) fn results_menu(&self) -> Option<i32> {
        match self.mode {
            GameMode::TimeAttack(Some(AttackRun::ThreeLaps)) => Some(THREE_LAPS_RESULTS),
            GameMode::TimeAttack(Some(AttackRun::Free)) => Some(FREE_RESULTS),
            GameMode::TimeAttack(Some(AttackRun::Ghosts)) => Some(GHOST_RESULTS),
            GameMode::SingleRace | GameMode::TimeAttack(None) | GameMode::Championship => None,
        }
    }

    /// `CHOIX_MENU_TIME_ATTACK`, also on the tracks' OK: no kind of run, no ghost list; GO waits
    /// for a kind.
    pub(crate) fn start_time_attack(&mut self) {
        self.drop_run();
        self.mode = GameMode::TimeAttack(None);
        self.one_player();
        let menu = self.menu_mut(TIME_ATTACK);
        let mut set = |option: usize, state: i32| menu.options[option].state = state;
        // The original's states: 2 for the buttons.
        set(options::TRACK, SHOWN);
        set(options::RECORDS, CHECKED);
        set(options::BACK, CHECKED);
        set(options::GO, HIDDEN);
        for option in options::LINES {
            menu.options[option].label.text.clear();
        }
        self.forget_ghosts();
    }

    /// `INSTALLE_CHOIX_TIME_ATTACK`: the track's name; before a kind with a two-player box, no
    /// boxes. The game hides them in ghost view 0, which GO leaves for good *(port: by the kind, so
    /// three laps keep their box before GO too)*.
    fn init_time_attack(&mut self) {
        let name = self.track_title();
        self.option_mut(options::TRACK).label.text = name;
        if !matches!(
            self.mode,
            GameMode::TimeAttack(Some(AttackRun::ThreeLaps | AttackRun::Ghosts))
        ) {
            for option in options::TWO_PLAYERS {
                self.set_state(option, HIDDEN);
            }
        }
        self.refresh_ghosts();
    }

    /// One of the kinds: its button chosen, GO shown and focused.
    fn choose_run(&mut self, run: AttackRun) {
        self.drop_run();
        self.mode = GameMode::TimeAttack(Some(run));
        self.set_pictures(run.option(), run.pictures().1);
        match run {
            AttackRun::Ghosts => self.offer_ghosts(),
            AttackRun::ThreeLaps | AttackRun::Free => self.withdraw_ghosts(),
        }
        self.set_state(options::GO, CHECKED);
        self.focus_on(options::GO);
        self.offer_two_players(run);
    }

    /// The kind's two-player box, both unticked: three laps box 30, ghosts box 31, free practice
    /// and one seat none.
    fn offer_two_players(&mut self, run: AttackRun) {
        let [three_laps, ghosts] = options::TWO_PLAYERS;
        let shown = match (self.catalog.features.seats, run) {
            (Seats::One, _) | (Seats::Two, AttackRun::Free) => None,
            (Seats::Two, AttackRun::ThreeLaps) => Some(three_laps),
            (Seats::Two, AttackRun::Ghosts) => Some(ghosts),
        };
        for option in options::TWO_PLAYERS {
            let state = if shown == Some(option) {
                SELECTABLE
            } else {
                HIDDEN
            };
            self.set_state(option, state);
            if let OptionKind::CheckBox { checked, .. } = &mut self.option_mut(option).kind {
                *checked = false;
            }
        }
        self.one_player();
    }

    /// The chosen kind's button raised again.
    fn drop_run(&mut self) {
        if let GameMode::TimeAttack(Some(run)) = self.mode {
            let raised = run.pictures().0;
            let option = &mut self.menu_mut(TIME_ATTACK).options[run.option()];
            if let OptionKind::Image { images } = &mut option.kind {
                images[1..].copy_from_slice(&raised);
            }
        }
    }

    fn set_pictures(&mut self, option: usize, pictures: [i32; 2]) {
        if let OptionKind::Image { images } = &mut self.option_mut(option).kind {
            images[1..].copy_from_slice(&pictures);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::tests::{click, oem_front_end};

    /// The results' OK, poly button or sub-menu button.
    const OK: usize = 0;

    /// OEM's three laps: page 0 on menu 7, pages 10 and 100 on the statistics (menu 3, from the
    /// adapter), then the main menu.
    #[test]
    fn oem_three_laps_end_on_the_main_menu() {
        let Some(mut fe) = oem_front_end() else {
            return;
        };
        fe.mode = GameMode::TimeAttack(Some(AttackRun::ThreeLaps));
        fe.enter(THREE_LAPS_RESULTS);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), THREE_LAPS_MORE);
        assert_eq!(fe.frame().sprites[0].id, FREE_STATISTICS_PICTURE);
        click(&mut fe, OK);
        assert_eq!(fe.poly[THREE_LAPS_PAGE_VARIABLE], ALL_TIME_PAGE);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), TOP_MENU);
    }

    /// OEM's ghost results end on the main menu too.
    #[test]
    fn oem_ghost_results_end_on_the_main_menu() {
        let Some(mut fe) = oem_front_end() else {
            return;
        };
        fe.mode = GameMode::TimeAttack(Some(AttackRun::Ghosts));
        fe.enter(GHOST_RESULTS);
        for _ in 0..3 {
            click(&mut fe, OK);
        }
        assert_eq!(fe.menu_id(), TOP_MENU);
    }
}
