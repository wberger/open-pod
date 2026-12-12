// SPDX-License-Identifier: GPL-3.0-or-later
//! The controls screen: menu 13 reworked. Options' Controls opens it at once; menu 11's device
//! choice is left out, its Player 1 / Player 2 pictures switch the player shown.
//!
//! ```text
//!  Accelerate … Turn right (0–3, 11, 12) ──▶ waits: `?` in its row until the game hands
//!                                             in a source (capture); Escape gives up,
//!                                             the race's keys, pad Back and Start refused
//!  rows 13–18: each action's source        picture: pad (8) or keyboard (10)
//!  Player (19, added) ──▶ the other player
//!  BACK (6), Escape: changes dropped     OK (7): kept, for the game to save
//! ```

use open_pod_formats::Edition;
use open_pod_formats::menu::{Align, Frame, Label, Links, MenuOption, OptionKind};
use open_pod_input::{Action, Bindings, Player, Source};

use crate::control_texts::ControlTexts;
use crate::front_end::FrontEnd;
use crate::handlers::{Flow, HIDDEN, OPTIONS, SELECTABLE, SHOWN};

/// The controls screen.
pub(crate) const CONTROLS: i32 = 13;
/// The options menu's Controls button, which opened menu 11.
const OPTIONS_CONTROLS: usize = 5;

/// The menu whose screen file holds the player pictures.
pub const PLAYER_PICTURE_MENU: i32 = 11;
/// Its player pictures (file id) as sprite ids clear of every screen's and preview's.
pub const PLAYER_PICTURES: [(i32, i32); 4] = [
    (PLAYER_1, PICTURES_BASE + PLAYER_1),
    (PLAYER_1_BRIGHT, PICTURES_BASE + PLAYER_1_BRIGHT),
    (PLAYER_2, PICTURES_BASE + PLAYER_2),
    (PLAYER_2_BRIGHT, PICTURES_BASE + PLAYER_2_BRIGHT),
];
const PICTURES_BASE: i32 = 0x1000;
/// Menu 11's checkbox pictures: dim, and bright as checked.
const PLAYER_1: i32 = 72;
const PLAYER_1_BRIGHT: i32 = 31;
const PLAYER_2: i32 = 73;
const PLAYER_2_BRIGHT: i32 = 32;

const OC_PLAYER: u16 = 229;
const INIT_CONFIG_CONTROLE: u16 = 230;
const CC_BACK_PLAYER2: u16 = 231;
const CC_BACK_OPTIONS: u16 = 232;
const CC_ACCELERATE: u16 = 236;
const CC_BRAKE: u16 = 237;
const CC_GEAR_UP: u16 = 238;
const CC_GEAR_DOWN: u16 = 239;
const CC_TURN_LEFT: u16 = 240;
const CC_TURN_RIGHT: u16 = 241;

/// The functions run here.
pub(crate) const FUNCTIONS: [u16; 10] = [
    OC_PLAYER,
    INIT_CONFIG_CONTROLE,
    CC_BACK_PLAYER2,
    CC_BACK_OPTIONS,
    CC_ACCELERATE,
    CC_BRAKE,
    CC_GEAR_UP,
    CC_GEAR_DOWN,
    CC_TURN_LEFT,
    CC_TURN_RIGHT,
];

/// Menu 13's options.
mod options {
    /// The action buttons, in `Action::ALL`'s order: the keyboard's Turn left / right
    /// (11, 12) in the joysticks' ports' place.
    pub(super) const ACTIONS: [usize; 6] = [0, 1, 2, 3, 11, 12];
    /// Joy 1, Joy 2.
    pub(super) const PORTS: [usize; 2] = [4, 5];
    pub(super) const BACK: usize = 6;
    pub(super) const PAD_PICTURE: usize = 8;
    pub(super) const WHEEL_PICTURE: usize = 9;
    pub(super) const KEYBOARD_PICTURE: usize = 10;
    /// Each action's source, in the actions' order.
    pub(super) const ROWS: [usize; 6] = [13, 14, 15, 16, 17, 18];
    /// Added: the player shown.
    pub(super) const PLAYER: usize = 19;
}

