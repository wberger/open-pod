// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu loop's state: the current menu, the focus, input and activation.
//!
//! The menus are the file's, copied: handlers change states, pictures, texts and links in place, as
//! the game patches its loaded menus, and the changes last until the game ends.

use std::collections::HashMap;

use open_pod_formats::car::CarSettings;
use open_pod_formats::menu::{Frame, Menu, MenuFile, MenuOption, OptionKind};
use open_pod_hud::HudFonts;

use open_pod_physics::Gearbox;

use crate::choice::{Catalog, Outcome, Settings, Start};
use crate::edit::{Edit, EditKey, Ending};
use crate::focus::Animation;
use crate::ghost_menu::GhostMenu;
use crate::handlers::{Flow, Function, SELECTABLE};
use crate::help::Help;
use crate::results::{RaceResults, ResultTexts};
use crate::setups::SlotMode;
use crate::time_attack::GameMode;

/// The main menu: Escape there asks to quit.
pub(crate) const TOP_MENU: i32 = 0;
/// An edit box without a cursor.
const NO_CURSOR: i32 = -1;
/// Poly variables (Syroot's `PolyVarId`).
pub(crate) const POLY_VARIABLES: usize = 50;
/// A held button repeats after this long, then every [`REPEAT_MS`].
const FIRST_REPEAT_MS: i32 = 500;
const REPEAT_MS: i32 = 50;

/// What the player does in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Tab: the next option in list order.
    Next,
    /// Shift+Tab.
    Previous,
    /// Enter.
    Activate,
    /// Escape.
    Escape,
    /// F1: the help screen.
    Help,
}

/// What an update does with its keys and clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NextInput {
    Taken,
    /// Coming from a race, whose key (Escape) is still down this frame (raylib keeps it until
    /// the frame ends): not taken twice.
    Dropped,
}

/// A frame's input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuInput {
    /// Actions pressed, in order.
    pub actions: Vec<Action>,
    /// The activate key is held: repeating options repeat.
    pub activate_held: bool,
    /// A key of the menu's is down: Home, Backspace, Tab, the arrows, Enter, Escape, F1 or Space.
    /// The help screen shows while one is.
    pub menu_keys_held: bool,
    /// The pointer moved here, on the 640×480 screen.
    pub pointer: Option<(i32, i32)>,
    /// The left button went down.
    pub click: bool,
    /// Keys and characters for a box being typed into.
    pub keys: Vec<EditKey>,
    /// Milliseconds since the last frame.
    pub elapsed_ms: u32,
}

/// What drives the menu: the last kind of input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Device {
    Keyboard,
    Mouse,
}

/// The quits the pause asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quit {
    /// To the championship or Time Attack menu.
    Mode,
    /// To the main menu.
    MainMenu,
    /// The game.
    Game,
}

/// Enter or the mouse button, held down: the option shows pressed, and runs when it is let go.
#[derive(Clone, Copy, Debug)]
struct Press {
    device: Device,
    /// The mouse went down off the focused option: letting go there does nothing.
    outside: bool,
}

/// The pointer, the device last used and the held key's repeat.
pub(crate) struct InputState {
    pub(crate) device: Device,
    pub(crate) pointer: (i32, i32),
    /// Counts down to the next repeat.
    repeat_ms: i32,
    press: Option<Press>,
    /// The pointer has moved at least once: the glove shows.
    pub(crate) pointer_seen: bool,
    /// What the next update does with its keys and clicks.
    next_input: NextInput,
}

/// What the host is asked for, taken by it each frame.
#[derive(Default)]
pub(crate) struct Requests {
    /// The sound events of the options chosen since the last [`FrontEnd::take_sounds`].
    sounds: Vec<u16>,
    /// Cars whose setups were saved since the game last wrote them.
    pub(crate) saves: Vec<usize>,
    /// A film to show.
    pub(crate) showing: Option<crate::choice::Showing>,
    /// A web page to open (Ubi Online).
    pub(crate) link: Option<&'static str>,
}

/// The track menu's preview and its change.
#[derive(Default)]
pub(crate) struct TrackMenuPreview {
    pub(crate) preview: Option<crate::squeeze::Squeeze>,
    /// Time not yet stepped into it.
    pub(crate) ms: u32,
}

