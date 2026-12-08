// SPDX-License-Identifier: GPL-3.0-or-later
//! Multi Player's connection screen (menu 53): split screen, the LAN and its port, the internet.
//! *Port:* on the graphics screen's bare plate, titled, without LINK, MODEM and GAME SERVICE;
//! SPLIT, NETWORK, INTERNET centred (see [`layout`]).
//!
//! ```text
//! main ─ Multi Player ─ 53: Split ──── OK ─▶ 51 lobby ─ Continue ─▶ cars ─▶ race / championship
//!                           Network [port] ─┬ OK ─▶ 54 sessions ─▶ 51 (host or client)
//!                           Internet ───────┘
//! ```

use open_pod_formats::menu::OptionKind;
use open_pod_physics::Views;

use crate::edit::{self, Edit, Ending, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::handlers::{CHOIX_1_JOUEUR, DISABLED, Flow, HIDDEN, SELECTABLE};
use crate::sessions::Transport;
use open_pod_frame::{SpriteDraw, TextDraw};

/// The connection screen.
pub(crate) const CONNECTION: i32 = 53;
/// The LAN ports one may type: unprivileged, with a next for the host.
pub(crate) const LAN_PORTS: std::ops::RangeInclusive<u16> = 1024..=65534;
/// The port box's digits (the original's holds 4).
const PORT_DIGITS: i32 = 5;

const MJ_SPLIT_ONOFF: u16 = 123;
const MJ_NETWORK_ONOFF: u16 = 125;
const MJ_INTERNET_ONOFF: u16 = 126;
const MJ_CHANGE_SOCKET_NUMBER: u16 = 133;
const INIT_MENU_53: u16 = 136;
const MJ_SORTIE_CHOIX_MODE_CONNEXION: u16 = 137;
const MJ_VALIDE_MODECONNEXION: u16 = 140;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 7] = [
    MJ_SPLIT_ONOFF,
    MJ_NETWORK_ONOFF,
    MJ_INTERNET_ONOFF,
    MJ_CHANGE_SOCKET_NUMBER,
    INIT_MENU_53,
    MJ_SORTIE_CHOIX_MODE_CONNEXION,
    MJ_VALIDE_MODECONNEXION,
];

/// The connections' poly variables: split, link, modem, network, internet.
const CONNECTION_VARIABLES: std::ops::Range<usize> = 28..33;
const SPLIT_VARIABLE: usize = 28;
const NETWORK_VARIABLE: usize = 31;
const INTERNET_VARIABLE: usize = 32;
const ON: i32 = 1;

/// The screen's options (option `k` at +0x54 + 4k).
mod options {
    /// OK: selectable once a connection is chosen.
    pub(super) const OK: usize = 27;
    /// The LAN's port (the original's IPX socket number box).
    pub(super) const PORT: usize = 14;
    /// *Port:* LINK, MODEM, the link's ports, the calls, the numbers, the addresses, the phone
    /// book, the covers and GAME SERVICE (Gold's only); the original disables some and hides the
    /// rest.
    pub(super) const HIDDEN: [std::ops::RangeInclusive<usize>; 3] = [1..=2, 6..=13, 15..=44];
    /// SPLIT, NETWORK, INTERNET, from the top.
    pub(super) const BUTTONS: [usize; 3] = [0, 3, 4];
    /// CANCEL.
    pub(super) const CANCEL: usize = 5;
}

/// *Port:* the screen's own background has every connection painted on, the inert ones too;
/// it is drawn on the graphics screen's bare plate instead, with the buttons' own pictures,
/// the controls screen's BACK and OK, and Options' volume box as the port's field.
mod layout {
    use open_pod_formats::menu::Frame;

    use crate::graphics::Slices;
    use open_pod_frame::{Part, SpriteDraw};

    /// SPLIT, NETWORK, INTERNET: their pictures' size, a step apart, centred on the screen.
    const BUTTON: (i32, i32) = (100, 33);
    const STEP: i32 = 50;
    /// As OK's right inset.
    const LEFT: i32 = crate::graphics::OK_INSET;
    const MIDDLE: i32 = 240;
    /// The three buttons' height, from SPLIT's top to INTERNET's bottom.
    const HEIGHT: i32 = BUTTON.1 + 2 * STEP;

