// SPDX-License-Identifier: GPL-3.0-or-later
//! The network's sessions (menu 54): the sessions heard on the LAN, to join, or a new one to host.
//!
//! ```text
//!  53 NETWORK ─ OK ─▶ 54  [0] Sunday  2      [1] POD  1        ─ join ─▶ 51 (client)
//!                         [2] …               [3] …
//!                         [CREATE] [name]  [back]             ─ name ─▶ 51 (host)
//! ```
//!
//! The front end owns no socket: it asks the game ([`NetRequest`]), and the game tells it the
//! sessions heard ([`FrontEnd::set_sessions`]) and when a join is answered ([`FrontEnd::joined`]).

use std::net::SocketAddr;

use open_pod_data::Language;
use open_pod_formats::menu::OptionKind;
use open_pod_hud::{FontId, TextSize};

use crate::edit::Ending;
use crate::edit::{Edit, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::handlers::{DISABLED, Flow, SELECTABLE};
use open_pod_frame::TextDraw;

/// The sessions screen.
pub(crate) const SESSIONS: i32 = 54;

const MJ_INIT_MENU54: u16 = 142;
const MJ_JOIN_GAME: u16 = 143;
const MJ_CREATE_GAME: u16 = 144;
const MJ_EDIT_SESSION: u16 = 145;
const MJ_SORTIE_SESSIONS: u16 = 187;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 5] = [
    MJ_INIT_MENU54,
    MJ_JOIN_GAME,
    MJ_CREATE_GAME,
    MJ_EDIT_SESSION,
    MJ_SORTIE_SESSIONS,
];

/// The screen's options.
mod options {
    /// The session buttons, two a row.
    pub(super) const BUTTONS: usize = 8;
    pub(super) const CREATE: usize = 8;
    pub(super) const NAME: usize = 9;
    pub(super) const BACK: usize = 10;
}

/// A session's name in its row's box: font 2, from where `TEXT_WIDEST` would stand centred on the
/// box's middle; standing on the middle plus half its height.
const TEXT_FONT: FontId = FontId(2);
const TEXT_WIDEST: &str = "XXXXXXXX";
/// The boxes' middles: two columns, four rows; the buttons go along the rows.
const TEXT_COLUMNS: [i32; 2] = [0xC6, 0x1F3];
const TEXT_ROWS: [i32; 4] = [0xA8, 0xD7, 0x108, 0x137];
/// A row without a session.
const NO_SESSION: &str = ".....";
/// Why the network is refused: font 2 at half size, centred between the last row and CREATE.
const NOTICE_FONT: FontId = TEXT_FONT;
const NOTICE_AT: (i32, i32) = (320, 0x15C);

/// Why this machine cannot play in a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetNotice {
    /// A network race runs on the 3dfx files (`.BL4`, `.BV4`), and some are missing.
    No3dfxData,
    /// The host's game data differs from this machine's.
    OtherData,
}

/// The notices' words: the port's own, without accents, which the menu fonts lack.
struct Words {
    no_3dfx_data: &'static str,
    other_data: &'static str,
}

const fn words(language: Language) -> &'static Words {
    match language {
        Language::English => &Words {
            no_3dfx_data: "Network play needs the 3dfx data (.BL4, .BV4)",
            other_data: "The host's game data differs from yours",
        },
        Language::French => &Words {
            no_3dfx_data: "Le jeu en reseau requiert les donnees 3dfx (.BL4, .BV4)",
            other_data: "Les donnees de l'hote different des votres",
        },
        Language::German => &Words {
            no_3dfx_data: "Netzwerkspiel braucht die 3dfx-Daten (.BL4, .BV4)",
            other_data: "Die Spieldaten des Hosts weichen von deinen ab",
        },
        Language::Spanish => &Words {
            no_3dfx_data: "El juego en red requiere los datos 3dfx (.BL4, .BV4)",
            other_data: "Los datos del anfitrion difieren de los tuyos",
        },
        Language::Italian => &Words {
            no_3dfx_data: "Il gioco in rete richiede i dati 3dfx (.BL4, .BV4)",
            other_data: "I dati dell'host sono diversi dai tuoi",
        },
    }
}

/// The way the connection screen opened (poly 31, 32).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transport {
    /// Split screen alone, or nothing.
    #[default]
    None,
    /// NETWORK: the LAN.
    Lan,
    /// INTERNET: a host's ticket.
    Internet,
}

/// This machine's part in a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// No session.
    #[default]
    Alone,
    /// "Maître": it created the session.
    Host,
    /// "Esclave": it joined one.
    Client,
}