/// The front end.
pub struct FrontEnd {
    pub(crate) menus: Vec<Menu>,
    pub(crate) by_id: HashMap<i32, usize>,
    exit_menu: i32,
    pause_menu: i32,
    /// The menu Escape leaves the loop from: the main menu, or the pause menu during a race.
    pub(crate) top: i32,
    /// The menu shown before the pause.
    resume_to: usize,
    /// Which quit the pause's question is about.
    pub(crate) quitting: Quit,
    pub(crate) fonts: HudFonts,
    pub(crate) catalog: Catalog,
    /// The current menu, by place.
    pub(crate) current: usize,
    /// The focused option.
    pub(crate) focus: usize,
    /// The option focused before, for link 999.
    pub(crate) previous_focus: usize,
    /// The pointer, the device last used and the held key's repeat.
    pub(crate) input: InputState,
    /// What the host is asked for: sounds, saved setups, a film, a web page.
    pub(crate) requests: Requests,
    /// The track menu's preview and its change.
    pub(crate) track_menu: TrackMenuPreview,
    /// F1's screen.
    pub(crate) help: Help,
    /// The box being typed into: the menu waits for it.
    pub(crate) editing: Option<Edit>,
    /// What the setup screen's slots do, and whether Load opened them.
    pub(crate) slot_mode: SlotMode,
    pub(crate) slots_open: bool,
    /// The race running is a test drive: the setup screen follows it.
    pub(crate) test_driving: bool,
    /// The last race's result, for the results screen.
    pub(crate) results: Option<RaceResults>,
    pub(crate) result_texts: ResultTexts,
    /// The focus border's counters.
    pub(crate) animation: Animation,
    /// Time not yet stepped into the animation.
    pub(crate) animation_ms: u32,

    pub(crate) poly: [i32; POLY_VARIABLES],
    /// What the menus lead to.
    pub(crate) mode: GameMode,
    /// Time Attack's ghost options.
    pub(crate) ghosts: GhostMenu,
    /// The lap heading the ghost results' page 0, 1 to 3.
    pub(crate) ghost_results_lap: usize,
    /// The records screen (menu 35).
    pub(crate) records: crate::records_screen::RecordsScreen,
    /// The track menu's info lines.
    pub(crate) track_info: crate::track_info::TrackInfo,
    /// The chosen track's direction: mirrored by the track menu's button.
    pub(crate) direction: open_pod_formats::track::TrackDirection,
    pub(crate) settings: Settings,
    /// The volume the options' box stands for.
    pub(crate) chosen_volume: crate::sound_options::ChosenVolume,
    /// The chosen track, by its place in the catalog.
    pub(crate) track: usize,
    /// The first track of the page shown.
    pub(crate) page: usize,
    /// The checked track box.
    pub(crate) checked: Option<usize>,
    pub(crate) car: usize,
    pub(crate) gearbox: Gearbox,
    /// Two players taking turns in Time Attack.
    pub(crate) turns: crate::turns::Turns,
    /// Split screen: Multi Player's Split.
    pub(crate) views: open_pod_physics::Views,
    /// The championship.
    pub(crate) championship: crate::championship::Championship,
    /// Its saves.
    pub(crate) championship_files: crate::championship_files::ChampionshipFiles,
    /// The track menu's list of a custom championship.
    pub(crate) track_list: crate::track_list::TrackList,
    /// What the race modes draw with.
    pub(crate) random: open_pod_math::Rand,
    /// Each player's settings of each car, by player and slot: player 1's, player 2's, for the
    /// session.
    pub(crate) setups: [Vec<CarSettings>; crate::turns::PLAYERS],
    /// The controls screen.
    pub(crate) controls: crate::controls::ControlsScreen,
    /// The graphics options' screens.
    pub(crate) graphics: crate::graphics::GraphicsScreen,
    /// The car-swap screen.
    pub(crate) car_swap: crate::car_swap::CarSwap,
    /// The lobby (menu 51).
    pub(crate) lobby: crate::lobby::Lobby,
    /// The network: the transport chosen, this machine's role, the sessions heard.
    pub(crate) net: crate::sessions::Net,
    /// The setup screen's player in split screen.
    pub(crate) split_setup: crate::handlers::SplitSetup,
    /// The lobby's duel: no computer drivers.
    pub(crate) duel: crate::lobby::Duel,
    /// The typed codes and what they left.
    pub(crate) cheats: crate::menu_codes::MenuCheats,
    /// Left alone, the game shows itself.
    pub(crate) attract: crate::attract::Attract,
}

