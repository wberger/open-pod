// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu functions the port runs, by their `BETAMNU` ids. The names are Syroot's. A function the
//! port has not taken over leaves its option inert, and a menu it has not taken over does not open:
//! the front end keeps to single races and the options.

use open_pod_formats::car::CarSettings;
use open_pod_formats::menu::{NO_IMAGE, OptionKind, OptionState};
use open_pod_formats::track::TrackDirection;
use open_pod_frame::{TextDraw, UNTINTED};
use open_pod_hud::{FontId, Players, TextSize};
use open_pod_input::Player;
use open_pod_options::{DamageMode, Difficulty, Gearbox, RunKind, Views};

use crate::choice::{GhostChoice, Outcome, RaceChoice, RaceTrack, SecondCar};
use crate::edit::{self, Edit, Ending, Filter, Purpose};
use crate::front_end::{FrontEnd, Quit};
use crate::function::Function;
use crate::menu_codes::DamageFloor;
use crate::menu_id::MenuId;
use crate::setups::SlotMode;
use crate::time_attack::{self, AttackRun, GameMode};
use crate::turns::PlayerCar;

/// What a function leaves to the generic code.
pub(crate) enum Flow {
    /// A menu button opens its menu.
    Continue,
    /// The function did all.
    Handled,
    /// The front end is done.
    Outcome(Outcome),
}

/// *Port:* where Ubi Online leads, as long as there is no online service of its own.
pub(crate) const UBI_ONLINE_PAGE: &str = "https://www.ubisoft.com/games/pod-gold-edition";

/// Functions that only return 0 in the game.
const STUBS: [u16; 17] = [
    38, 39, 40, 45, 46, 47, 50, 51, 52, 53, 54, 58, 59, 71, 217, 218, 219,
];

/// The menus of a single race, Time Attack and the options.
const PORTED_MENUS: [MenuId; 26] = [
    MenuId::Main,
    MenuId::Sessions,
    MenuId::Graphics,
    MenuId::Connection,
    MenuId::Lobby,
    MenuId::Controls,
    MenuId::ChampionshipStart,
    MenuId::ChampionshipSave,
    MenuId::FirstTrack,
    MenuId::NextTrack,
    MenuId::Standings,
    MenuId::Records,
    MenuId::Exit,
    MenuId::Options,
    MenuId::RaceMode,
    MenuId::Tracks,
    MenuId::TimeAttack,
    MenuId::Cars,
    MenuId::CarSwap,
    MenuId::Setup,
    MenuId::Results,
    MenuId::FreeResults,
    MenuId::GhostResults,
    MenuId::ThreeLapsResults,
    MenuId::ThreeLapsMore,
    MenuId::Pause,
];
/// The results' OK button (`PV_MENU4_OK`): 0 on page 1, 10 on page 2.
pub(crate) const RESULTS_PAGE_VARIABLE: usize = 35;
const SECOND_PAGE: i32 = 10;
/// The results' hot-seat timer, hidden with one player.
const RESULTS_TIMER: usize = 1;

/// The difficulty shown on the main, race-mode and car menus (`PV_NIV_DIFF`).
const DIFFICULTY_VARIABLE: usize = 49;
/// The car menu's start button: 10 starts the race with one player (`PV_MENU20_GOTOP2STARTGAME`).
const GO_VARIABLE: usize = 0;
const GO_START: i32 = 10;
/// With two players, player 1's GO hands the menu to player 2 (`CHOIX_VOITURE_JOUEUR2`).
const GO_SECOND_PLAYER: i32 = 0;
/// The gearbox button (`PV_MENU20_MANUAUTO`): 0 automatic, 10 manual.
const GEARBOX_VARIABLE: usize = 1;
const GEARBOX_MANUAL: i32 = 10;
/// The track menu's mirror button (`PV_MENU17_MIRROR`): 0 its image and function 66, 10
/// blank when locked.
pub(crate) const MIRROR_VARIABLE: usize = 48;
pub(crate) const MIRROR_AVAILABLE: i32 = 0;
const MIRROR_LOCKED: i32 = 10;

/// A track box that can be chosen.
pub(crate) const TRACK_BOX: OptionState = OptionState::Checked;

/// The setup budget.
const MOST_PER_VALUE: i32 = 100;
const MOST_OPPONENTS: u8 = 7;
/// Every computer driver of the track's file, as many as the grid takes beside the humans.
pub(crate) const ALL_OPPONENTS: u8 = MOST_OPPONENTS;

/// Main menu: the buttons, Ubi Online among them, and a plate the init hides.
mod main_menu {
    pub(super) const SELECTABLE: [usize; 6] = [0, 1, 2, ONLINE, 4, 5];
    pub(super) const ONLINE: usize = 3;
    pub(super) const PLATE: usize = 6;
}

/// The track menu (17): 16 boxes per page with their names.
pub(crate) mod tracks {
    pub(crate) const PER_PAGE: usize = 16;
    pub(crate) const BOXES: [usize; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 51, 52, 53, 54];
    pub(crate) const CHAMPIONSHIP_BOXES: [usize; 16] = [
        12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 55, 56, 57, 58,
    ];
    pub(crate) const NAMES: [usize; 16] = [
        29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 47, 48, 49, 50,
    ];
    /// A shown track's box image.
    pub(crate) const BOX_IMAGES: [i32; 16] = [
        237, 238, 239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 267, 268, 269, 270,
    ];
    /// An empty box.
    pub(crate) const EMPTY_BOX: [i32; 2] = [271, 272];
    pub(crate) const PREVIOUS_PAGE: usize = 24;
    pub(crate) const NEXT_PAGE: usize = 25;
    pub(crate) const DELETE: usize = 26;
    pub(crate) const ADD: usize = 27;
    pub(crate) const OK: usize = 28;
    pub(crate) const TITLE: usize = 41;
    pub(crate) const PREVIEW: usize = 42;
    pub(crate) const BACK: usize = 43;
    /// Plates over the championship's buttons.
    pub(crate) const COVERS: [usize; 3] = [44, 45, 46];
    pub(crate) const MIRROR: usize = 59;
    /// A track's preview: its file's first image, at `627 + 3·track`.
    pub(crate) const PREVIEW_BASE: i32 = 627;
    pub(crate) const PREVIEW_STRIDE: i32 = 3;
}

/// The car menu (24).
pub(crate) mod cars {
    pub(crate) const GO: usize = 0;
    pub(crate) const NEXT: usize = 4;
    pub(crate) const PREVIOUS: usize = 5;
    /// The setup screen's button, and the next and previous car: off with a random car.
    pub(crate) const CHOOSING: [usize; 3] = [1, NEXT, PREVIOUS];
    /// The hot-seat timer, hidden with one player.
    pub(super) const TIMER: usize = 8;
    pub(crate) const IMAGE: usize = 6;
    pub(super) const SWAP: usize = 7;
}

/// The setup screen opened in split screen from a track menu: the next entry keeps its player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SplitSetup {
    #[default]
    Closed,
    Open,
}

