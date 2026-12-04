// SPDX-License-Identifier: GPL-3.0-or-later
//! F1's help screen: `61.IMG`'s one picture, the keys, over the whole screen. It shows while a menu
//! key stays down, F1 among them, and goes once they are all up: held, not toggled.

use crate::front_end::FrontEnd;
use open_pod_frame::{MenuFrame, SpriteDraw, SpriteMirror};

/// The screen file holding the picture, and the picture.
const HELP_SCREEN: i32 = 61;
const HELP_PICTURE: i32 = 299;
/// The menu without help.
const NO_HELP_MENU: i32 = 51;

/// Whether the help screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Help {
    #[default]
    Closed,
    Shown,
}

impl FrontEnd {
    /// F1 pressed.
    pub(crate) fn open_help(&mut self) {
        if self.menu_id() != NO_HELP_MENU {
            self.help = Help::Shown;
        }
    }
}

/// The help screen's frame.
pub(crate) fn help_frame() -> MenuFrame {
    MenuFrame {
        menu: HELP_SCREEN,
        sprites: vec![SpriteDraw {
            id: HELP_PICTURE,
            x: 0,
            y: 0,
            mirror: SpriteMirror::None,
            part: None,
            size: None,
        }],
        ..MenuFrame::default()
    }
}