impl FrontEnd {
    /// The front end on the main menu.
    #[must_use]
    pub fn new(
        file: &MenuFile,
        fonts: HudFonts,
        catalog: Catalog,
        settings: Settings,
        start: Start,
    ) -> Self {
        let by_id = file
            .menus
            .iter()
            .enumerate()
            .map(|(place, menu)| (i32::from(menu.id), place))
            .collect();
        let setups: Vec<CarSettings> = catalog.cars.iter().map(|car| car.defaults).collect();
        let mut front_end = Self {
            menus: file.menus.clone(),
            by_id,
            exit_menu: file.exit_menu,
            pause_menu: file.pause_menu,
            top: TOP_MENU,
            resume_to: 0,
            quitting: Quit::MainMenu,
            fonts,
            catalog,
            current: 0,
            focus: 0,
            previous_focus: 0,
            input: InputState {
                device: Device::Keyboard,
                pointer: (0, 0),
                repeat_ms: 0,
                press: None,
                pointer_seen: false,
                next_input: NextInput::Taken,
            },
            requests: Requests::default(),
            track_menu: TrackMenuPreview::default(),
            help: Help::Closed,
            editing: None,
            slot_mode: SlotMode::Load,
            slots_open: false,
            test_driving: false,
            results: None,
            result_texts: ResultTexts::default(),
            animation: Animation::default(),
            animation_ms: 0,
            poly: [0; POLY_VARIABLES],
            mode: GameMode::SingleRace,
            ghosts: GhostMenu::default(),
            ghost_results_lap: 1,
            records: crate::records_screen::RecordsScreen::default(),
            track_info: crate::track_info::TrackInfo::default(),
            direction: open_pod_formats::track::TrackDirection::Forward,
            settings,
            chosen_volume: crate::sound_options::ChosenVolume::default(),
            track: start.track,
            page: 0,
            checked: None,
            car: start.car,
            gearbox: Gearbox::Automatic,
            turns: crate::turns::Turns::new(start.car),
            views: open_pod_physics::Views::Single,
            championship: crate::championship::Championship::default(),
            championship_files: crate::championship_files::ChampionshipFiles::default(),
            track_list: crate::track_list::TrackList::default(),
            random: open_pod_math::Rand::from_clock(),
            setups: [setups.clone(), setups],
            controls: crate::controls::ControlsScreen::default(),
            graphics: crate::graphics::GraphicsScreen::default(),
            car_swap: crate::car_swap::CarSwap::default(),
            lobby: crate::lobby::Lobby::default(),
            net: crate::sessions::Net::default(),
            duel: crate::lobby::Duel::Off,
            cheats: crate::menu_codes::MenuCheats::default(),
            split_setup: crate::handlers::SplitSetup::Closed,
            attract: crate::attract::Attract::default(),
        };
        crate::controls::install(&mut front_end);
        crate::graphics::install(&mut front_end);
        crate::multi_player::install(&mut front_end);
        crate::sessions::install(&mut front_end);
        crate::net_lobby::install(&mut front_end);
        front_end.enter(TOP_MENU);
        front_end
    }

    /// The id of the menu shown.
    #[must_use]
    pub fn menu_id(&self) -> i32 {
        i32::from(self.menus[self.current].id)
    }

    /// The results screen's texts (`DIC_MNU`'s `ENDRACE`).
    #[must_use]
    pub fn with_result_texts(mut self, texts: ResultTexts) -> Self {
        self.result_texts = texts;
        self
    }

    /// The race pauses: the pause menu opens and is the top menu until the race resumes or is given
    /// up.
    pub fn pause(&mut self) {
        self.input.press = None;
        self.input.next_input = NextInput::Dropped;
        self.resume_to = self.current;
        self.top = self.pause_menu;
        let pause = self.pause_menu;
        self.enter(pause);
    }

    /// Back to the race.
    pub(crate) fn resume(&mut self) -> Outcome {
        self.top = TOP_MENU;
        self.current = self.resume_to;
        Outcome::Resume
    }