/// The setup menu (26): five values with a raise and a lower button each.
mod setup {
    pub(super) const RAISE: usize = 5;
    pub(super) const LOWER: usize = 10;
    pub(super) const VALUES: usize = 15;
    pub(super) const BUDGET: usize = 20;
    pub(super) const LEFT: usize = 21;
    pub(super) const GRAPH: usize = 22;
    pub(super) const SLOTS: std::ops::Range<usize> = 23..28;
    pub(super) const TEST: usize = 4;
    pub(super) const SPLIT: usize = 29;
    /// Default and Save: their up link is the test drive, or the player's name.
    pub(super) const UP_TO_SPLIT: [usize; 2] = [0, 2];
    /// The hot-seat timer.
    pub(super) const TIMER: usize = 28;
}

/// The options menu (10).
mod options {
    pub(super) const COVER: usize = 21;
    pub(super) const MORE: usize = 8;
    pub(super) const FEWER: usize = 22;
    pub(super) const OPPONENTS: usize = 23;
    pub(super) const GRAPHICS: usize = 26;
    /// Easy, normal, hard plates.
    pub(super) const DIFFICULTY: [usize; 3] = [9, 24, 10];
    /// Off, global, sector plates.
    pub(super) const DAMAGE: [usize; 3] = [11, 25, 12];
    pub(super) const SELECTABLE: [usize; 6] = [0, 1, 2, 5, 6, 7];
    /// The players' name boxes.
    pub(super) const NAMES: [usize; 2] = [17, 18];
}

/// The pause menu (32): its panel and buttons, the question and its warnings.
mod pause {
    pub(super) const PANEL: usize = 0;
    pub(super) const RESUME: usize = 1;
    /// To the championship or Time Attack menu: not in a single race.
    pub(super) const QUIT_MODE: usize = 2;
    pub(super) const QUIT_MAIN_MENU: usize = 3;
    pub(super) const QUIT_GAME: usize = 4;
    pub(super) const QUESTION: usize = 5;
    pub(super) const YES: usize = 6;
    pub(super) const NO: usize = 7;
    /// "Really quit to main menu?", "… to championship?", "… to Time Attack?".
    pub(super) const WARNINGS: [usize; 3] = [8, 9, 10];
    /// The quit to Time Attack's images.
    pub(super) const TIME_ATTACK_QUIT: [i32; 3] = [14, 14, 15];
    /// The quit to the championship's images.
    pub(super) const CHAMPIONSHIP_QUIT: [i32; 3] = [3, 3, 4];
}

/// The menus the port opens.
pub(crate) fn ported_menu(id: MenuId) -> bool {
    PORTED_MENUS.contains(&id)
}

/// The functions [`FrontEnd::run`] runs itself.
const OWN_FUNCTIONS: [Function; 35] = [
    Function::Nothing,
    Function::Quit,
    Function::SubMenu,
    Function::Back,
    Function::SingleRace,
    Function::DifficultyEasy,
    Function::DifficultyNormal,
    Function::DifficultyHard,
    Function::OpenQuitConfirmation,
    Function::OnePlayer,
    Function::OpenCarChoice,
    Function::InitMainMenu,
    Function::UbiOnline,
    Function::StartRace,
    Function::NextCar,
    Function::PreviousCar,
    Function::CarsBack,
    Function::ChooseSingleRaceTrack,
    Function::MirrorTrack,
    Function::RemoveOpponent,
    Function::Gearbox,
    Function::OpenTrackPreview,
    Function::TrackChosen,
    Function::OptionsPlayer1,
    Function::OptionsPlayer2,
    Function::ChooseTrack,
    Function::InitOptions,
    Function::OptionsDifficulty,
    Function::OptionsDamage,
    Function::AddOpponent,
    Function::OptionsBack,
    Function::Credits,
    Function::NextTracks,
    Function::PreviousTracks,
    Function::OpenRaceMode,
];

/// The setup screen's functions (menu 26).
const SETUP_FUNCTIONS: [Function; 10] = [
    Function::InitSetup,
    Function::SetupEditBox,
    Function::SetupUp,
    Function::SetupDown,
    Function::SetupDefault,
    Function::SetupLoad,
    Function::SetupSave,
    Function::SetupTestTrack,
    Function::SetupSplit,
    Function::SetupFiles,
];

/// The pause's and the results' functions.
const RACE_SCREEN_FUNCTIONS: [Function; 8] = [
    Function::InitRaceResults,
    Function::RaceResultsOk,
    Function::Resume,
    Function::BackToMainMenu,
    Function::PauseWithoutResume,
    Function::PauseAskConfirmation,
    Function::PauseYes,
    Function::PauseNo,
];

/// A screen's functions and what runs them: `None` for a function it leaves to the next.
struct Screen {
    functions: &'static [Function],
    run: fn(&mut FrontEnd, Function) -> Option<Flow>,
}

/// The screens with their own functions, asked in this order before [`FrontEnd::run`]'s own.
/// A function goes in one place here: dispatch and [`ported_function`] both read it.
const SCREENS: [Screen; 15] = [
    Screen {
        functions: &crate::track_list::FUNCTIONS,
        run: |f, function| f.run_track_list(function),
    },
    Screen {
        functions: &RACE_SCREEN_FUNCTIONS,
        run: |f, function| f.run_race_screens(function),
    },
    Screen {
        functions: &SETUP_FUNCTIONS,
        run: |f, function| f.run_setup(function),
    },
    Screen {
        functions: &time_attack::FUNCTIONS,
        run: |f, function| f.run_time_attack(function),
    },
    Screen {
        functions: &crate::records_screen::FUNCTIONS,
        run: |f, function| f.run_records_screen(function),
    },
    Screen {
        functions: &crate::turns::FUNCTIONS,
        run: |f, function| f.run_turns(function),
    },
    Screen {
        functions: &crate::championship::FUNCTIONS,
        run: |f, function| f.run_championship(function),
    },
    Screen {
        functions: &crate::championship_files::FUNCTIONS,
        run: |f, function| f.run_championship_files(function),
    },
    Screen {
        functions: &crate::sound_options::FUNCTIONS,
        run: |f, function| f.run_sound_options(function),
    },
    Screen {
        functions: &crate::controls::FUNCTIONS,
        run: |f, function| f.run_controls(function),
    },
    Screen {
        functions: &crate::car_swap::FUNCTIONS,
        run: |f, function| f.run_car_swap(function),
    },
    Screen {
        functions: &crate::lobby::FUNCTIONS,
        run: |f, function| f.run_lobby(function),
    },
    Screen {
        functions: &crate::multi_player::FUNCTIONS,
        run: |f, function| f.run_multi_player(function),
    },
    Screen {
        functions: &crate::sessions::FUNCTIONS,
        run: |f, function| f.run_sessions(function),
    },
    Screen {
        functions: &crate::graphics::FUNCTIONS,
        run: |f, function| f.run_graphics(function),
    },
];

/// The functions the port runs, stubs included.
pub(crate) fn ported_function(function: Function) -> bool {
    STUBS.contains(&function.id())
        || OWN_FUNCTIONS.contains(&function)
        || SCREENS
            .iter()
            .any(|screen| screen.functions.contains(&function))
}