/// Where the player button stands: menu 11's picture size, below Turn right.
const PLAYER_FRAME: Frame = Frame {
    top: 407,
    bottom: 454,
    left: 112,
    right: 231,
};
/// A row waiting for its source.
const WAITING: &str = "?";

/// The screen's state: the bindings being changed and whose.
#[derive(Clone, Debug)]
pub(crate) struct ControlsScreen {
    /// The bindings in use.
    pub(crate) bindings: Bindings,
    /// Changed on the screen, kept by OK.
    editing: Bindings,
    player: Player,
    /// The action waiting for its source.
    capturing: Option<Action>,
    /// Kept by OK, for the game to save.
    kept: Option<Bindings>,
    /// The rows' words.
    texts: ControlTexts,
}

impl Default for ControlsScreen {
    fn default() -> Self {
        Self {
            bindings: Bindings::default(),
            editing: Bindings::default(),
            player: Player::One,
            capturing: None,
            kept: None,
            texts: ControlTexts::default(),
        }
    }
}

/// Options' Controls opens menu 13, which gets the player button.
pub(crate) fn install(front_end: &mut FrontEnd) {
    if let OptionKind::SubMenuImage { menu, .. } =
        &mut front_end.menu_mut(OPTIONS).options[OPTIONS_CONTROLS].kind
    {
        *menu = CONTROLS;
    }
    let screen = front_end.menu_mut(CONTROLS);
    let activate_sound = screen.options[options::ACTIONS[0]].activate_sound;
    screen.options.push(MenuOption {
        frame: PLAYER_FRAME,
        label: Label {
            text: String::new(),
            align: Align::Left,
            size: 0,
            font: 0,
        },
        activate_sound,
        links: Links {
            up: options::ACTIONS[5] as i16,
            down: options::ACTIONS[0] as i16,
            left: options::PLAYER as i16,
            right: options::BACK as i16,
        },
        activate: OC_PLAYER,
        repeats: false,
        state: SELECTABLE,
        kind: OptionKind::Image {
            images: player_images(Player::One),
        },
    });
}

/// The player button's pictures: bright, pressed dim.
const fn player_images(player: Player) -> [i32; 3] {
    let (dim, bright) = match player {
        Player::One => (PLAYER_1, PLAYER_1_BRIGHT),
        Player::Two => (PLAYER_2, PLAYER_2_BRIGHT),
    };
    [
        PICTURES_BASE + bright,
        PICTURES_BASE + bright,
        PICTURES_BASE + dim,
    ]
}

/// The action an action button's function binds.
const fn action(function: u16) -> Option<Action> {
    Some(match function {
        CC_ACCELERATE => Action::Accelerate,
        CC_BRAKE => Action::Brake,
        CC_GEAR_UP => Action::GearUp,
        CC_GEAR_DOWN => Action::GearDown,
        CC_TURN_LEFT => Action::TurnLeft,
        CC_TURN_RIGHT => Action::TurnRight,
        _ => return None,
    })
}

impl FrontEnd {
    /// The bindings the screen starts from.
    #[must_use]
    pub fn with_bindings(mut self, bindings: Bindings) -> Self {
        self.controls.bindings = bindings;
        self
    }

    /// The rows' words in the game's language.
    #[must_use]
    pub fn with_control_texts(mut self, texts: ControlTexts) -> Self {
        self.controls.texts = texts;
        self
    }

    /// An action waits for its source: the game looks for the next key, button or stick
    /// push and hands it to [`Self::capture`].
    #[must_use]
    pub fn capturing(&self) -> bool {
        self.controls.capturing.is_some()
    }

    /// The source for the waiting action; it leaves any other action, either player's. The
    /// race's own keys and a pad's Back and Start are refused: the action waits on.
    pub fn capture(&mut self, source: Source) {
        if source.is_reserved() {
            return;
        }
        let screen = &mut self.controls;
        if let Some(action) = screen.capturing.take() {
            screen.editing.bind(screen.player, action, source);
        }
        self.show_controls();
    }