    /// The pause is on.
    pub(crate) fn paused(&self) -> bool {
        self.top != TOP_MENU
    }

    /// The race given up, for a menu: the main menu (`BACK_TO_MAIN_MENU`, mode 3) or Time
    /// Attack's (mode 7).
    pub(crate) fn end_race(&mut self, menu: i32) -> Outcome {
        self.test_driving = false;
        self.top = TOP_MENU;
        self.enter(menu);
        Outcome::EndRace
    }

    /// Back from a race: a finished race shows its results (menu 4); a race given up stays on the
    /// menu its quit entered (modes 3 and 7).
    pub fn after_race(&mut self, results: Option<RaceResults>) {
        self.input.press = None;
        self.input.next_input = NextInput::Dropped;
        // A test drive goes back to the setup screen.
        if std::mem::take(&mut self.test_driving) {
            self.enter(crate::handlers::SETUP);
            return;
        }
        self.forget_track_records();
        // A championship's lobby waits for its end.
        if self.mode != GameMode::Championship {
            self.race_over();
        }
        if let Some(results) = results {
            self.results = Some(results);
            if self.mode == GameMode::Championship {
                self.championship_results();
                return;
            }
            let menu = self.results_menu().unwrap_or(crate::handlers::RESULTS);
            self.enter(menu);
        }
    }

    /// Back from the demo race: the main menu, its idle time anew.
    pub fn after_demo(&mut self) {
        self.input.press = None;
        self.input.next_input = NextInput::Dropped;
        self.enter(TOP_MENU);
        self.attract.back();
    }

    /// The results' texts.
    #[must_use]
    pub fn result_texts(&self) -> &ResultTexts {
        &self.result_texts
    }

    /// The tracks and cars.
    #[must_use]
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The menu fonts.
    #[must_use]
    pub fn fonts(&self) -> &HudFonts {
        &self.fonts
    }

    /// The options screen's settings.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The race camera the player left a race with, kept for the next.
    pub fn set_camera(&mut self, camera: open_pod_physics::CameraMode) {
        self.settings.camera = camera;
    }

    /// The split screen's cameras the last race ended with, kept for the next.
    pub fn set_split_cameras(&mut self, cameras: [open_pod_physics::CameraMode; 2]) {
        self.settings.split_cameras = cameras;
    }