/// The option focused when a menu opens: the first whose state is exactly 1, or the first; the
/// track menu then its OK.
pub(crate) fn first_focus(menu: MenuId, states: impl Iterator<Item = OptionState>) -> usize {
    if menu == MenuId::Tracks {
        return tracks::OK;
    }
    states
        .enumerate()
        .find(|&(_, state)| state.is_selectable())
        .map_or(0, |(at, _)| at)
}

/// The difficulty's place in the menus' lists: easy, normal, hard.
fn difficulty_index(difficulty: Difficulty) -> usize {
    match difficulty {
        Difficulty::Easy => 0,
        Difficulty::Normal => 1,
        Difficulty::Hard => 2,
    }
}

impl FrontEnd {
    /// The functions of the screens with their own modules.
    fn run_screens(&mut self, function: Function) -> Option<Flow> {
        SCREENS
            .iter()
            .find_map(|screen| (screen.run)(self, function))
    }

    pub(crate) fn run(&mut self, function: Function) -> Flow {
        if let Some(flow) = self.run_screens(function) {
            return flow;
        }
        match function {
            Function::Quit => return Flow::Outcome(Outcome::Quit),
            Function::UbiOnline => return self.open_online(),
            Function::SubMenu => {
                if let OptionKind::SubMenu { menu } = self.option(self.focus).kind {
                    self.enter(MenuId::from(menu));
                }
                return Flow::Handled;
            }
            Function::Back | Function::CarsBack | Function::OptionsBack => {
                self.back();
                return Flow::Handled;
            }
            Function::SingleRace => {
                // Single race: the car menu returns to the tracks, the tracks to this menu.
                self.mode = GameMode::SingleRace;
                self.one_player();
                self.menu_mut(MenuId::Cars).previous = MenuId::Tracks.id();
                self.menu_mut(MenuId::Tracks).previous = MenuId::RaceMode.id();
            }
            Function::DifficultyEasy | Function::DifficultyNormal | Function::DifficultyHard => {
                self.settings.difficulty = match function {
                    Function::DifficultyEasy => Difficulty::Easy,
                    Function::DifficultyNormal => Difficulty::Normal,
                    _ => Difficulty::Hard,
                };
                self.back();
                return Flow::Handled;
            }
            Function::OpenQuitConfirmation => {
                self.set_state(0, OptionState::Selectable);
                self.set_state(1, OptionState::Selectable);
            }
            Function::InitMainMenu => {
                self.end_dural();
                self.init_main_menu();
            }
            Function::OpenTrackPreview => self.init_tracks(),
            Function::ChooseTrack | Function::ChooseSingleRaceTrack => self.choose_track(),
            Function::MirrorTrack => self.mirror_track(),
            Function::NextTracks => self.next_page(),
            Function::PreviousTracks => self.previous_page(),
            Function::TrackChosen => {
                // OK: the car menu, returning here, or Time Attack's menu; the track is kept for
                // the next start.
                self.settings.track = Some(self.catalog.tracks[self.track].file.clone());
                if let GameMode::TimeAttack(_) = self.mode {
                    self.start_time_attack();
                    self.enter(MenuId::TimeAttack);
                } else {
                    self.open_cars();
                }
                return Flow::Handled;
            }
            Function::OpenCarChoice => self.init_cars(),
            Function::NextCar => self.switch_car(1),
            Function::PreviousCar => self.switch_car(-1),
            Function::Gearbox => {
                self.gearbox = match self.gearbox {
                    Gearbox::Automatic => Gearbox::Manual,
                    Gearbox::Manual => Gearbox::Automatic,
                };
                self.show_gearbox();
            }
            Function::StartRace => {
                return self.launch().map_or(Flow::Handled, |choice| {
                    Flow::Outcome(Outcome::Race(Box::new(choice)))
                });
            }
            Function::OptionsPlayer1 | Function::OptionsPlayer2 => {
                self.type_name(usize::from(function == Function::OptionsPlayer2));
                return Flow::Handled;
            }
            Function::InitOptions => self.init_options(),
            Function::Credits => self.requests.showing = Some(crate::choice::Showing::Credits),
            Function::OptionsDifficulty => {
                (self.settings.difficulty, self.settings.damage) =
                    next_difficulty(self.settings.difficulty);
                self.show_levels();
            }
            Function::OptionsDamage => self.step_damage(),
            Function::RemoveOpponent => {
                self.settings.opponents = self
                    .settings
                    .opponents
                    .checked_sub(1)
                    .unwrap_or(MOST_OPPONENTS);
                self.show_opponents();
            }
            Function::AddOpponent => {
                self.settings.opponents = if self.settings.opponents >= MOST_OPPONENTS {
                    0
                } else {
                    self.settings.opponents + 1
                };
                self.show_opponents();
            }
            _ => {}
        }
        Flow::Continue
    }

    /// The setup screen's functions (menu 26); `None` for others.
    fn run_setup(&mut self, function: Function) -> Option<Flow> {
        match function {
            // With Load's slots open, back closes them.
            Function::Back if self.menu_id() == MenuId::Setup && self.slots_open => {
                self.close_slots();
            }
            Function::InitSetup => {
                self.init_setup();
                return Some(Flow::Continue);
            }
            Function::SetupLoad => self.open_slots(SlotMode::Load),
            Function::SetupSave => self.open_slots(SlotMode::Save),
            Function::SetupFiles => self.choose_slot(),
            Function::SetupTestTrack => return Some(Flow::Outcome(self.test_drive())),
            // The other player's car.
            Function::SetupSplit => {
                self.keep_chosen_car();
                self.choose_for(self.turns.chooser.other());
                self.init_setup();
            }
            Function::SetupEditBox => self.type_value(),
            Function::SetupUp | Function::SetupDown | Function::SetupDefault => {
                match function {
                    Function::SetupUp => self.raise_value(),
                    Function::SetupDown => self.lower_value(),
                    _ => {
                        self.default_setup();
                        self.show_setup();
                    }
                }
                return Some(Flow::Continue);
            }
            _ => return None,
        }
        Some(Flow::Handled)
    }

    pub(crate) fn set_state(&mut self, option: usize, state: OptionState) {
        self.option_mut(option).state = state;
    }

    /// The functions of the screens around a race: the pause and the results; `None` for
    /// the others.
    fn run_race_screens(&mut self, function: Function) -> Option<Flow> {
        Some(match function {
            Function::InitRaceResults => {
                self.init_results();
                Flow::Continue
            }
            Function::RaceResultsOk => {
                self.turn_results();
                Flow::Handled
            }
            Function::Resume if self.paused() => Flow::Outcome(self.resume()),
            Function::BackToMainMenu => Flow::Outcome(self.end_race(MenuId::Main)),
            Function::PauseWithoutResume => {
                self.init_pause();
                Flow::Continue
            }
            Function::PauseAskConfirmation => {
                self.ask();
                Flow::Handled
            }
            Function::PauseYes => self.answer_yes(),
            Function::PauseNo => {
                self.answer_no();
                Flow::Handled
            }
            _ => return None,
        })
    }

