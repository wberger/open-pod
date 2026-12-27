// SPDX-License-Identifier: GPL-3.0-or-later
//! The network's sessions (menu 54): the sessions heard on the LAN, to join, or a new one to host.
//!
//! ```text
//!  53 NETWORK ─ OK ─▶ 54  [0] Sunday  2      [1] POD  1        ─ join ─▶ 51 (client)
//!                         [2] …               [3] …
//!                         [CREATE] [name]  [back]             ─ name ─▶ 51 (host)
//! ```
//!
//! *Port:* over the internet the one session is the host's key in the clipboard: a panel, drawn
//! from a row's box, covers the rows, asks for the key, then names it and joins on a click.
//!
//! The front end owns no socket: it asks the game ([`NetRequest`]), and the game tells it the
//! sessions heard ([`FrontEnd::set_sessions`]) and when a join is answered ([`FrontEnd::joined`]).

use std::net::SocketAddr;

use open_pod_data::Language;
use open_pod_formats::menu::{Align, Frame, Label, Links, MenuOption, OptionKind};
use open_pod_hud::{FontId, TextSize};

use crate::edit::Ending;
use crate::edit::{Edit, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::function::Function;
use crate::handlers::Flow;
use crate::menu_id::MenuId;
use open_pod_formats::menu::OptionState;
use open_pod_frame::{Part, SpriteDraw, TextDraw, UNTINTED};

/// The functions of this module.
pub(crate) const FUNCTIONS: [Function; 5] = [
    Function::InitSessions,
    Function::JoinGame,
    Function::CreateGame,
    Function::EditSession,
    Function::SessionsBack,
];

/// Adds the key panel, hidden.
pub(crate) fn install(front_end: &mut FrontEnd) {
    let screen = front_end.menu_mut(MenuId::Sessions);
    let activate_sound = screen.options[0].activate_sound;
    let key = options::KEY as i16;
    screen.options.push(MenuOption {
        frame: PANEL,
        label: Label {
            text: String::new(),
            align: Align::Left,
            size: 0,
            font: 0,
        },
        activate_sound,
        links: Links {
            up: key,
            down: options::CREATE as i16,
            left: key,
            right: key,
        },
        activate: Function::JoinGame.id(),
        repeats: false,
        state: OptionState::Hidden,
        kind: OptionKind::Image { images: [-1; 3] },
    });
}

/// The screen's options.
mod options {
    /// The session buttons, two a row.
    pub(super) const BUTTONS: usize = 8;
    pub(super) const CREATE: usize = 8;
    pub(super) const NAME: usize = 9;
    pub(super) const BACK: usize = 10;
    /// *Port:* the internet's key panel.
    pub(super) const KEY: usize = 11;
    /// What CREATE and BACK go up to on the LAN: the last row's buttons.
    pub(super) const CREATE_UP: usize = 6;
    pub(super) const BACK_UP: usize = 7;
}

/// A session's name in its row's box: font 2, from where `TEXT_WIDEST` would stand centred on the
/// box's middle; standing on the middle plus half its height.
const TEXT_FONT: FontId = FontId(2);
const TEXT_WIDEST: &str = "XXXXXXXX";
/// The boxes' middles: two columns, four rows; the buttons go along the rows.
const TEXT_COLUMNS: [i32; 2] = [198, 499];
const TEXT_ROWS: [i32; 4] = [168, 215, 264, 311];
/// A row without a session.
const NO_SESSION: &str = ".....";
/// Why the network is refused: font 2 at half size, centred between the last row and CREATE.
const NOTICE_FONT: FontId = TEXT_FONT;
const NOTICE_AT: (i32, i32) = (320, 348);

/// The key panel: over the rows and their buttons, drawn from the first row's box (its frame
/// `PANEL_CORNER` pixels) in the screen's image.
const PANEL: Frame = Frame {
    top: 140,
    bottom: 336,
    left: 36,
    right: 584,
};
const PANEL_BOX: Part = Part {
    x: 118,
    y: 144,
    width: 162,
    height: 46,
};
const PANEL_CORNER: i32 = 10;
/// The panel's lines: what to do, the key, how to join, or CREATE.
const PANEL_MIDDLE: i32 = i32::midpoint(PANEL.left, PANEL.right);
const ASK_LINE: i32 = 190;
const KEY_LINE: i32 = 228;
const JOIN_LINE: i32 = 268;
const CREATE_LINE: i32 = 290;

/// Why this machine cannot play in a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetNotice {
    /// A network race runs on the 3dfx files (`.BL4`, `.BV4`), and some are missing.
    No3dfxData,
    /// The host's game data differs from this machine's.
    OtherData,
}