    /// The `k`th button's frame, from the top.
    pub(super) const fn button(k: i32) -> Frame {
        let top = MIDDLE - HEIGHT / 2 + k * STEP;
        Frame {
            top,
            bottom: top + BUTTON.1,
            left: LEFT,
            right: LEFT + BUTTON.0,
        }
    }

    /// Options' volume box (a text entry field) on its screen, frame included; its middle
    /// stretched to hold the port's 5 digits.
    const FIELD: Slices = Slices {
        part: Part {
            x: 293,
            y: 146,
            width: 83,
            height: 40,
        },
        end: 12,
        strip: 40,
    };
    /// The field beside NETWORK, centred on its row.
    const FIELD_FRAME: Frame = {
        let network = button(1);
        let top = i32::midpoint(network.top, network.bottom) - FIELD.part.height / 2;
        Frame {
            top,
            bottom: top + FIELD.part.height,
            left: network.right + 10,
            right: network.right + 120,
        }
    };
    /// The port's text inside the field, as the volume's is inside its box.
    pub(super) const PORT: Frame = Frame {
        top: FIELD_FRAME.top + 6,
        bottom: FIELD_FRAME.bottom - 5,
        left: FIELD_FRAME.left + 4,
        right: FIELD_FRAME.right - 7,
    };

    /// The port's field.
    pub(super) fn field() -> [SpriteDraw; 3] {
        crate::graphics::sliced(crate::graphics::OPTIONS_PICTURE, &FIELD, &FIELD_FRAME)
    }
}

/// Lays the screen out on the bare plate (see [`layout`]).
pub(crate) fn install(front_end: &mut FrontEnd) {
    use crate::graphics::{BACK_FRAME, BORROWED_BACK, BORROWED_OK, OK_FRAME, PLATE};
    let menu = front_end.menu_mut(CONNECTION);
    menu.background = PLATE;
    for (k, option) in (0..).zip(options::BUTTONS) {
        menu.options[option].frame = layout::button(k);
    }
    let port = &mut menu.options[options::PORT];
    port.frame = layout::PORT;
    if let OptionKind::EditBox(edit) = &mut port.kind {
        edit.length = PORT_DIGITS;
    }
    for (option, frame, [shown, pressed]) in [
        (options::CANCEL, BACK_FRAME, BORROWED_BACK),
        (options::OK, OK_FRAME, BORROWED_OK),
    ] {
        menu.options[option].frame = frame;
        menu.options[option].kind = OptionKind::Image {
            images: [shown, shown, pressed],
        };
    }
}

/// The focus border of BACK and OK, as on the graphics screen.
pub(crate) fn border(menu: i32, option: usize) -> Option<crate::focus::Border> {
    (menu == CONNECTION && [options::CANCEL, options::OK].contains(&option)).then(|| {
        crate::focus::Border::new(crate::focus::Style::Pulse, crate::graphics::BACK_OK_BORDER)
    })
}