    /// `PA_YOU_SAY_NO`: the panel again, the quit asked about focused.
    fn answer_no(&mut self) {
        self.init_pause();
        let option = match self.quitting {
            Quit::Mode => pause::QUIT_MODE,
            Quit::MainMenu => pause::QUIT_MAIN_MENU,
            Quit::Game => pause::QUIT_GAME,
        };
        self.focus_on(option);
    }

    /// `INACTIVE_RESUME_GAME_DS_PAUSE_LINK`, one player: the panel, Resume, the two quits, and in
    /// Time Attack the quit to its menu (images 14/15); no question.
    fn init_pause(&mut self) {
        self.set_state(pause::PANEL, OptionState::Disabled);
        self.set_state(pause::RESUME, OptionState::Selectable);
        let quit_images = match self.mode {
            GameMode::TimeAttack(_) => Some(pause::TIME_ATTACK_QUIT),
            GameMode::Championship => Some(pause::CHAMPIONSHIP_QUIT),
            GameMode::SingleRace => None,
        };
        if let Some(quit) = quit_images {
            self.set_state(pause::QUIT_MODE, OptionState::Selectable);
            if let OptionKind::Image { images } = &mut self.option_mut(pause::QUIT_MODE).kind {
                *images = quit;
            }
        } else {
            self.set_state(pause::QUIT_MODE, OptionState::Hidden);
        }
        self.set_state(pause::QUIT_MAIN_MENU, OptionState::Selectable);
        self.set_state(pause::QUIT_GAME, OptionState::Selectable);
        for option in [pause::QUESTION, pause::YES, pause::NO]
            .into_iter()
            .chain(pause::WARNINGS)
        {
            self.set_state(option, OptionState::Hidden);
        }
    }

    /// `PA_DEMANDE_CONFIRMATION`: the panel goes, the question with YES and NO comes, with the
    /// warning of the quit (quitting the game has its own in the box); NO is focused.
    fn ask(&mut self) {
        self.quitting = match self.focus {
            pause::QUIT_MODE => Quit::Mode,
            pause::QUIT_GAME => Quit::Game,
            _ => Quit::MainMenu,
        };
        for option in pause::PANEL..=pause::QUIT_GAME {
            self.set_state(option, OptionState::Hidden);
        }
        self.set_state(pause::QUESTION, OptionState::Disabled);
        self.set_state(pause::YES, OptionState::Selectable);
        self.set_state(pause::NO, OptionState::Selectable);
        let warning = match self.quitting {
            Quit::MainMenu => Some(pause::WARNINGS[0]),
            Quit::Mode if self.mode == GameMode::Championship => Some(pause::WARNINGS[1]),
            Quit::Mode => Some(pause::WARNINGS[2]),
            Quit::Game => None,
        };
        for option in pause::WARNINGS {
            let state = if Some(option) == warning {
                OptionState::Disabled
            } else {
                OptionState::Hidden
            };
            self.set_state(option, state);
        }
        self.focus_on(pause::NO);
    }

    /// `PA_YOU_SAY_YES`: to the main menu, or out of the game.
    fn answer_yes(&mut self) -> Flow {
        match self.quitting {
            Quit::MainMenu => Flow::Outcome(self.end_race(MenuId::Main)),
            Quit::Game => Flow::Outcome(Outcome::Quit),
            // Loop mode 7: the race ends without results, for Time Attack's menu or the
            // championship's track.
            Quit::Mode if self.mode == GameMode::Championship => {
                let menu = self.championship_preview();
                Flow::Outcome(self.end_race(menu))
            }
            Quit::Mode => Flow::Outcome(self.end_race(MenuId::TimeAttack)),
        }
    }

    /// `FC_INIT_SINGLERACE`: page 1, no hot-seat timer.
    fn init_results(&mut self) {
        self.poly[RESULTS_PAGE_VARIABLE] = 0;
        self.set_state(RESULTS_TIMER, OptionState::Hidden);
    }

    /// `FC_SINGLERACE_OK`: page 2, then out to the main menu; a session's to its lobby (*port:* the
    /// way there is not traced).
    fn turn_results(&mut self) {
        if self.poly[RESULTS_PAGE_VARIABLE] == 0 {
            self.poly[RESULTS_PAGE_VARIABLE] = SECOND_PAGE;
        } else {
            self.poly[RESULTS_PAGE_VARIABLE] = 0;
            let menu = if self.networked() {
                MenuId::Lobby
            } else {
                MenuId::Main
            };
            self.enter(menu);
        }
    }

    /// `BROWSER_GENERAL` (127): *port:* POD's page at Ubisoft, as Ubi Online's servers are gone.
    fn open_online(&mut self) -> Flow {
        self.requests.link = Some(UBI_ONLINE_PAGE);
        Flow::Handled
    }

    /// `INIT_MENU_0`: the buttons and the difficulty plate. Ubi Online, off in the original without
    /// `Configuration`, is on: *port:* it opens POD's page.
    fn init_main_menu(&mut self) {
        for option in main_menu::SELECTABLE {
            self.set_state(option, OptionState::Selectable);
        }
        self.set_state(main_menu::PLATE, OptionState::Hidden);
        self.poly[DIFFICULTY_VARIABLE] = difficulty_index(self.settings.difficulty) as i32;
    }

    /// The links every track menu init patches.
    pub(crate) fn patch_track_links(&mut self) {
        self.option_mut(tracks::NEXT_PAGE).links.left = 58;
        self.option_mut(tracks::BOXES[12]).links.up = tracks::NEXT_PAGE as i16;
        self.option_mut(tracks::BOXES[0]).links.up = tracks::PREVIOUS_PAGE as i16;
        self.option_mut(tracks::PREVIOUS_PAGE).links.down = 0;
        self.option_mut(tracks::NEXT_PAGE).links.down = tracks::BOXES[12] as i16;
    }

    /// `INSTALLE_AFFICHE_GRAPHIQUE_CIRCUIT` for a single race.
    fn init_tracks(&mut self) {
        self.patch_track_links();
        // The grid's bottom row and last name lead down to OK.
        for option in [
            tracks::BOXES[3],
            tracks::BOXES[7],
            tracks::BOXES[11],
            tracks::BOXES[15],
            tracks::NAMES[11],
        ] {
            self.option_mut(option).links.down = tracks::OK as i16;
        }

        // A single race has no list: its row and buttons go, plates cover them.
        for option in tracks::CHAMPIONSHIP_BOXES {
            self.set_state(option, OptionState::Hidden);
        }
        self.set_state(tracks::DELETE, OptionState::Hidden);
        self.set_state(tracks::ADD, OptionState::Hidden);
        for option in tracks::COVERS {
            self.set_state(option, OptionState::Disabled);
        }
        for option in tracks::BOXES.into_iter().chain(tracks::CHAMPIONSHIP_BOXES) {
            if let OptionKind::CheckBox { checked, .. } = &mut self.option_mut(option).kind {
                *checked = false;
            }
        }
        self.checked = None;
        self.set_state(tracks::BACK, OptionState::Selectable);
        self.set_state(tracks::OK, OptionState::Selectable);
        self.init_track_preview();
        self.show_mirror_button();

        let count = self.catalog.tracks.len();
        self.track = self.track.min(count.saturating_sub(1));
        self.page = self.track / tracks::PER_PAGE * tracks::PER_PAGE;
        self.select_track(self.track);
        let last = (count - self.page).min(tracks::PER_PAGE) - 1;
        self.option_mut(tracks::OK).links.up = tracks::BOXES[last] as i16;
    }