    /// Escape while waiting: nothing bound.
    pub(crate) fn cancel_capture(&mut self) {
        self.controls.capturing = None;
        self.show_controls();
    }

    /// The bindings OK kept, once: the game saves them.
    pub fn take_bindings(&mut self) -> Option<Bindings> {
        self.controls.kept.take()
    }

    pub(crate) fn run_controls(&mut self, function: u16) -> Option<Flow> {
        if let Some(action) = action(function) {
            self.controls.capturing = Some(action);
            self.show_controls();
            return Some(Flow::Handled);
        }
        match function {
            INIT_CONFIG_CONTROLE => self.init_controls(),
            OC_PLAYER => {
                self.controls.player = match self.controls.player {
                    Player::One => Player::Two,
                    Player::Two => Player::One,
                };
                self.show_controls();
            }
            CC_BACK_OPTIONS => {
                let screen = &mut self.controls;
                screen.bindings = screen.editing.clone();
                screen.kept = Some(screen.bindings.clone());
                self.back();
            }
            CC_BACK_PLAYER2 => self.back(),
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// The screen opens on player 1's bindings in use; the ports' buttons give way to the
    /// turns', the rows and pictures only show.
    fn init_controls(&mut self) {
        let screen = &mut self.controls;
        screen.editing = screen.bindings.clone();
        screen.player = Player::One;
        screen.capturing = None;
        for option in options::PORTS {
            self.set_state(option, HIDDEN);
        }
        for option in options::ACTIONS {
            self.set_state(option, SELECTABLE);
        }
        for option in options::ROWS {
            self.set_state(option, SHOWN);
        }
        match self.catalog.edition {
            // No player 2.
            Edition::Oem => self.set_state(options::PLAYER, HIDDEN),
            // Around: Accelerate up to the player button, Back left to it.
            Edition::Retail => {
                self.option_mut(options::ACTIONS[0]).links.up = options::PLAYER as i16;
                self.option_mut(options::ACTIONS[5]).links.down = options::PLAYER as i16;
                self.option_mut(options::BACK).links.left = options::PLAYER as i16;
            }
        }
        self.show_controls();
    }

    /// The rows, the player button and the device's picture as the bindings stand.
    fn show_controls(&mut self) {
        let screen = &self.controls;
        let player = screen.player;
        let rows: Vec<String> = Action::ALL
            .iter()
            .map(|&action| {
                if screen.capturing == Some(action) {
                    WAITING.to_owned()
                } else {
                    screen.editing.source(player, action).map_or_else(
                        || screen.texts.unbound().to_owned(),
                        |source| screen.texts.name(source),
                    )
                }
            })
            .collect();
        let pad = Action::ALL.iter().any(|&action| {
            matches!(
                screen.editing.source(player, action),
                Some(Source::PadButton { .. } | Source::PadAxis { .. })
            )
        });

        for (option, text) in options::ROWS.into_iter().zip(rows) {
            self.option_mut(option).label.text = text;
        }
        self.option_mut(options::PLAYER).kind = OptionKind::Image {
            images: player_images(player),
        };
        let (shown, hidden) = if pad {
            (options::PAD_PICTURE, options::KEYBOARD_PICTURE)
        } else {
            (options::KEYBOARD_PICTURE, options::PAD_PICTURE)
        };
        self.set_state(shown, SHOWN);
        self.set_state(hidden, HIDDEN);
        self.set_state(options::WHEEL_PICTURE, HIDDEN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OEM has no player 2: no player button.
    #[test]
    fn oem_controls_have_one_player() {
        let Some(mut fe) = crate::navigation::tests::oem_front_end() else {
            return;
        };
        fe.enter(CONTROLS);
        assert_eq!(fe.option(options::PLAYER).state, HIDDEN);
        assert_eq!(
            crate::navigation::tests::unreached(&mut fe),
            [] as [usize; 0]
        );
    }
}