    /// The sound events of the options chosen since the last call (`FIX.MEG` events).
    pub fn take_sounds(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.requests.sounds)
    }

    /// The web page wanted, once: the game opens it in the browser.
    pub fn take_link(&mut self) -> Option<&'static str> {
        self.requests.link.take()
    }

    /// The film wanted, once.
    pub fn take_showing(&mut self) -> Option<crate::choice::Showing> {
        self.requests.showing.take()
    }

    /// Runs a frame of input.
    pub fn update(&mut self, input: &MenuInput) -> Option<Outcome> {
        self.animation_ms += input.elapsed_ms;
        self.step_lobby(input.elapsed_ms);
        self.step_track_menu_preview(input.elapsed_ms);
        if let Some(outcome) = self.step_timer(input.elapsed_ms) {
            return Some(outcome);
        }
        if let Some(outcome) = self.step_attract(input) {
            return Some(outcome);
        }
        if std::mem::replace(&mut self.input.next_input, NextInput::Taken) == NextInput::Dropped {
            return None;
        }
        // The help screen waits for the keys to be let go, taking nothing.
        if self.help == Help::Shown {
            if !input.menu_keys_held {
                self.help = Help::Closed;
            }
            return None;
        }
        // An action waits for its source, which the game hands in: Escape gives up.
        if self.capturing() {
            if input.actions.contains(&Action::Escape) {
                self.cancel_capture();
            }
            return None;
        }
        if let Some(pointer) = input.pointer {
            self.input.device = Device::Mouse;
            self.input.pointer = pointer;
            self.input.pointer_seen = true;
            self.hover();
        }
        self.type_codes(&input.keys);
        if self.editing.is_some() {
            self.type_into(input);
            return None;
        }
        if !input.actions.is_empty() {
            self.input.device = Device::Keyboard;
        }
        for &action in &input.actions {
            let outcome = match action {
                Action::Up | Action::Down | Action::Left | Action::Right => {
                    self.step(action);
                    None
                }
                Action::Next => {
                    self.tab(1);
                    None
                }
                Action::Previous => {
                    self.tab(-1);
                    None
                }
                Action::Activate => {
                    self.press(Device::Keyboard);
                    None
                }
                Action::Escape => self.escape(),
                Action::Help => {
                    self.open_help();
                    // The screen takes over: the frame's other keys are lost.
                    if self.help == Help::Shown {
                        return None;
                    }
                    None
                }
            };
            if outcome.is_some() {
                return outcome;
            }
        }
        if input.click {
            self.press(Device::Mouse);
        }

        // Held, a repeating option runs again after 500 ms, then every 50; let go, the option runs.
        let press = self.input.press?;
        if input.activate_held {
            self.input.repeat_ms -= input.elapsed_ms as i32;
            if self.option(self.focus).repeats && self.input.repeat_ms < 0 {
                self.input.repeat_ms = REPEAT_MS;
                if self.may_run(press) {
                    return self.activate();
                }
            }
            return None;
        }
        self.input.press = None;
        if self.may_run(press) {
            return self.activate();
        }
        None
    }

    /// Keys go to the box; Enter or a click keeps the text, Escape drops it.
    fn type_into(&mut self, input: &MenuInput) {
        let Some(edit) = &mut self.editing else {
            return;
        };
        let mut ending = None;
        for &key in &input.keys {
            ending = edit.key(key);
            if ending.is_some() {
                break;
            }
        }
        if input.click {
            ending = Some(Ending::Kept);
        }
        let (option, text, cursor) = (edit.option, edit.text.clone(), edit.cursor);
        match ending {
            None => {
                if let OptionKind::EditBox(box_text) = &mut self.option_mut(option).kind {
                    box_text.text = text;
                    box_text.cursor = cursor as i32;
                }
            }
            Some(ending) => {
                let edit = self.editing.take().expect("editing");
                if let OptionKind::EditBox(box_text) = &mut self.option_mut(option).kind {
                    box_text.text.clone_from(&edit.before);
                    box_text.cursor = NO_CURSOR;
                }
                self.input.press = None;
                self.typed(&edit, ending);
            }
        }
    }

    /// Opens a box for typing.
    pub(crate) fn start_typing(&mut self, edit: Edit) {
        if let OptionKind::EditBox(box_text) = &mut self.option_mut(edit.option).kind {
            box_text.text.clone_from(&edit.text);
            box_text.cursor = 0;
        }
        self.editing = Some(edit);
    }

    /// Enter or the button goes down on the focused option.
    fn press(&mut self, device: Device) {
        let outside = device == Device::Mouse && !self.inside(&self.option(self.focus).frame);
        self.input.press = Some(Press { device, outside });
        self.input.repeat_ms = FIRST_REPEAT_MS;
    }

    /// A press may run the option: from the keyboard always, with the mouse if it went down
    /// on the option and the pointer is still there.
    fn may_run(&self, press: Press) -> bool {
        match press.device {
            Device::Keyboard => true,
            Device::Mouse => !press.outside && self.inside(&self.option(self.focus).frame),
        }
    }

    /// Opens a menu: its init function runs, then the focus goes to its first option. Menus the
    /// port has not taken over stay closed.
    pub(crate) fn enter(&mut self, id: i32) {
        let Some(&place) = self.by_id.get(&id) else {
            return;
        };
        if !crate::handlers::ported_menu(id) {
            return;
        }
        self.current = place;
        if let Some(init) = self.menus[place].init {
            self.run(Function(init));
        }
        // The release's own states over the init's.
        let options = &mut self.menus[place].options;
        for patch in self.catalog.features.patches_of(id) {
            options[patch.option].state = patch.state.value();
        }
        let states = self.menus[place].options.iter().map(|option| option.state);
        self.focus = crate::handlers::first_focus(id, states);
        // A list being made starts on Back.
        if id == crate::handlers::TRACKS && self.listing() {
            self.focus = crate::handlers::tracks::BACK;
        }
        // Link 999 leads back to the first focus until it moves.
        self.previous_focus = self.focus;
    }

    /// Back to the menu the current one was opened from (`MENU_PREC`).
    pub(crate) fn back(&mut self) {
        let previous = self.menus[self.current].previous;
        self.enter(previous);
    }

    pub(crate) fn option(&self, index: usize) -> &MenuOption {
        &self.menus[self.current].options[index]
    }

    pub(crate) fn option_mut(&mut self, index: usize) -> &mut MenuOption {
        &mut self.menus[self.current].options[index]
    }

    /// Testing: opens a menu at once, as if chosen.
    pub fn open(&mut self, menu: i32) {
        self.enter(menu);
    }

    /// A menu the port adds.
    pub(crate) fn add_menu(&mut self, menu: Menu) {
        self.by_id.insert(i32::from(menu.id), self.menus.len());
        self.menus.push(menu);
    }

    /// A menu by id; it exists in every shipped file.
    pub(crate) fn menu_mut(&mut self, id: i32) -> &mut Menu {
        let place = self.by_id[&id];
        &mut self.menus[place]
    }

    /// The pointer is strictly inside a frame.
    pub(crate) fn inside(&self, frame: &Frame) -> bool {
        let (x, y) = self.input.pointer;
        frame.left < x && x < frame.right && frame.top < y && y < frame.bottom
    }

    /// The option has the focus, is held down and, with the mouse, has the pointer on it.
    pub(crate) fn lit(&self, index: usize) -> bool {
        index == self.focus
            && self.input.press.is_some()
            && (self.input.device == Device::Keyboard || self.inside(&self.option(index).frame))
    }

    /// The first option under the pointer that can be chosen takes the focus.
    fn hover(&mut self) {
        let options = &self.menus[self.current].options;
        if let Some(at) = options
            .iter()
            .position(|option| option.state >= SELECTABLE && self.inside(&option.frame))
        {
            self.focus_on(at);
        }
    }

    /// Runs the focused option: its function, then, for a menu button, its menu.
    pub(crate) fn activate(&mut self) -> Option<Outcome> {
        let option = self.option(self.focus);
        if option.state <= 0 {
            return None;
        }
        let sound = u16::try_from(option.activate_sound).ok();
        let function = match &option.kind {
            // The value's function, as the draw sets it.
            OptionKind::Poly(poly) => {
                let value = self.poly[poly_variable(poly.variable)];
                poly.values
                    .iter()
                    .find(|v| v.value == value)
                    .map_or(option.activate, |v| v.function)
            }
            _ => option.activate,
        };
        let target = match option.kind {
            OptionKind::SubMenu { menu } | OptionKind::SubMenuImage { menu, .. } => Some(menu),
            _ => None,
        };
        // Its sound first, non-positional; −1 for none.
        self.requests.sounds.extend(sound);
        if !crate::handlers::ported_function(function) {
            return None;
        }

        match self.run(Function(function)) {
            Flow::Outcome(outcome) => Some(outcome),
            Flow::Handled => None,
            Flow::Continue => {
                if let Some(menu) = target.filter(|&menu| crate::handlers::ported_menu(menu)) {
                    if menu != self.top {
                        let current = self.menu_id();
                        self.menu_mut(menu).previous = current;
                    }
                    self.enter(menu);
                }
                None
            }
        }
    }

    /// Escape: from the main menu the exit question, elsewhere back. Escape: from the main menu the
    /// exit question, from the pause back to the race, elsewhere back.
    fn escape(&mut self) -> Option<Outcome> {
        // Escape goes back as MENU_PREC does, which first closes Load's slots.
        if self.slots_open {
            self.close_slots();
            return None;
        }
        // The car swap keeps its lists either way *(the game's Escape leaves them unsaved)*.
        if self.menu_id() == crate::car_swap::CAR_SWAP {
            self.leave_car_swap();
            return None;
        }
        if self.menu_id() != self.top {
            self.back();
            return None;
        }
        if self.paused() {
            return Some(self.resume());
        }
        let exit = self.exit_menu;
        self.menu_mut(exit).previous = TOP_MENU;
        self.enter(exit);
        None
    }
}

/// A poly variable's slot; out-of-range ids share the last.
pub(crate) fn poly_variable(id: i32) -> usize {
    usize::try_from(id).map_or(0, |id| id.min(POLY_VARIABLES - 1))
}