    /// The track's name and image only show; the squeeze draws the image (`squeeze.rs`).
    pub(crate) fn init_track_preview(&mut self) {
        self.option_mut(tracks::TITLE).label.text = " ".into();
        self.option_mut(tracks::PREVIEW).kind = OptionKind::Image {
            images: [NO_IMAGE; 3],
        };
        for option in [tracks::TITLE, tracks::PREVIEW] {
            self.set_state(option, OptionState::Shown);
        }
    }

    /// The mirror button: with the difficulty's mirrored tracks open it shows, and ADD and Back
    /// lead to it; locked it is blank, and they lead to each other.
    pub(crate) fn show_mirror_button(&mut self) {
        let (image, state, add_right, back_left) = if self.mirrors_unlocked() {
            (
                MIRROR_AVAILABLE,
                OptionState::Selectable,
                tracks::MIRROR,
                tracks::MIRROR,
            )
        } else {
            (
                MIRROR_LOCKED,
                OptionState::Disabled,
                tracks::BACK,
                tracks::ADD,
            )
        };
        self.poly[MIRROR_VARIABLE] = image;
        self.set_state(tracks::MIRROR, state);
        self.option_mut(tracks::ADD).links.right = add_right as i16;
        self.option_mut(tracks::BACK).links.left = back_left as i16;
    }

    /// A box or name is chosen.
    fn choose_track(&mut self) {
        let focus = self.focus;
        let slot = tracks::BOXES
            .iter()
            .position(|&o| o == focus)
            .or_else(|| tracks::NAMES.iter().position(|&o| o == focus));
        if let Some(slot) = slot {
            let track = self.page + slot;
            if track < self.catalog.tracks.len() {
                self.select_track(track);
                // OK next.
                self.focus_on(tracks::OK);
            }
        }
    }

    fn select_track(&mut self, track: usize) {
        self.track = track;
        // A track without a mirrored version is driven as built.
        if !self.catalog.tracks[track].mirrored {
            self.direction = TrackDirection::Forward;
        }
        self.refresh_page();
    }

    /// The chosen track's name as the menus and results show it: mirrored, reversed (`strrev`).
    pub(crate) fn track_title(&self) -> String {
        let name = &self.catalog.tracks[self.track].name;
        match self.direction {
            TrackDirection::Forward => name.clone(),
            TrackDirection::Mirrored => name.chars().rev().collect(),
        }
    }

    /// The track menu's title: the chosen track's name, reversed when mirrored, centred between x
    /// 50 and 235, standing on y 60 plus half its height, in font 0.
    pub(crate) fn track_menu_title(&self, menu: MenuId) -> Option<TextDraw> {
        const CENTRE: (i32, i32) = (i32::midpoint(50, 235), i32::midpoint(40, 80));
        const FONT: FontId = FontId(0);
        if menu != MenuId::Tracks {
            return None;
        }
        let text = self.track_title();
        let (width, height) = self
            .fonts
            .get(FONT)
            .measure(text.as_bytes(), TextSize::Full);
        Some(TextDraw {
            font: FONT,
            size: TextSize::Full,
            x: CENTRE.0 - width / 2,
            y: CENTRE.1 + height / 2,
            text,
            tint: UNTINTED,
        })
    }

    /// The chosen track's direction.
    #[must_use]
    pub fn track_direction(&self) -> TrackDirection {
        self.direction
    }

    /// `MIRROR_TRACK`: the chosen track's direction turned, if it has a mirrored version.
    fn mirror_track(&mut self) {
        if self.catalog.tracks[self.track].mirrored {
            self.direction = match self.direction {
                TrackDirection::Forward => TrackDirection::Mirrored,
                TrackDirection::Mirrored => TrackDirection::Forward,
            };
        }
    }

    /// `CHOIX_CIRCUITS_SUIVANTS`: the next 16 tracks; the chosen track moves on 16, at most to the
    /// last.
    fn next_page(&mut self) {
        let count = self.catalog.tracks.len();
        if self.page + tracks::PER_PAGE >= count {
            return;
        }
        self.track = (self.track + tracks::PER_PAGE).min(count - 1);
        self.page += tracks::PER_PAGE;
        self.page_turned();
        self.select_track(self.track);
    }

    /// `CHOIX_CIRCUITS_PRECEDENTS`: the 16 tracks before, the chosen track with them.
    fn previous_page(&mut self) {
        if self.page == 0 {
            return;
        }
        self.page -= tracks::PER_PAGE;
        self.track -= tracks::PER_PAGE;
        self.page_turned();
        self.select_track(self.track);
    }

    /// At the first or last page the button pressed goes, and the focus to the other.
    pub(crate) fn page_turned(&mut self) {
        if self.page == 0 {
            self.focus_on(tracks::NEXT_PAGE);
        } else if self.page + tracks::PER_PAGE >= self.catalog.tracks.len() {
            self.focus_on(tracks::PREVIOUS_PAGE);
        }
    }

    /// Names and boxes of the page; the chosen track's box checked.
    fn refresh_page(&mut self) {
        let count = self.catalog.tracks.len();
        let shown = (count - self.page).min(tracks::PER_PAGE);
        for slot in 0..tracks::PER_PAGE {
            // Name state, name, box state, box images.
            let (name_state, name, box_state, images) = if slot < shown {
                let name = self.catalog.tracks[self.page + slot].name.clone();
                let images = [tracks::BOX_IMAGES[slot]; 2];
                (OptionState::Selectable, name, TRACK_BOX, images)
            } else {
                (
                    OptionState::Shown,
                    String::new(),
                    OptionState::Shown,
                    tracks::EMPTY_BOX,
                )
            };
            let label = self.option_mut(tracks::NAMES[slot]);
            label.label.text = name;
            label.state = name_state;
            let checkbox = self.option_mut(tracks::BOXES[slot]);
            checkbox.state = box_state;
            if let OptionKind::CheckBox {
                images: shown_images,
                checked,
            } = &mut checkbox.kind
            {
                *shown_images = images;
                *checked = false;
            }
        }
        self.checked = self
            .track
            .checked_sub(self.page)
            .filter(|&slot| slot < shown)
            .map(|slot| tracks::BOXES[slot]);
        if let Some(option) = self.checked
            && let OptionKind::CheckBox { checked, .. } = &mut self.option_mut(option).kind
        {
            *checked = true;
        }
        let previous = if self.page == 0 {
            OptionState::Shown
        } else {
            OptionState::Selectable
        };
        self.set_state(tracks::PREVIOUS_PAGE, previous);
        let next = if self.page + tracks::PER_PAGE < count {
            OptionState::Selectable
        } else {
            OptionState::Shown
        };
        self.set_state(tracks::NEXT_PAGE, next);
    }