/// The notices' words: the port's own, without accents, which the menu fonts lack.
pub(crate) struct Words {
    no_3dfx_data: &'static str,
    other_data: &'static str,
    /// The client's key panel.
    pub(crate) paste_key: &'static str,
    pub(crate) key_read: &'static str,
    pub(crate) click_to_join: &'static str,
    pub(crate) or_create: &'static str,
    /// The internet host's lobby.
    pub(crate) getting_key: &'static str,
    pub(crate) key_copied: &'static str,
    pub(crate) send_key: &'static str,
    pub(crate) copy_again: &'static str,
}

pub(crate) const fn words(language: Language) -> &'static Words {
    match language {
        Language::English => &Words {
            no_3dfx_data: "Network play needs the 3dfx data (.BL4, .BV4)",
            other_data: "The host's game data differs from yours",
            paste_key: "Copy the session key sent by the host to the clipboard",
            key_read: "Session key read from the clipboard",
            click_to_join: "Click here to join",
            or_create: "or create a new session below",
            getting_key: "Getting the session key...",
            key_copied: "Session key copied to the clipboard",
            send_key: "Send it to the other players",
            copy_again: "Copy again",
        },
        Language::French => &Words {
            no_3dfx_data: "Le jeu en reseau requiert les donnees 3dfx (.BL4, .BV4)",
            other_data: "Les donnees de l'hote different des votres",
            paste_key: "Copiez la cle de session de l'hote dans le presse-papiers",
            key_read: "Cle de session lue dans le presse-papiers",
            click_to_join: "Cliquez ici pour rejoindre",
            or_create: "ou creez une nouvelle session ci-dessous",
            getting_key: "Obtention de la cle de session...",
            key_copied: "Cle de session copiee",
            send_key: "Envoyez-la aux autres joueurs",
            copy_again: "Copier a nouveau",
        },
        Language::German => &Words {
            no_3dfx_data: "Netzwerkspiel braucht die 3dfx-Daten (.BL4, .BV4)",
            other_data: "Die Spieldaten des Hosts weichen von deinen ab",
            paste_key: "Kopiere den Sitzungsschluessel des Hosts in die Zwischenablage",
            key_read: "Sitzungsschluessel aus der Zwischenablage gelesen",
            click_to_join: "Hier klicken zum Beitreten",
            or_create: "oder erstelle unten eine neue Sitzung",
            getting_key: "Hole den Sitzungsschluessel...",
            key_copied: "Sitzungsschluessel kopiert",
            send_key: "Schicke ihn den anderen Spielern",
            copy_again: "Nochmal kopieren",
        },
        Language::Spanish => &Words {
            no_3dfx_data: "El juego en red requiere los datos 3dfx (.BL4, .BV4)",
            other_data: "Los datos del anfitrion difieren de los tuyos",
            paste_key: "Copia al portapapeles la clave de sesion del anfitrion",
            key_read: "Clave de sesion leida del portapapeles",
            click_to_join: "Haz clic aqui para unirte",
            or_create: "o crea una nueva sesion abajo",
            getting_key: "Obteniendo la clave de sesion...",
            key_copied: "Clave de sesion copiada",
            send_key: "Enviala a los demas jugadores",
            copy_again: "Copiar de nuevo",
        },
        Language::Italian => &Words {
            no_3dfx_data: "Il gioco in rete richiede i dati 3dfx (.BL4, .BV4)",
            other_data: "I dati dell'host sono diversi dai tuoi",
            paste_key: "Copia negli appunti la chiave di sessione dell'host",
            key_read: "Chiave di sessione letta dagli appunti",
            click_to_join: "Clicca qui per unirti",
            or_create: "o crea una nuova sessione qui sotto",
            getting_key: "Ottengo la chiave di sessione...",
            key_copied: "Chiave di sessione copiata",
            send_key: "Inviala agli altri giocatori",
            copy_again: "Copia di nuovo",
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
    /// *Port:* the internet host's key to the clipboard again.
    CopyKey,
}

/// *Port:* the internet host's key, as the clipboard has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HostKey {
    /// The connection is not up yet: no key.
    #[default]
    Fetching,
    /// Copied to the clipboard.
    Copied,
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
    pub(crate) key: HostKey,
    pub(crate) room: crate::net_lobby::Room,
}