/// A session heard, as the game passes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRow {
    /// The host's address: whom to join.
    pub addr: SocketAddr,
    /// Its name.
    pub name: String,
}

/// What the front end asks of the game's network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetRequest {
    /// Listen for the LAN's sessions (menu 54 opened).
    Browse,
    /// Host a session of this name, and announce it.
    Host(String),
    /// Join the session there.
    Join(SocketAddr),
    /// Leave the session, or stop browsing.
    Leave,
    /// The host throws out the machine driving this slot.
    Kick(u8),
}

/// The network's state in the front end.
#[derive(Clone, Debug, Default)]
pub(crate) struct Net {
    pub(crate) transport: Transport,
    pub(crate) role: Role,
    sessions: Vec<SessionRow>,
    pub(crate) requests: Vec<NetRequest>,
    /// Why the last way into a session was refused.
    notice: Option<NetNotice>,
    pub(crate) room: crate::net_lobby::Room,
}

impl FrontEnd {
    pub(crate) fn run_sessions(&mut self, function: u16) -> Option<Flow> {
        match function {
            MJ_INIT_MENU54 => self.init_sessions(),
            MJ_JOIN_GAME => self.join_session(),
            MJ_CREATE_GAME => self.name_session(),
            // The name box is off: CREATE asks for the name.
            MJ_EDIT_SESSION => {}
            MJ_SORTIE_SESSIONS => {
                self.net.notice = None;
                self.leave_session();
                self.back();
            }
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// The requests made since the game last took them.
    pub fn take_net_requests(&mut self) -> Vec<NetRequest> {
        std::mem::take(&mut self.net.requests)
    }

    /// The sessions heard: the first eight on the buttons, the others' disabled.
    pub fn set_sessions(&mut self, sessions: Vec<SessionRow>) {
        self.net.sessions = sessions;
        if self.menu_id() == SESSIONS {
            self.show_sessions();
        }
    }

    /// The host took this machine, its humans on `slots`: the lobby, as a client.
    pub fn joined(&mut self, slots: Vec<u8>) {
        if self.menu_id() == SESSIONS {
            self.net.notice = None;
            self.net.role = Role::Client;
            self.seat_here(slots);
            self.enter(crate::lobby::LOBBY);
        }
    }

    /// The game refuses the session: back to the sessions, saying why. Without the 3dfx
    /// data CREATE stays off, as no session is heard.
    pub fn refuse_network(&mut self, notice: NetNotice) {
        self.net.notice = Some(notice);
        self.net.role = Role::Alone;
        if self.menu_id() != SESSIONS {
            self.enter(SESSIONS);
        }
        if notice == NetNotice::No3dfxData {
            self.set_state(options::CREATE, DISABLED);
        }
    }

    /// The way chosen on the connection screen.
    #[must_use]
    pub fn transport(&self) -> Transport {
        self.net.transport
    }

    /// This machine's part in a session.
    pub fn role(&self) -> Role {
        self.net.role
    }

    /// This machine's humans' names, the Options' (`OP_PLAYER_1`, `_2`): one, two in split.
    pub fn local_names(&self) -> Vec<String> {
        self.settings.players[..self.humans()].to_vec()
    }

    /// `MJ_INIT_MENU54` (142): the buttons off until sessions are heard; CREATE on, the name box
    /// off.
    fn init_sessions(&mut self) {
        self.net.role = Role::Alone;
        self.net.sessions.clear();
        self.set_state(options::CREATE, SELECTABLE);
        self.set_state(options::NAME, DISABLED);
        self.set_state(options::BACK, SELECTABLE);
        self.show_sessions();
        self.net.requests.push(NetRequest::Browse);
    }

    fn show_sessions(&mut self) {
        for button in 0..options::BUTTONS {
            let state = if button < self.net.sessions.len() {
                SELECTABLE
            } else {
                DISABLED
            };
            self.set_state(button, state);
        }
    }

    /// `MJ_JOIN_GAME` (143): the button's session asked; the game answers with
    /// [`Self::joined`].
    fn join_session(&mut self) {
        if let Some(session) = self.net.sessions.get(self.focus) {
            self.net.requests.push(NetRequest::Join(session.addr));
        }
    }

    /// `MJ_CREATE_GAME` (144): the name typed into the name box.
    fn name_session(&mut self) {
        let OptionKind::EditBox(edit) = &self.option(options::NAME).kind else {
            return;
        };
        let length = usize::try_from(edit.length).unwrap_or(1);
        self.start_typing(Edit::new(
            options::NAME,
            Purpose::SessionName,
            String::new(),
            edit.text.clone(),
            length,
            Filter::Text,
        ));
    }

    /// The name typed: an empty one is refused, any other hosts the session.
    pub(crate) fn typed_session(&mut self, edit: &Edit, ending: Ending) {
        if ending == Ending::Dropped || edit.text.is_empty() {
            return;
        }
        if let OptionKind::EditBox(text) = &mut self.option_mut(edit.option).kind {
            text.text.clone_from(&edit.text);
        }
        self.net.notice = None;
        self.net.requests.push(NetRequest::Host(edit.text.clone()));
        self.net.role = Role::Host;
        // The roster seats the host's humans first.
        let slots = (0..self.humans() as u8).collect();
        self.seat_here(slots);
        self.enter(crate::lobby::LOBBY);
    }

    pub(crate) fn leave_session(&mut self) {
        self.net.role = Role::Alone;
        self.net.requests.push(NetRequest::Leave);
    }

    /// Each row's session name in its box, or dots.
    pub(crate) fn session_texts(&self, menu: i32) -> Vec<TextDraw> {
        if menu != SESSIONS {
            return Vec::new();
        }
        let (width, height) =
            (self.fonts.get(TEXT_FONT)).measure(TEXT_WIDEST.as_bytes(), TextSize::Full);
        (0..options::BUTTONS)
            .map(|button| {
                let text = self
                    .net
                    .sessions
                    .get(button)
                    .map_or(NO_SESSION, |session| session.name.as_str());
                TextDraw {
                    font: TEXT_FONT,
                    size: TextSize::Full,
                    x: TEXT_COLUMNS[button % 2] - width / 2,
                    y: TEXT_ROWS[button / 2] + height / 2,
                    text: text.to_owned(),
                }
            })
            .chain(self.notice_text())
            .collect()
    }

    /// The refusal's notice, centred (a half-size text stands centred on its line).
    fn notice_text(&self) -> Option<TextDraw> {
        let words = words(self.settings.language);
        let text = match self.net.notice? {
            NetNotice::No3dfxData => words.no_3dfx_data,
            NetNotice::OtherData => words.other_data,
        };
        let (width, _) = (self.fonts.get(NOTICE_FONT)).measure(text.as_bytes(), TextSize::Half);
        Some(TextDraw {
            font: NOTICE_FONT,
            size: TextSize::Half,
            x: NOTICE_AT.0 - width / 2,
            y: NOTICE_AT.1,
            text: text.to_owned(),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::edit::EditKey;
    use crate::front_end::MenuInput;
    use crate::navigation::tests::{click, front_end};

    const MULTI_PLAYER: usize = 1;
    const NETWORK: usize = 3;
    const INTERNET: usize = 4;
    const OK: usize = 27;

    /// INTERNET instead of NETWORK, one at a time; OK opens the sessions all the same.
    #[test]
    fn the_internet_is_a_way_to_the_sessions() {
        let Some(mut fe) = front_end() else {
            return;
        };
        click(&mut fe, MULTI_PLAYER);
        click(&mut fe, NETWORK);
        click(&mut fe, INTERNET);
        assert_eq!(fe.transport(), Transport::Internet);
        assert_eq!((fe.poly[31], fe.poly[32]), (0, 1));
        click(&mut fe, INTERNET);
        assert_eq!(fe.transport(), Transport::None);
        assert_eq!(fe.option(OK).state, DISABLED);

        click(&mut fe, INTERNET);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), SESSIONS);
        assert_eq!(fe.take_net_requests(), [NetRequest::Browse]);
    }

    /// Main menu → Multi Player → NETWORK → OK: the sessions, browsing.
    pub(crate) fn sessions() -> Option<FrontEnd> {
        let mut fe = front_end()?;
        click(&mut fe, MULTI_PLAYER);
        click(&mut fe, NETWORK);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), SESSIONS);
        Some(fe)
    }

    pub(crate) fn row(port: u16, name: &str) -> SessionRow {
        SessionRow {
            addr: SocketAddr::from(([192, 168, 0, 7], port)),
            name: name.into(),
        }
    }

    pub(crate) fn type_text(fe: &mut FrontEnd, text: &str) {
        let keys = text.chars().map(EditKey::Char).chain([EditKey::Enter]);
        fe.update(&MenuInput {
            keys: keys.collect(),
            ..MenuInput::default()
        });
    }

    /// The screen asks to browse; the sessions heard light their buttons and show their names.
    #[test]
    fn heard_sessions_can_be_joined() {
        let Some(mut fe) = sessions() else {
            return;
        };
        assert_eq!(fe.take_net_requests(), [NetRequest::Browse]);
        assert_eq!(fe.option(0).state, DISABLED);

        fe.set_sessions(vec![row(1, "Sunday"), row(2, "POD")]);
        assert_eq!(fe.option(1).state, SELECTABLE);
        assert_eq!(fe.option(2).state, DISABLED);
        let texts = fe.session_texts(SESSIONS);
        assert_eq!(texts[1].text, "POD");

        click(&mut fe, 1);
        assert_eq!(fe.take_net_requests(), [NetRequest::Join(row(2, "").addr)]);
        assert_eq!(fe.menu_id(), SESSIONS, "until the host answers");
        fe.joined(vec![1]);
        assert_eq!(
            (fe.menu_id(), fe.role()),
            (crate::lobby::LOBBY, Role::Client)
        );
    }

    /// Every row's text in its box, in font 2, from where "XXXXXXXX" would stand centred; the rows
    /// without a session dotted.
    #[test]
    fn session_names_stand_in_their_boxes() {
        let Some(mut fe) = sessions() else {
            return;
        };
        fe.set_sessions(vec![row(1, "Sunday"), row(2, "POD")]);
        let texts = fe.session_texts(SESSIONS);
        let (width, height) = (fe.fonts.get(FontId(2))).measure(b"XXXXXXXX", TextSize::Full);
        let at: Vec<(i32, i32)> = texts.iter().map(|t| (t.x, t.y)).collect();
        let (left, right) = (198 - width / 2, 499 - width / 2);
        let rows = [168, 215, 264, 311].map(|y| y + height / 2);
        assert_eq!(
            at,
            [
                (left, rows[0]),
                (right, rows[0]),
                (left, rows[1]),
                (right, rows[1]),
                (left, rows[2]),
                (right, rows[2]),
                (left, rows[3]),
                (right, rows[3]),
            ]
        );
        let words: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(words[..3], ["Sunday", "POD", "....."]);
        assert!(texts.iter().all(|t| t.font == FontId(2)));
    }

    /// CREATE asks for a name; an empty one stays here, a name hosts the session.
    #[test]
    fn a_named_session_is_hosted() {
        let Some(mut fe) = sessions() else {
            return;
        };
        fe.take_net_requests();
        click(&mut fe, options::CREATE);
        type_text(&mut fe, "");
        assert_eq!(fe.menu_id(), SESSIONS);

        click(&mut fe, options::CREATE);
        type_text(&mut fe, "Sunday");
        assert_eq!(fe.take_net_requests(), [NetRequest::Host("Sunday".into())]);
        assert_eq!((fe.menu_id(), fe.role()), (crate::lobby::LOBBY, Role::Host));
    }

    /// Without the 3dfx data no session is browsed, hosted or joined: back here from the
    /// lobby, CREATE off, the notice between the rows and CREATE, on the screen.
    #[test]
    fn a_refused_network_says_why() {
        let Some(mut fe) = sessions() else {
            return;
        };
        click(&mut fe, options::CREATE);
        type_text(&mut fe, "Sunday");
        fe.take_net_requests();
        fe.refuse_network(NetNotice::No3dfxData);
        assert_eq!((fe.menu_id(), fe.role()), (SESSIONS, Role::Alone));
        assert_eq!(fe.option(options::CREATE).state, DISABLED);

        let texts = fe.session_texts(SESSIONS);
        let notice = texts.last().expect("the notice");
        assert_eq!(notice.text, words(Language::English).no_3dfx_data);
        assert_eq!(notice.size, TextSize::Half);
        let (width, _) = fe
            .fonts
            .get(NOTICE_FONT)
            .measure(notice.text.as_bytes(), TextSize::Half);
        assert!(
            notice.x >= 0 && notice.x + width <= open_pod_formats::menu::SCREEN_WIDTH,
            "on the screen"
        );
        assert!((notice.x + width / 2 - NOTICE_AT.0).abs() <= 1);

        click(&mut fe, options::BACK);
        assert_eq!(fe.session_texts(SESSIONS).len(), options::BUTTONS);

        for language in Language::ALL {
            let words = words(language);
            for text in [words.no_3dfx_data, words.other_data] {
                let (width, _) = fe
                    .fonts
                    .get(NOTICE_FONT)
                    .measure(text.as_bytes(), TextSize::Half);
                assert!(width <= 600, "{text}: {width}");
            }
        }
    }

    /// Back stops browsing and returns to the connection screen.
    #[test]
    fn back_leaves() {
        let Some(mut fe) = sessions() else {
            return;
        };
        fe.take_net_requests();
        click(&mut fe, options::BACK);
        assert_eq!(fe.take_net_requests(), [NetRequest::Leave]);
        assert_eq!(fe.menu_id(), crate::multi_player::CONNECTION);
    }
}