    /// The car menu from the tracks; in split screen player 1 chooses first.
    fn open_cars(&mut self) {
        if self.views == Views::Split {
            self.first_turn();
        }
        self.menu_mut(MenuId::Cars).previous = MenuId::Tracks.id();
        self.enter(MenuId::Cars);
    }

    /// `INSTALLE_INIT_CHOIX_VOITURES_2JOUEURS` with one player.
    fn init_cars(&mut self) {
        self.menu_mut(MenuId::Setup).previous = MenuId::Cars.id();
        self.split_setup = SplitSetup::Closed;
        // One player: no hot-seat timers.
        self.set_state(cars::TIMER, OptionState::Hidden);
        self.menu_mut(MenuId::Setup).options[setup::TIMER].state = OptionState::Hidden;
        self.show_timer();
        // A session checks the setup: no code's budget, no setup past it.
        if self.networked() {
            self.cheats.budget = crate::menu_codes::BUDGET;
            if !self.setups[self.turns.chooser.index()][self.car].is_valid() {
                self.default_setup();
            }
        }
        self.poly[DIFFICULTY_VARIABLE] = difficulty_index(self.settings.difficulty) as i32;
        // A random car is drawn, and cannot be changed or set up.
        let random_car = self.mode == GameMode::Championship && self.championship.kind.random_car();
        if random_car {
            self.car = self.random.below(self.catalog.cars.len());
            // Split screen: player 2's too.
            if self.views == Views::Split {
                self.turns.cars[Player::Two.index()].car =
                    self.random.below(self.catalog.cars.len());
            }
        }
        for option in cars::CHOOSING {
            self.set_state(
                option,
                if random_car {
                    OptionState::Disabled
                } else {
                    OptionState::Selectable
                },
            );
        }
        self.show_chooser();
        // The image only shows.
        self.set_state(cars::IMAGE, OptionState::Disabled);
        // The car swap, which the game shows only with `Configuration`.
        self.set_state(cars::SWAP, OptionState::Selectable);
        self.set_state(cars::GO, OptionState::Selectable);
    }

    /// The chooser's car, gearbox and GO: with two players player 1's GO hands the menu on, player
    /// 2's starts the race. The setup is kept as it stands: the init checks it only in network
    /// play, so `DURAL`'s stays.
    pub(crate) fn show_chooser(&mut self) {
        let two = self.turns.players == Players::TakingTurns || self.views == Views::Split;
        let hands_on = two && self.turns.chooser == Player::One;
        self.poly[GO_VARIABLE] = if hands_on { GO_SECOND_PLAYER } else { GO_START };
        self.show_gearbox();
        self.show_car();
    }

    /// The next or previous car, wrapping. The budget goes back to 300, `ROCKET`'s too; the setup
    /// of the car left is kept if valid, else reset.
    pub(crate) fn switch_car(&mut self, by: isize) {
        self.cheats.budget = crate::menu_codes::BUDGET;
        if !self.setups[self.turns.chooser.index()][self.car].is_valid() {
            self.default_setup();
        }
        let count = self.catalog.cars.len() as isize;
        self.car = (self.car as isize + by).rem_euclid(count) as usize;
        self.show_car();
    }

    fn show_car(&mut self) {
        let image = self.catalog.cars[self.car].preview;
        self.option_mut(cars::IMAGE).kind = OptionKind::Image { images: [image; 3] };
    }

    fn show_gearbox(&mut self) {
        self.poly[GEARBOX_VARIABLE] = match self.gearbox {
            Gearbox::Automatic => 0,
            Gearbox::Manual => GEARBOX_MANUAL,
        };
    }

    /// `LANCEMENT_COURSE`: the chooser's car kept; a ghost run takes its turn as it loads.
    pub(crate) fn launch(&mut self) -> Option<RaceChoice> {
        self.keep_chosen_car();
        // Alone in a single race or Time Attack, the car is kept for the next start
        // (`Player1DefaultCar`).
        let alone = matches!(self.mode, GameMode::SingleRace | GameMode::TimeAttack(_));
        if alone && self.session_humans() == 1 {
            self.settings.car = Some(self.catalog.cars[self.car].file.clone());
        }
        if self.mode == GameMode::TimeAttack(Some(AttackRun::Ghosts)) {
            self.ghost_turn();
        }
        // A championship shows one human its first track first; two race at once, on one machine or
        // more.
        if self.mode == GameMode::Championship && self.session_humans() == 1 {
            self.enter(MenuId::FirstTrack);
            return None;
        }
        self.arm_timer();
        Some(self.race_choice())
    }

    pub(crate) fn race_choice(&self) -> RaceChoice {
        let ghosts = match self.mode {
            GameMode::TimeAttack(Some(AttackRun::Ghosts)) => self.ghost_choice(),
            _ => GhostChoice::None,
        };
        let (kind, laps, opponents) = match self.mode {
            GameMode::TimeAttack(Some(run)) => {
                let (kind, laps) = run.race();
                (kind, laps, 0)
            }
            // The championship starts at 3 laps, but each race takes its track's, as the original's
            // saves show (`POD0.NS`: 5 on BANK).
            GameMode::Championship => (
                RunKind::Race,
                self.catalog.tracks[self.championship_race().0.track].laps,
                self.settings.opponents,
            ),
            GameMode::SingleRace | GameMode::TimeAttack(None) => (
                RunKind::Race,
                self.catalog.tracks[self.track].laps,
                self.settings.opponents,
            ),
        };
        let (track, direction, championship) = match self.mode {
            GameMode::Championship => {
                let (race, championship) = self.championship_race();
                (race.track, race.direction, Some(championship))
            }
            _ => (self.track, self.direction, None),
        };
        // Network play and a normal championship take every computer driver, not the Options'
        // number.
        let every = self.networked()
            || (self.mode == GameMode::Championship
                && self.championship.kind == crate::championship::ChampionshipKind::Simple);
        let opponents = if every { ALL_OPPONENTS } else { opponents };
        let mut options = self.settings.clone();
        // A duel or team play loads no computer drivers.
        options.opponents = match (self.duel, self.session_teams()) {
            (crate::lobby::Duel::Off, None) => opponents,
            _ => 0,
        };
        let (driver, PlayerCar { car, gearbox }) = self.driver();
        // A random car runs as built: its stored setup is not loaded.
        let random_car = self.mode == GameMode::Championship && self.championship.kind.random_car();
        let settings = |player: Player, car: usize| {
            if random_car {
                self.catalog.cars[car].defaults
            } else {
                self.setups[player.index()][car]
            }
        };
        let second = (self.views == Views::Split).then(|| {
            let PlayerCar { car, gearbox } = self.turns.cars[Player::Two.index()];
            SecondCar {
                car,
                settings: settings(Player::Two, car),
                gearbox,
            }
        });
        RaceChoice {
            kind,
            ghosts,
            track: RaceTrack::Listed(track),
            car,
            settings: settings(driver, car),
            gearbox,
            second,
            players: self.turns.players,
            driver,
            options,
            laps,
            direction,
            championship,
            finish: self.finish(car),
        }
    }