impl FrontEnd {
    pub(crate) fn run_multi_player(&mut self, function: u16) -> Option<Flow> {
        match function {
            INIT_MENU_53 => self.init_connection(),
            MJ_SPLIT_ONOFF => self.toggle_split(),
            MJ_NETWORK_ONOFF => self.toggle_transport(Transport::Lan),
            MJ_INTERNET_ONOFF => self.toggle_transport(Transport::Internet),
            MJ_CHANGE_SOCKET_NUMBER => self.type_port(),
            MJ_SORTIE_CHOIX_MODE_CONNEXION => self.back(),
            MJ_VALIDE_MODECONNEXION => self.connect(),
            // One Player: one human; its menu opens as usual.
            CHOIX_1_JOUEUR => {
                self.views = Views::Single;
                self.duel = crate::lobby::Duel::Off;
                return Some(Flow::Continue);
            }
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// `INIT_MENU_53`: one human, no connection, OK off.
    fn init_connection(&mut self) {
        self.views = Views::Single;
        self.net.transport = Transport::None;
        for variable in CONNECTION_VARIABLES {
            self.poly[variable] = 0;
        }
        let count = self.menu_mut(CONNECTION).options.len();
        for option in options::HIDDEN.into_iter().flatten().filter(|&k| k < count) {
            self.set_state(option, HIDDEN);
        }
        for option in &mut self.menu_mut(CONNECTION).options {
            if let OptionKind::CheckBox { checked, .. } = &mut option.kind {
                *checked = false;
            }
        }
        self.show_connection();
    }

    /// `MJ_SPLIT_ONOFF`: two humans on one screen, or one. *Port:* without asking for a joystick:
    /// both players may drive with the keys.
    fn toggle_split(&mut self) {
        self.views = match self.views {
            Views::Single => Views::Split,
            Views::Split => Views::Single,
        };
        self.show_connection();
    }

    /// `MJ_NETWORK_ONOFF` (125), `MJ_INTERNET_ONOFF` (126): the LAN or the internet, or neither.
    /// *Port:* one at a time; no socket number, the LAN's sessions found on a fixed port; no
    /// address typed, the internet's host given by a ticket.
    fn toggle_transport(&mut self, transport: Transport) {
        self.net.transport = if self.net.transport == transport {
            Transport::None
        } else {
            transport
        };
        self.show_connection();
    }

    /// OK: selectable with Split or a network.
    fn show_connection(&mut self) {
        let split = self.views == Views::Split;
        let network = self.net.transport != Transport::None;
        self.poly[SPLIT_VARIABLE] = if split { ON } else { 0 };
        let on = |transport| {
            if self.net.transport == transport {
                ON
            } else {
                0
            }
        };
        self.poly[NETWORK_VARIABLE] = on(Transport::Lan);
        self.poly[INTERNET_VARIABLE] = on(Transport::Internet);
        let port = if self.net.transport == Transport::Lan {
            SELECTABLE
        } else {
            HIDDEN
        };
        self.set_state(options::PORT, port);
        let lan_port = self.settings.lan_port.to_string();
        if let OptionKind::EditBox(edit) = &mut self.option_mut(options::PORT).kind {
            edit.text = lan_port;
        }
        let ok = if split || network {
            SELECTABLE
        } else {
            DISABLED
        };
        self.set_state(options::OK, ok);
    }

    /// `MJ_CHANGE_SOCKET_NUMBER`: digits over the port shown.
    fn type_port(&mut self) {
        let OptionKind::EditBox(edit) = &self.option(options::PORT).kind else {
            return;
        };
        let (text, length) = (edit.text.clone(), edit.length);
        self.start_typing(Edit::new(
            options::PORT,
            Purpose::LanPort,
            text.clone(),
            text,
            usize::try_from(length).unwrap_or(1),
            Filter::Digits,
        ));
    }

    /// A typed port is taken if in [`LAN_PORTS`].
    pub(crate) fn typed_port(&mut self, edit: &Edit, ending: Ending) {
        if ending == Ending::Kept
            && let Ok(port) = u16::try_from(edit::number(&edit.text))
            && LAN_PORTS.contains(&port)
        {
            self.settings.lan_port = port;
        }
        self.show_connection();
    }

    /// `MJ_VALIDE_MODECONNEXION`: with a network, its sessions; with split screen alone, the lobby
    /// as its host.
    fn connect(&mut self) {
        if self.net.transport != Transport::None {
            self.enter(crate::sessions::SESSIONS);
        } else if self.views == Views::Split {
            self.enter(crate::lobby::LOBBY);
        }
    }

    /// *Port:* the title, and the port's field while the port is shown (see [`layout`]).
    pub(crate) fn connection_extras(&self, menu: i32) -> (Vec<SpriteDraw>, Vec<TextDraw>) {
        if menu != CONNECTION {
            return (Vec::new(), Vec::new());
        }
        let field = if self.option(options::PORT).state >= DISABLED {
            layout::field().to_vec()
        } else {
            Vec::new()
        };
        let title = crate::graphics_texts::words(self.settings.language).multi_player;
        (field, self.heading(title))
    }

    /// The humans on the screen.
    pub(crate) fn humans(&self) -> usize {
        match self.views {
            Views::Single => 1,
            Views::Split => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::tests::front_end;

    /// The first release's connection screen lacks Gold's last option, GAME SERVICE.
    #[test]
    fn the_first_release_s_connection_screen_opens() {
        let Some(mut fe) = front_end() else { return };
        fe.menu_mut(CONNECTION).options.pop();
        fe.open(CONNECTION);
        assert_eq!(fe.option(options::OK).state, DISABLED);
    }
}