impl FrontEnd {
    pub(crate) fn run_sessions(&mut self, function: Function) -> Option<Flow> {
        match function {
            Function::InitSessions => self.init_sessions(),
            Function::JoinGame => self.join_session(),
            Function::CreateGame => self.name_session(),
            // The name box is off: CREATE asks for the name.
            Function::EditSession => {}
            Function::SessionsBack => {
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
        if self.menu_id() == MenuId::Sessions {
            self.show_sessions();
        }
    }

    /// The host took this machine, its humans on `slots`: the lobby, as a client.
    pub fn joined(&mut self, slots: Vec<u8>) {
        if self.menu_id() == MenuId::Sessions {
            self.net.notice = None;
            self.net.role = Role::Client;
            self.seat_here(slots);
            self.enter(MenuId::Lobby);
        }
    }

    /// The game refuses the session: back to the sessions, saying why. Without the 3dfx
    /// data CREATE stays off, as no session is heard.
    pub fn refuse_network(&mut self, notice: NetNotice) {
        self.net.notice = Some(notice);
        self.net.role = Role::Alone;
        if self.menu_id() != MenuId::Sessions {
            self.enter(MenuId::Sessions);
        }
        if notice == NetNotice::No3dfxData {
            self.set_state(options::CREATE, OptionState::Disabled);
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
        self.set_state(options::CREATE, OptionState::Selectable);
        self.set_state(options::NAME, OptionState::Disabled);
        self.set_state(options::BACK, OptionState::Selectable);
        // Over the internet the panel stands for the rows.
        let (rows, panel) = if self.net.transport == Transport::Internet {
            (OptionState::Hidden, OptionState::Disabled)
        } else {
            (OptionState::Disabled, OptionState::Hidden)
        };
        for button in 0..options::BUTTONS {
            self.set_state(button, rows);
        }
        self.set_state(options::KEY, panel);
        self.link_up([options::CREATE_UP, options::BACK_UP]);
        self.show_sessions();
        self.net.requests.push(NetRequest::Browse);
    }

    /// What CREATE and BACK go up to.
    fn link_up(&mut self, ups: [usize; 2]) {
        for (option, up) in [options::CREATE, options::BACK].into_iter().zip(ups) {
            self.option_mut(option).links.up = up as i16;
        }
    }

    /// The sessions on their buttons; over the internet, the panel, which CREATE and BACK go up
    /// to once it can be chosen (a link to it disabled would wander off).
    fn show_sessions(&mut self) {
        if self.net.transport == Transport::Internet {
            let (state, ups) = if self.net.sessions.is_empty() {
                (OptionState::Disabled, [options::CREATE, options::BACK])
            } else {
                (OptionState::Selectable, [options::KEY; 2])
            };
            self.set_state(options::KEY, state);
            self.link_up(ups);
            return;
        }
        for button in 0..options::BUTTONS {
            let state = if button < self.net.sessions.len() {
                OptionState::Selectable
            } else {
                OptionState::Disabled
            };
            self.set_state(button, state);
        }
    }

    /// `MJ_JOIN_GAME` (143): the button's session asked; the game answers with
    /// [`Self::joined`].
    fn join_session(&mut self) {
        let row = if self.focus == options::KEY {
            0
        } else {
            self.focus
        };
        if let Some(session) = self.net.sessions.get(row) {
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
        self.net.key = HostKey::Fetching;
        self.net.requests.push(NetRequest::Host(edit.text.clone()));
        self.net.role = Role::Host;
        // The roster seats the host's humans first.
        let slots = (0..self.humans() as u8).collect();
        self.seat_here(slots);
        self.enter(MenuId::Lobby);
    }

    pub(crate) fn leave_session(&mut self) {
        self.net.role = Role::Alone;
        self.net.requests.push(NetRequest::Leave);
    }

    /// Each row's session name in its box, or dots.
    pub(crate) fn session_texts(&self, menu: MenuId) -> Vec<TextDraw> {
        if menu != MenuId::Sessions {
            return Vec::new();
        }
        if self.net.transport == Transport::Internet {
            return self
                .panel_texts()
                .into_iter()
                .chain(self.notice_text())
                .collect();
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
                    tint: UNTINTED,
                }
            })
            .chain(self.notice_text())
            .collect()
    }

    /// The key panel, over the internet.
    pub(crate) fn session_sprites(&self, menu: MenuId) -> Vec<SpriteDraw> {
        if menu != MenuId::Sessions || self.net.transport != Transport::Internet {
            return Vec::new();
        }
        let background = self.menus[self.current].background;
        crate::graphics::framed(background, PANEL_BOX, PANEL_CORNER, &PANEL).to_vec()
    }

    /// The panel's lines, centred: what to do, the key's name (dots until read), how to join, or
    /// CREATE.
    fn panel_texts(&self) -> Vec<TextDraw> {
        let words = words(self.settings.language);
        let key = self
            .net
            .sessions
            .first()
            .map(|session| session.name.as_str());
        let (ask, join) = match key {
            Some(_) => (words.key_read, Some(words.click_to_join)),
            None => (words.paste_key, None),
        };
        let font = self.fonts.get(TEXT_FONT);
        let centred = |text: &str, size: TextSize, y: i32| {
            let (width, height) = font.measure(text.as_bytes(), size);
            // A full-size text stands on its line, a half-size one centred on it.
            let y = if size == TextSize::Full {
                y + height / 2
            } else {
                y
            };
            TextDraw {
                font: TEXT_FONT,
                size,
                x: PANEL_MIDDLE - width / 2,
                y,
                text: text.to_owned(),
                tint: UNTINTED,
            }
        };
        [
            Some(centred(ask, TextSize::Half, ASK_LINE)),
            Some(centred(key.unwrap_or(NO_SESSION), TextSize::Full, KEY_LINE)),
            join.map(|join| centred(join, TextSize::Half, JOIN_LINE)),
            Some(centred(words.or_create, TextSize::Half, CREATE_LINE)),
        ]
        .into_iter()
        .flatten()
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
            tint: UNTINTED,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::edit::EditKey;
    use crate::front_end::MenuInput;
    use crate::navigation::tests::{click, front_end, unreached};
    use open_pod_formats::menu::OptionState;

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
        assert_eq!(fe.option(OK).state, OptionState::Disabled);

        click(&mut fe, INTERNET);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), MenuId::Sessions);
        assert_eq!(fe.take_net_requests(), [NetRequest::Browse]);
    }