    /// `INIT_ADVANCED_SETTINGS`, not in a slot. In split screen from a track menu: a player's car,
    /// player 1's on entering, their name on the button that switches (option 29), no test drive.
    fn init_setup(&mut self) {
        // `DURAL` ends, and may act again.
        self.end_dural();
        for option in (1..=3).chain(setup::RAISE..setup::BUDGET) {
            self.set_state(option, OptionState::Selectable);
        }
        let previous = self.menus[self.current].previous;
        let from_track = [MenuId::FirstTrack, MenuId::NextTrack].contains(&MenuId::from(previous));
        let up = if self.views == Views::Split && from_track {
            if self.split_setup == SplitSetup::Closed {
                self.keep_chosen_car();
                self.choose_for(Player::One);
                self.split_setup = SplitSetup::Open;
            }
            let name = self.settings.players[self.turns.chooser.index()].clone();
            self.option_mut(setup::SPLIT).label.text = name;
            self.set_state(setup::TEST, OptionState::Disabled);
            self.set_state(setup::SPLIT, OptionState::Selectable);
            setup::SPLIT
        } else {
            self.set_state(setup::TEST, OptionState::Selectable);
            self.set_state(setup::SPLIT, OptionState::Hidden);
            setup::TEST
        };
        // Default and Save lead up to it.
        for option in setup::UP_TO_SPLIT {
            self.option_mut(option).links.up = up as i16;
        }
        self.set_state(setup::BUDGET, OptionState::Disabled);
        self.set_state(setup::LEFT, OptionState::Disabled);
        self.set_state(setup::GRAPH, OptionState::Hidden);
        for option in setup::SLOTS {
            self.set_state(option, OptionState::Disabled);
        }
        self.slots_open = false;
        self.show_setup();
        self.show_slot_names();
        self.show_timer();
    }

    /// The value of a button's column.
    fn setup_value(&mut self, column: usize) -> &mut i32 {
        let settings = &mut self.setups[self.turns.chooser.index()][self.car];
        match column {
            0 => &mut settings.accelerate,
            1 => &mut settings.brakes,
            2 => &mut settings.grip,
            3 => &mut settings.handling,
            _ => &mut settings.speed,
        }
    }

    /// `AS_GERE_EDIT_BOX`: the value's box takes digits, starting from its text.
    fn type_value(&mut self) {
        let option = self.focus;
        let OptionKind::EditBox(edit) = &self.option(option).kind else {
            return;
        };
        let (text, length) = (edit.text.clone(), edit.length);
        let column = option - setup::VALUES;
        self.start_typing(Edit::new(
            option,
            Purpose::SetupValue(column),
            text.clone(),
            text,
            usize::try_from(length).unwrap_or(1),
            Filter::Digits,
        ));
    }

    /// `OP_PLAYER_1`, `OP_PLAYER_2`: the name's box starts empty.
    fn type_name(&mut self, player: usize) {
        let option = self.focus;
        let OptionKind::EditBox(edit) = &self.option(option).kind else {
            return;
        };
        let (before, length) = (edit.text.clone(), edit.length);
        self.start_typing(Edit::new(
            option,
            Purpose::PlayerName(player),
            String::new(),
            before,
            usize::try_from(length).unwrap_or(1),
            Filter::Text,
        ));
    }

    /// Typing kept: a value cut to the points left and to 0–100; a name unless empty or the other
    /// player's. Typing ended: kept or dropped.
    pub(crate) fn typed(&mut self, edit: &Edit, ending: Ending) {
        match edit.purpose {
            Purpose::SlotName(slot) => self.name_slot(slot, edit, ending),
            Purpose::ChampionshipName(slot) => self.name_championship(slot, edit, ending),
            Purpose::Volume => self.typed_volume(edit, ending),
            Purpose::LanPort => self.typed_port(edit, ending),
            Purpose::SetupValue(_) | Purpose::PlayerName(_) => {
                if ending == Ending::Kept {
                    self.keep(edit);
                }
            }
            Purpose::Message => {
                if ending == Ending::Kept {
                    self.keep_message(edit);
                }
            }
            Purpose::SessionName => self.typed_session(edit, ending),
            Purpose::TeamWord(row) => self.typed_word(row, edit, ending),
        }
    }

    fn keep(&mut self, edit: &Edit) {
        match edit.purpose {
            Purpose::SetupValue(column) => {
                let typed = edit::number(&edit.text);
                let others = self.setups[self.turns.chooser.index()][self.car].total()
                    - *self.setup_value(column);
                let budget = self.cheats.budget;
                let value = if others + typed > budget {
                    typed - (others + typed - budget)
                } else {
                    typed
                };
                *self.setup_value(column) = value.clamp(0, MOST_PER_VALUE);
                self.show_setup();
            }
            Purpose::PlayerName(player) => {
                let other = &self.settings.players[1 - player];
                if !edit.text.is_empty() && edit.text != *other {
                    self.settings.players[player].clone_from(&edit.text);
                }
                self.show_names();
            }
            Purpose::SlotName(_)
            | Purpose::ChampionshipName(_)
            | Purpose::Volume
            | Purpose::Message
            | Purpose::SessionName
            | Purpose::TeamWord(_)
            | Purpose::LanPort => {}
        }
    }

    /// `AS_GERE_UP`: +1, up to 100, while points are left.
    fn raise_value(&mut self) {
        let column = self.focus - setup::RAISE;
        if self.setups[self.turns.chooser.index()][self.car].total() < self.cheats.budget {
            let value = self.setup_value(column);
            *value = (*value + 1).min(MOST_PER_VALUE);
        }
        self.show_setup();
    }

    /// `AS_GERE_DOWN`: −1, down to 0.
    fn lower_value(&mut self) {
        let column = self.focus - setup::LOWER;
        let value = self.setup_value(column);
        *value = (*value - 1).max(0);
        self.show_setup();
    }

    /// The values, the budget and the points left as text.
    pub(crate) fn show_setup(&mut self) {
        let settings = self.setups[self.turns.chooser.index()][self.car];
        let values = [
            settings.accelerate,
            settings.brakes,
            settings.grip,
            settings.handling,
            settings.speed,
        ];
        let budget = self.cheats.budget;
        let left = budget - settings.total();
        let texts = values.into_iter().chain([budget, left]);
        for (option, value) in (setup::VALUES..).zip(texts) {
            if let OptionKind::EditBox(edit) = &mut self.option_mut(option).kind {
                edit.text = value.to_string();
            }
        }
    }

    /// The setup the graph shows.
    pub(crate) fn setup(&self) -> CarSettings {
        self.setups[self.turns.chooser.index()][self.car]
    }