    /// Main menu → Multi Player → NETWORK → OK: the sessions, browsing.
    pub(crate) fn sessions() -> Option<FrontEnd> {
        let mut fe = front_end()?;
        click(&mut fe, MULTI_PLAYER);
        click(&mut fe, NETWORK);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), MenuId::Sessions);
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
        assert_eq!(fe.option(0).state, OptionState::Disabled);

        fe.set_sessions(vec![row(1, "Sunday"), row(2, "POD")]);
        assert_eq!(fe.option(1).state, OptionState::Selectable);
        assert_eq!(fe.option(2).state, OptionState::Disabled);
        let texts = fe.session_texts(MenuId::Sessions);
        assert_eq!(texts[1].text, "POD");

        click(&mut fe, 1);
        assert_eq!(fe.take_net_requests(), [NetRequest::Join(row(2, "").addr)]);
        assert_eq!(fe.menu_id(), MenuId::Sessions, "until the host answers");
        fe.joined(vec![1]);
        assert_eq!((fe.menu_id(), fe.role()), (MenuId::Lobby, Role::Client));
    }

    /// Every row's text in its box, from where `TEXT_WIDEST` would stand centred; the rows
    /// without a session dotted.
    #[test]
    fn session_names_stand_in_their_boxes() {
        let Some(mut fe) = sessions() else {
            return;
        };
        fe.set_sessions(vec![row(1, "Sunday"), row(2, "POD")]);
        let texts = fe.session_texts(MenuId::Sessions);
        let (width, height) =
            (fe.fonts.get(TEXT_FONT)).measure(TEXT_WIDEST.as_bytes(), TextSize::Full);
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
        assert!(texts.iter().all(|t| t.font == TEXT_FONT));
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
        assert_eq!(fe.menu_id(), MenuId::Sessions);

        click(&mut fe, options::CREATE);
        type_text(&mut fe, "Sunday");
        assert_eq!(fe.take_net_requests(), [NetRequest::Host("Sunday".into())]);
        assert_eq!((fe.menu_id(), fe.role()), (MenuId::Lobby, Role::Host));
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
        assert_eq!((fe.menu_id(), fe.role()), (MenuId::Sessions, Role::Alone));
        assert_eq!(fe.option(options::CREATE).state, OptionState::Disabled);

        let texts = fe.session_texts(MenuId::Sessions);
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
        assert_eq!(fe.session_texts(MenuId::Sessions).len(), options::BUTTONS);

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

    /// Main menu → Multi Player → INTERNET → OK: the sessions, the clipboard read.
    pub(crate) fn internet_sessions() -> Option<FrontEnd> {
        let mut fe = front_end()?;
        click(&mut fe, MULTI_PLAYER);
        click(&mut fe, INTERNET);
        click(&mut fe, OK);
        assert_eq!(fe.menu_id(), MenuId::Sessions);
        fe.take_net_requests();
        Some(fe)
    }

    /// Where Up leads from `option`.
    fn up_from(fe: &mut FrontEnd, option: usize) -> usize {
        fe.focus_on(option);
        fe.step(crate::front_end::Action::Up);
        fe.focus
    }

    fn texts(fe: &FrontEnd) -> Vec<String> {
        fe.session_texts(MenuId::Sessions)
            .into_iter()
            .map(|t| t.text)
            .collect()
    }

    /// The internet's one session is the clipboard's key: one panel instead of the rows, asking
    /// for the key until read, then naming it; clicking it joins. CREATE is offered either way.
    #[test]
    fn the_internet_shows_one_key_panel() {
        let Some(mut fe) = internet_sessions() else {
            return;
        };
        let words = words(Language::English);
        for button in 0..options::BUTTONS {
            assert_eq!(fe.option(button).state, OptionState::Hidden);
        }
        assert_eq!(fe.option(options::KEY).state, OptionState::Disabled);
        let shown = texts(&fe);
        for text in [words.paste_key, words.or_create] {
            assert!(shown.contains(&text.to_owned()), "{text}");
        }
        assert_eq!(fe.session_sprites(MenuId::Sessions).len(), 9);
        assert_eq!(
            up_from(&mut fe, options::CREATE),
            options::CREATE,
            "no key: nothing up"
        );
        assert_eq!(up_from(&mut fe, options::BACK), options::BACK);

        fe.set_sessions(vec![row(1, "abw4qx7z")]);
        assert_eq!(fe.option(options::KEY).state, OptionState::Selectable);
        let shown = texts(&fe);
        for text in [
            words.key_read,
            "abw4qx7z",
            words.click_to_join,
            words.or_create,
        ] {
            assert!(shown.contains(&text.to_owned()), "{text}");
        }
        assert_eq!(up_from(&mut fe, options::CREATE), options::KEY);
        assert_eq!(up_from(&mut fe, options::BACK), options::KEY);
        assert_eq!(unreached(&mut fe), [] as [usize; 0]);
        click(&mut fe, options::KEY);
        assert_eq!(fe.take_net_requests(), [NetRequest::Join(row(1, "").addr)]);
    }

    /// The LAN keeps its rows: no panel.
    #[test]
    fn the_lan_has_no_key_panel() {
        let Some(fe) = sessions() else {
            return;
        };
        assert_eq!(fe.option(options::KEY).state, OptionState::Hidden);
        assert_eq!(fe.session_sprites(MenuId::Sessions), []);
    }

    /// The panel's lines fit it in every language.
    #[test]
    fn the_key_words_fit_the_panel() {
        let Some(fe) = front_end() else {
            return;
        };
        for language in Language::ALL {
            let words = words(language);
            for text in [
                words.paste_key,
                words.key_read,
                words.click_to_join,
                words.or_create,
            ] {
                let (width, _) = fe
                    .fonts
                    .get(NOTICE_FONT)
                    .measure(text.as_bytes(), TextSize::Half);
                assert!(width <= PANEL.right - PANEL.left - 20, "{text}: {width}");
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
        assert_eq!(fe.menu_id(), MenuId::Connection);
    }
}