    /// `INIT_MENU_OPTIONS` without a sound card's music or a second player.
    fn init_options(&mut self) {
        self.show_levels();
        for option in options::SELECTABLE {
            self.set_state(option, OptionState::Selectable);
        }
        self.init_sound_options();
        self.set_state(options::COVER, OptionState::Hidden);
        self.set_state(options::MORE, OptionState::Selectable);
        self.set_state(options::FEWER, OptionState::Selectable);
        self.set_state(options::OPPONENTS, OptionState::Disabled);
        self.set_state(options::GRAPHICS, OptionState::Selectable);
        self.show_opponents();
        self.show_names();
    }

    /// The name boxes show the names.
    pub(crate) fn show_names(&mut self) {
        for (option, name) in options::NAMES
            .into_iter()
            .zip(self.settings.players.clone())
        {
            if let OptionKind::EditBox(edit) = &mut self.option_mut(option).kind {
                edit.text = name;
            }
        }
    }

    /// `OP_DAMAGE_LEVEL`: the damage's next step.
    pub(crate) fn step_damage(&mut self) {
        let settings = &mut self.settings;
        settings.damage = next_damage(
            settings.damage,
            settings.difficulty,
            self.cheats.damage_floor,
        );
        self.show_levels();
    }

    /// One plate each for the difficulty and the damage.
    fn show_levels(&mut self) {
        let difficulty = difficulty_index(self.settings.difficulty);
        for (index, option) in options::DIFFICULTY.into_iter().enumerate() {
            self.set_state(
                option,
                if index == difficulty {
                    OptionState::Disabled
                } else {
                    OptionState::Hidden
                },
            );
        }
        let damage = match self.settings.damage {
            DamageMode::Off => 0,
            DamageMode::Global => 1,
            DamageMode::Local => 2,
        };
        for (index, option) in options::DAMAGE.into_iter().enumerate() {
            self.set_state(
                option,
                if index == damage {
                    OptionState::Disabled
                } else {
                    OptionState::Hidden
                },
            );
        }
    }

    fn show_opponents(&mut self) {
        self.option_mut(options::OPPONENTS).label.text = self.settings.opponents.to_string();
    }
}

/// A track's preview image.
pub(crate) fn track_preview(track: usize) -> i32 {
    tracks::PREVIEW_BASE + tracks::PREVIEW_STRIDE * track as i32
}

/// `OP_DIFFICULTY_LEVEL`: easy, normal, hard, and the damage each brings.
fn next_difficulty(difficulty: Difficulty) -> (Difficulty, DamageMode) {
    let next = match difficulty {
        Difficulty::Easy => Difficulty::Normal,
        Difficulty::Normal => Difficulty::Hard,
        Difficulty::Hard => Difficulty::Easy,
    };
    (next, next.default_damage())
}

/// `OP_DAMAGE_LEVEL`: off, global, sector; from sector it drops as far as the difficulty lets it:
/// easy to off, normal to global, hard nowhere; with `VALAY` to off.
fn next_damage(damage: DamageMode, difficulty: Difficulty, floor: DamageFloor) -> DamageMode {
    match (damage, difficulty, floor) {
        (DamageMode::Off, ..)
        | (DamageMode::Local, Difficulty::Normal, DamageFloor::Difficulty) => DamageMode::Global,
        (DamageMode::Global, ..)
        | (DamageMode::Local, Difficulty::Hard, DamageFloor::Difficulty) => DamageMode::Local,
        (DamageMode::Local, Difficulty::Easy, _) | (DamageMode::Local, _, DamageFloor::Off) => {
            DamageMode::Off
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stub returns 0 in the game: no screen runs it.
    #[test]
    fn stubs_run_nowhere() {
        let handled = SCREENS.iter().flat_map(|screen| screen.functions);
        for function in handled.chain(&OWN_FUNCTIONS) {
            assert!(!STUBS.contains(&function.id()), "{function:?}");
        }
    }

    /// *Port:* Ubi Online, selectable, asks for POD's page at Ubisoft, once.
    #[test]
    fn ubi_online_opens_the_game_page() {
        let Some(mut fe) = crate::navigation::tests::front_end() else {
            return;
        };
        assert_eq!(fe.option(main_menu::ONLINE).state, OptionState::Selectable);
        crate::navigation::tests::click(&mut fe, main_menu::ONLINE);
        assert_eq!(fe.take_link(), Some(UBI_ONLINE_PAGE));
        assert_eq!(fe.take_link(), None);
        assert_eq!(fe.menu_id(), MenuId::Main);
    }

    #[test]
    fn difficulty_cycles_with_its_damage() {
        assert_eq!(
            next_difficulty(Difficulty::Easy),
            (Difficulty::Normal, DamageMode::Global)
        );
        assert_eq!(
            next_difficulty(Difficulty::Hard),
            (Difficulty::Easy, DamageMode::Off)
        );
    }

    /// Locked, the track menu's mirror button is blank and off, ADD and Back lead to each other;
    /// the records screen lists every track once.
    #[test]
    fn locked_mirrored_tracks_are_not_offered() {
        let Some(mut fe) = crate::navigation::tests::front_end() else {
            return;
        };
        fe.settings.mirrors = crate::MirrorUnlocks::NONE;
        fe.enter(MenuId::Tracks);
        assert_eq!(fe.poly[MIRROR_VARIABLE], MIRROR_LOCKED);
        assert_eq!(fe.option(tracks::MIRROR).state, OptionState::Disabled);
        assert_eq!(fe.option(tracks::ADD).links.right, tracks::BACK as i16);
        assert_eq!(fe.option(tracks::BACK).links.left, tracks::ADD as i16);
        assert_eq!(fe.listed_tracks(), fe.catalog.tracks.len());

        fe.settings.mirrors = crate::MirrorUnlocks::NONE.with(fe.settings.difficulty);
        fe.enter(MenuId::Tracks);
        assert_eq!(fe.option(tracks::MIRROR).state, OptionState::Selectable);
        assert_eq!(fe.listed_tracks(), 2 * fe.catalog.tracks.len());
    }

    #[test]
    fn damage_drops_only_as_far_as_the_difficulty_allows() {
        use DamageMode::{Global, Local, Off};
        let cycle = |difficulty| {
            let mut damage = DamageMode::Off;
            (0..4)
                .map(|_| {
                    damage = next_damage(damage, difficulty, DamageFloor::Difficulty);
                    damage
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(cycle(Difficulty::Easy), [Global, Local, Off, Global]);
        assert_eq!(cycle(Difficulty::Normal), [Global, Local, Global, Local]);
        assert_eq!(cycle(Difficulty::Hard), [Global, Local, Local, Local]);
    }

    /// The first option in state 1 or 2 (checked, pressed) takes the focus.
    #[test]
    fn the_first_focus_may_be_checked() {
        assert_eq!(
            first_focus(
                MenuId::RaceMode,
                [
                    OptionState::Hidden,
                    OptionState::Checked,
                    OptionState::Selectable
                ]
                .into_iter()
            ),
            1
        );
        assert_eq!(
            first_focus(
                MenuId::RaceMode,
                [
                    OptionState::Disabled,
                    OptionState::Shown,
                    OptionState::Selectable
                ]
                .into_iter()
            ),
            2
        );
    }
}
