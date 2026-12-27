// SPDX-License-Identifier: GPL-3.0-or-later
//! The lobby over the network (menu 51): the host's game and every player's row, shared.
//!
//! ```text
//!  host ── LobbyShare: game, races, levels, countdown, rows, stage ──▶ each client
//!       ◀── Seats: its humans' ready, team word, message ───────────── each client
//! ```
//!
//! Both are state, sent again and again by the game: nothing needs an answer. A row is a slot
//! (`open_pod_net::Roster`): the host's humans first, then each machine's. The host owns the game and
//! the team numbers; each machine its own rows.

use open_pod_formats::menu::{Align, Frame, Label, Links, MenuOption, OptionKind};
use open_pod_formats::track::TrackDirection;
use open_pod_hud::{FontId, TextSize};
use open_pod_options::{DamageMode, Difficulty};
use serde::{Deserialize, Serialize};

use crate::championship::{ChampionshipKind, ChampionshipTrack, Ranking};
use crate::edit::{Edit, Ending, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::function::Function;
use crate::lobby::{Centre, Duel, LobbyGame, options};
use crate::menu_id::MenuId;
use crate::sessions::{HostKey, NetRequest, Role, Transport};
use open_pod_formats::menu::OptionState;
use open_pod_frame::{Span, TextDraw, UNTINTED};

/// The rows, the most humans.
pub(crate) const MOST_PLAYERS: usize = 8;

/// The countdown's seconds: 30 at first, 0 to 100 by − and +.
const COUNTDOWN: u8 = 30;
const MOST_COUNTDOWN: u8 = 100;
/// Drawn in font 2, centred on x 124, standing on 399 plus half its height, in network play.
const COUNTDOWN_FONT: FontId = FontId(2);
const COUNTDOWN_AT: (i32, i32) = (124, 399);

/// The team boxes' variables (19–26) and their images' numbers (0 none, 1–4).
const TEAM_POLY: usize = 19;

/// The host's row: its ready box is M.
const HOST_ROW: usize = 0;

/// After a name its machine's messages go to. *Port's:* the original's mark is not traced.
const RECIPIENT_MARK: &str = " <";

/// *Port:* the internet host's key, told in the players' last three rows while they are empty:
/// two lines centred on the rows' middle, and COPY AGAIN on the last row.
///
/// ```text
///   ┌──────────────────────────────┐
///   │ M  Ann   ...                 │  rows 0–4: the players
///   │      Session key copied      │  KEY_LINES
///   │   Send it to the others      │
///   │          Copy again          │  COPY_FRAME (row 7)
///   └──────────────────────────────┘
/// ```
const KEY_ROWS: std::ops::Range<usize> = 5..MOST_PLAYERS;
/// COPY AGAIN's outline: the ready boxes' green.
const COPY_GREEN: [u8; 3] = [24, 255, 0];
const KEY_MIDDLE: i32 = 331;
const KEY_LINES: [i32; 2] = [246, 266];
const COPY_FRAME: Frame = Frame {
    top: 290,
    bottom: 315,
    left: KEY_MIDDLE - 70,
    right: KEY_MIDDLE + 70,
};

/// Whom a message goes to: some player slots, or none for everybody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Recipients(u8);

impl Recipients {
    const EVERYBODY: Self = Self(0);

    fn contains(self, slot: usize) -> bool {
        self.0 & 1 << slot != 0
    }

    /// Adds the slot, or takes it out.
    fn toggle(&mut self, slot: usize) {
        self.0 ^= 1 << slot;
    }

    /// Whether a message reaches any of `slots`.
    fn reach(self, slots: &[u8]) -> bool {
        self == Self::EVERYBODY || slots.iter().any(|&slot| self.contains(usize::from(slot)))
    }
}

/// Adds COPY AGAIN to the lobby, hidden, between the last row's name and message and what they go
/// down to: hidden, the arrows pass it by.
pub(crate) fn install(front_end: &mut FrontEnd) {
    let lobby = front_end.menu_mut(MenuId::Lobby);
    debug_assert_eq!(lobby.options.len(), options::COPY_KEY);
    let activate_sound = lobby.options[options::CONTINUE].activate_sound;
    let copy = options::COPY_KEY as i16;
    let last_message = options::MESSAGES + options::ROWS - 1;
    let below = lobby.options[last_message].links.down;
    for option in [options::NAMES + options::ROWS - 1, last_message] {
        lobby.options[option].links.down = copy;
    }
    lobby.options.push(MenuOption {
        frame: COPY_FRAME,
        label: Label {
            text: String::new(),
            align: Align::Left,
            size: 0,
            font: 0,
        },
        activate_sound,
        links: Links {
            up: last_message as i16,
            down: below,
            left: copy,
            right: copy,
        },
        activate: Function::CopyKey.id(),
        repeats: false,
        state: OptionState::Hidden,
        kind: OptionKind::Image { images: [-1; 3] },
    });
}

/// What a machine says of one of its humans.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Seat {
    /// The ready box.
    pub(crate) ready: bool,
    /// The team word: the host's to compare, never shared.
    pub(crate) word: String,
    /// The last line typed, and its recipients.
    pub(crate) message: String,
    pub(crate) to: Recipients,
}

/// A player's row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Player {
    pub(crate) name: String,
    pub(crate) seat: Seat,
    /// From the words, by the host: 0 none, 1–4.
    pub(crate) team: u8,
}

/// Where the host's players are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    /// Choosing the game: machines may join.
    #[default]
    Lobby,
    /// CONTINUE pressed: the car menu.
    Cars,
}

/// The session's lobby on this machine.
#[derive(Clone, Debug)]
pub(crate) struct Room {
    /// This machine's slots.
    pub(crate) mine: Vec<u8>,
    pub(crate) players: [Option<Player>; MOST_PLAYERS],
    pub(crate) countdown: u8,
    pub(crate) stage: Stage,
    /// Whom this machine's messages go to.
    to: Recipients,
    pub(crate) timer: crate::net_timer::Timer,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            mine: Vec::new(),
            players: Default::default(),
            countdown: COUNTDOWN,
            stage: Stage::Lobby,
            to: Recipients::EVERYBODY,
            timer: crate::net_timer::Timer::Off,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Difficulty")]
enum DifficultyDef {
    Easy,
    Normal,
    Hard,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "DamageMode")]
enum DamageDef {
    Off,
    Global,
    Local,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "TrackDirection")]
pub(crate) enum DirectionDef {
    Forward,
    Mirrored,
}

/// The host's lobby, as its clients see it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyShare {
    game: LobbyGame,
    kind: ChampionshipKind,
    ranking: Ranking,
    duel: Duel,
    races: Vec<ChampionshipTrack>,
    #[serde(with = "DifficultyDef")]
    difficulty: Difficulty,
    #[serde(with = "DamageDef")]
    damage: DamageMode,
    countdown: u8,
    /// The words left out.
    players: Vec<Option<Player>>,
    stage: Stage,
}

/// A client's humans' rows, by slot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seats(Vec<(u8, Seat)>);

impl FrontEnd {
    /// In a session, as host or client.
    pub(crate) fn networked(&self) -> bool {
        self.net.role != Role::Alone
    }

    /// The humans racing: the session's, or this machine's.
    pub(crate) fn session_humans(&self) -> usize {
        if self.networked() {
            self.net.room.players.iter().flatten().count()
        } else {
            self.humans()
        }
    }

    /// The session's teams: each racer's team number, racers in slot order; none alone or when the
    /// numbers make no teams.
    pub(crate) fn session_teams(&self) -> Option<Vec<u8>> {
        if !self.networked() {
            return None;
        }
        let numbers: Vec<u8> = (self.net.room.players.iter().flatten())
            .map(|player| player.team)
            .collect();
        crate::teams::teams(&numbers)
    }

    /// A fresh room: this machine's humans on `slots`.
    pub(crate) fn seat_here(&mut self, slots: Vec<u8>) {
        let countdown = self.net.room.countdown;
        self.net.room = Room {
            countdown,
            ..Room::default()
        };
        for (&slot, name) in slots.iter().zip(&self.settings.players) {
            self.net.room.players[usize::from(slot)] = Some(Player {
                name: name.clone(),
                ..Player::default()
            });
        }
        self.net.room.mine = slots;
    }

    /// A lobby opened: back in the lobby, nobody ready; the host's players there.
    pub(crate) fn reset_room(&mut self) {
        let room = &mut self.net.room;
        if self.net.role == Role::Host {
            room.stage = Stage::Lobby;
        }
        for &slot in &room.mine {
            if let Some(player) = &mut room.players[usize::from(slot)] {
                player.seat.ready = false;
            }
        }
    }

    /// The host's: the roster's players by slot; a newcomer's row empty, a leaver's gone.
    pub fn set_roster(&mut self, roster: &[(u8, String)]) {
        let mut players: [Option<Player>; MOST_PLAYERS] = Default::default();
        for (slot, name) in roster {
            let Some(row) = players.get_mut(usize::from(*slot)) else {
                continue;
            };
            let old = self.net.room.players[usize::from(*slot)].take();
            *row = Some(Player {
                name: name.clone(),
                ..old.unwrap_or_default()
            });
        }
        self.net.room.players = players;
        self.number_teams();
        self.show_room();
        self.show_continue();
    }

    /// The host's: a client's rows, for the slots it drives (`slots`) only.
    pub fn set_seats(&mut self, slots: &[u8], seats: Seats) {
        for (slot, seat) in seats.0 {
            if !slots.contains(&slot) {
                continue;
            }
            if let Some(Some(player)) = self.net.room.players.get_mut(usize::from(slot)) {
                player.seat = seat;
            }
        }
        self.number_teams();
        self.show_room();
        self.show_continue();
    }

    /// The host's lobby to share, in the lobby or the car menu.
    pub fn lobby_share(&self) -> LobbyShare {
        let players = self.net.room.players.iter().map(|player| {
            player.clone().map(|mut player| {
                player.seat.word.clear();
                player
            })
        });
        LobbyShare {
            game: self.lobby.game,
            kind: self.lobby.kind,
            ranking: self.lobby.ranking,
            duel: self.lobby.duel,
            races: self.lobby.races.clone(),
            difficulty: self.settings.difficulty,
            damage: self.settings.damage,
            countdown: self.net.room.countdown,
            players: players.collect(),
            stage: self.net.room.stage,
        }
    }

    /// A client's humans' rows, for the host.
    pub fn seats(&self) -> Seats {
        let room = &self.net.room;
        let seats = room.mine.iter().filter_map(|&slot| {
            let player = room.players[usize::from(slot)].as_ref()?;
            Some((slot, player.seat.clone()))
        });
        Seats(seats.collect())
    }

    /// A client's: the host's lobby. Its own rows keep what was typed here; CONTINUE pressed
    /// there opens the car menu here.
    pub fn set_lobby(&mut self, share: LobbyShare) {
        if self.net.role != Role::Client {
            return;
        }
        let room = &mut self.net.room;
        for (slot, player) in share.players.into_iter().enumerate().take(MOST_PLAYERS) {
            let own = room.mine.contains(&(slot as u8));
            room.players[slot] = match (own, player, room.players[slot].take()) {
                (true, Some(theirs), Some(ours)) => Some(Player {
                    seat: ours.seat,
                    ..theirs
                }),
                (true, None, ours) => ours,
                (_, theirs, _) => theirs,
            };
        }
        room.countdown = share.countdown;
        // The car menu follows the host's CONTINUE, not a stage left from the race before.
        let continued = room.stage == Stage::Lobby && share.stage == Stage::Cars;
        room.stage = share.stage;

        self.lobby.game = share.game;
        self.lobby.kind = share.kind;
        self.lobby.ranking = share.ranking;
        self.lobby.duel = share.duel;
        self.lobby.races = share.races;
        self.settings.difficulty = share.difficulty;
        self.settings.damage = share.damage;
        if self.menu_id() != MenuId::Lobby {
            return;
        }
        self.show_lobby_game();
        if continued {
            self.continue_lobby();
        }
    }

    /// This machine leaves its session, for the main menu: a race left, the others race on.
    pub fn quit_session(&mut self) {
        if self.networked() {
            self.leave_session();
            self.enter(MenuId::Main);
        }
    }

    /// Where the host's players are: machines join only while they are in the lobby.
    #[must_use]
    pub fn stage(&self) -> Stage {
        self.net.room.stage
    }

    /// A race over: the host's lobby again, nobody in the car menu.
    pub(crate) fn race_over(&mut self) {
        if self.net.role == Role::Host {
            self.net.room.stage = Stage::Lobby;
        }
    }

    /// The host is gone or threw this machine out: the sessions again.
    pub fn session_over(&mut self) {
        if self.networked() {
            self.net.role = Role::Alone;
            self.enter(MenuId::Sessions);
        }
    }

    /// The team numbers from the words, an untyped one the player's name, by the original's rules
    /// (`teams::numbers`).
    fn number_teams(&mut self) {
        if self.net.role != Role::Host {
            return;
        }
        let players: Vec<&mut Player> = self.net.room.players.iter_mut().flatten().collect();
        let names: Vec<&str> = players.iter().map(|p| p.name.as_str()).collect();
        let words: Vec<&str> = (players.iter())
            .map(|p| match p.seat.word.as_str() {
                "" => p.name.as_str(),
                word => word,
            })
            .collect();
        let numbers = crate::teams::numbers(&words, &names);
        for (player, team) in players.into_iter().zip(numbers) {
            player.team = team;
        }
    }

    /// The players' rows from the room: every player's name and ready box, its message if meant for
    /// this machine, its team; this machine's own rows to change.
    pub(crate) fn show_room(&mut self) {
        if self.menu_id() == MenuId::Lobby {
            self.show_key();
        }
        if !self.networked() || self.menu_id() != MenuId::Lobby {
            return;
        }
        let editing = self.editing.as_ref().map(|edit| edit.option);
        let room = self.net.room.clone();
        let players = self.lobby.centre == Centre::Players;
        for row in 0..options::ROWS {
            let player = room.players[row].as_ref().filter(|_| players);
            let own = room.mine.contains(&(row as u8));
            let state = |own_state: OptionState| match (player, own) {
                (None, _) => OptionState::Hidden,
                (Some(_), true) => own_state,
                (Some(_), false) => OptionState::Disabled,
            };
            self.set_state(options::READY + row, state(OptionState::Selectable));
            self.set_state(options::MESSAGES + row, state(OptionState::Selectable));
            self.set_state(options::TEAMS + row, state(OptionState::Selectable));
            let name = if player.is_some() {
                OptionState::Selectable
            } else {
                OptionState::Hidden
            };
            self.set_state(options::NAMES + row, name);
            let Some(player) = player else {
                continue;
            };

            self.poly[TEAM_POLY + row] = i32::from(player.team);
            if let OptionKind::CheckBox { checked, .. } =
                &mut self.option_mut(options::READY + row).kind
            {
                *checked = player.seat.ready;
            }
            let chosen = room.to.contains(row);
            let name = self.option_mut(options::NAMES + row);
            name.label.text = player.name.clone() + if chosen { RECIPIENT_MARK } else { "" };

            let shown = own || player.seat.to.reach(&room.mine);
            if editing != Some(options::MESSAGES + row)
                && let OptionKind::EditBox(text) =
                    &mut self.option_mut(options::MESSAGES + row).kind
            {
                text.text = if shown {
                    player.seat.message.clone()
                } else {
                    String::new()
                };
            }
        }
    }

    /// The internet host's key is in the clipboard.
    pub fn key_copied(&mut self) {
        self.net.key = HostKey::Copied;
        self.show_room();
    }

    /// COPY AGAIN: the game copies the key and says so again.
    pub(crate) fn copy_key(&mut self) {
        self.net.requests.push(NetRequest::CopyKey);
    }

    /// Whether the key is told: an internet host's players' centre, its last rows empty.
    fn key_told(&self) -> bool {
        self.menu_id() == MenuId::Lobby
            && self.net.role == Role::Host
            && self.net.transport == Transport::Internet
            && self.lobby.centre == Centre::Players
            && self.net.room.players[KEY_ROWS].iter().all(Option::is_none)
    }

    /// COPY AGAIN, once the key is copied.
    fn show_key(&mut self) {
        let state = if self.key_told() && self.net.key == HostKey::Copied {
            OptionState::Selectable
        } else {
            OptionState::Hidden
        };
        self.set_state(options::COPY_KEY, state);
    }

    /// COPY AGAIN's outline, while it shows.
    pub(crate) fn key_spans(&self, menu: MenuId) -> Vec<Span> {
        let mut spans = Vec::new();
        if menu == MenuId::Lobby && self.option(options::COPY_KEY).state == OptionState::Selectable
        {
            let Frame {
                top,
                bottom,
                left,
                right,
            } = COPY_FRAME;
            crate::focus::outline(
                left,
                top,
                right - left,
                bottom - top,
                COPY_GREEN,
                &mut spans,
            );
        }
        spans
    }

    /// The key's lines, in the names' font, centred on their lines.
    pub(crate) fn key_texts(&self, menu: MenuId) -> Vec<TextDraw> {
        if menu != MenuId::Lobby || !self.key_told() {
            return Vec::new();
        }
        let words = crate::sessions::words(self.settings.language);
        let lines = match self.net.key {
            HostKey::Fetching => vec![(words.getting_key, KEY_LINES[0])],
            HostKey::Copied => vec![
                (words.key_copied, KEY_LINES[0]),
                (words.send_key, KEY_LINES[1]),
                (
                    words.copy_again,
                    i32::midpoint(COPY_FRAME.top, COPY_FRAME.bottom),
                ),
            ],
        };
        let font = FontId(usize::from(self.option(options::NAMES).label.font));
        lines
            .into_iter()
            .map(|(text, y)| {
                let (width, height) = self
                    .fonts
                    .get(font)
                    .measure(text.as_bytes(), TextSize::Full);
                TextDraw {
                    font,
                    size: TextSize::Full,
                    x: KEY_MIDDLE - width / 2,
                    y: y + height / 2,
                    text: text.to_owned(),
                    tint: UNTINTED,
                }
            })
            .collect()
    }

    /// A client sees the host's game and changes none of it: only its rows and QUIT.
    pub(crate) fn show_lobby_game(&mut self) {
        self.show_lobby_settings();
        self.show_room();
        for option in (0..=options::POINTS)
            .chain(options::STEPS)
            .chain(options::DIFFICULTY)
            .chain(options::DAMAGE)
            .chain([
                options::NEW,
                options::CONTINUE,
                options::REVERSE,
                options::ARROW,
            ])
            .chain(options::BOXES..options::BOXES + options::PER_PAGE)
            .chain(options::RACES..options::RACES + options::PER_PAGE)
        {
            if self.option(option).state != OptionState::Hidden {
                self.set_state(option, OptionState::Disabled);
            }
        }
    }

    /// `MJ_OK_POUR_JOUER` (117) in a session: the row's player ready, or not.
    pub(crate) fn toggle_own_ready(&mut self, row: usize) {
        if let Some(seat) = self.own_seat(row) {
            seat.ready = !seat.ready;
        }
        self.show_room();
    }

    /// `MJ_NOM_COMMUNICATION` (118): a name chosen as a recipient, or not. The host's M ticked (its
    /// ready box, option 53: images M and X), another machine's name is thrown out instead; M
    /// clears and takes the focus.
    pub(crate) fn click_name(&mut self, row: usize) {
        let own = self.net.room.mine.contains(&(row as u8));
        let role = self.net.role;
        let m = self.own_seat(HOST_ROW).filter(|seat| seat.ready);
        match (role, m, own) {
            (Role::Host, Some(seat), false) => {
                seat.ready = false;
                self.net.requests.push(NetRequest::Kick(row as u8));
                self.focus_on(options::READY + HOST_ROW);
            }
            (_, _, true) => {}
            (_, _, false) => self.net.room.to.toggle(row),
        }
        self.show_room();
    }

    /// A message typed in a session: the row's player's line, to the chosen recipients.
    pub(crate) fn say(&mut self, row: usize, text: &str) {
        let to = self.net.room.to;
        if let Some(seat) = self.own_seat(row) {
            text.clone_into(&mut seat.message);
            seat.to = to;
        }
        self.show_room();
    }

    /// `MJ_CHANGE_PASSWORD` (226): the row's team word, typed in its message box with the focus
    /// there; not while the row is ready.
    pub(crate) fn type_word(&mut self, row: usize) {
        if self.own_seat(row).is_none_or(|seat| seat.ready) {
            return;
        }
        let option = options::MESSAGES + row;
        let OptionKind::EditBox(edit) = &self.option(option).kind else {
            return;
        };
        let (before, length) = (edit.text.clone(), edit.length);
        self.focus_on(option);
        self.start_typing(Edit::new(
            option,
            Purpose::TeamWord(row),
            String::new(),
            before,
            usize::try_from(length).unwrap_or(1),
            Filter::Text,
        ));
    }

    /// A team word typed: kept unless empty; the box shows its line again, the button takes the
    /// focus back.
    pub(crate) fn typed_word(&mut self, row: usize, edit: &Edit, ending: Ending) {
        if ending == Ending::Kept
            && !edit.text.is_empty()
            && let Some(seat) = self.own_seat(row)
        {
            seat.word.clone_from(&edit.text);
        }
        if let OptionKind::EditBox(text) = &mut self.option_mut(edit.option).kind {
            text.text.clone_from(&edit.before);
        }
        self.focus_on(options::TEAMS + row);
        self.number_teams();
        self.show_room();
    }

    /// − and +: the host's countdown, 0 to 100 seconds.
    pub(crate) fn step_countdown(&mut self, step: i8) {
        let room = &mut self.net.room;
        room.countdown = room
            .countdown
            .saturating_add_signed(step)
            .min(MOST_COUNTDOWN);
    }

    /// The host may continue when every other machine's players are ready (manual).
    pub(crate) fn others_ready(&self) -> bool {
        let room = &self.net.room;
        room.players.iter().enumerate().all(|(slot, player)| {
            room.mine.contains(&(slot as u8))
                || player.as_ref().is_none_or(|player| player.seat.ready)
        })
    }

    /// The countdown's seconds, centred under − and +.
    pub(crate) fn countdown_text(&self, menu: MenuId) -> Option<TextDraw> {
        if menu != MenuId::Lobby || !self.networked() {
            return None;
        }
        let text = self.net.room.countdown.to_string();
        let (width, height) = self
            .fonts
            .get(COUNTDOWN_FONT)
            .measure(text.as_bytes(), TextSize::Full);
        Some(TextDraw {
            font: COUNTDOWN_FONT,
            size: TextSize::Full,
            x: COUNTDOWN_AT.0 - width / 2,
            y: COUNTDOWN_AT.1 + height / 2,
            text,
            tint: UNTINTED,
        })
    }

    fn own_seat(&mut self, row: usize) -> Option<&mut Seat> {
        let room = &mut self.net.room;
        if !room.mine.contains(&(row as u8)) {
            return None;
        }
        room.players[row].as_mut().map(|player| &mut player.seat)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::front_end::Action;
    use crate::navigation::tests::{click, unreached};
    use crate::sessions::tests::{internet_sessions, row, sessions, type_text};

    const CREATE: usize = 8;
    const HOST: u8 = 0;
    const CLIENT: u8 = 1;
    const THIRD: u8 = 2;

    /// A host with a client on slot 1 and a third player on 2, the client up to date.
    pub(crate) fn session() -> Option<(FrontEnd, FrontEnd)> {
        let mut host = sessions()?;
        click(&mut host, CREATE);
        type_text(&mut host, "Sunday");
        assert_eq!(host.role(), Role::Host);

        let mut client = sessions()?;
        client.set_sessions(vec![row(1, "Sunday")]);
        click(&mut client, 0);
        client.joined(vec![CLIENT]);
        assert_eq!(client.menu_id(), MenuId::Lobby);

        let roster = [(HOST, "Ann"), (CLIENT, "Bob"), (THIRD, "Cid")];
        let roster: Vec<(u8, String)> = roster.iter().map(|&(k, n)| (k, n.into())).collect();
        host.set_roster(&roster);
        sync(&mut host, &mut client);
        Some((host, client))
    }

    /// Where Down leads from the host's message.
    fn down_from_message(fe: &mut FrontEnd) -> usize {
        fe.focus_on(options::MESSAGES);
        fe.step(Action::Down);
        fe.focus
    }

    /// The lobby's texts.
    fn texts(fe: &FrontEnd) -> Vec<String> {
        fe.lobby_texts(MenuId::Lobby)
            .into_iter()
            .map(|t| t.text)
            .collect()
    }

    /// *Port:* an internet host is told of its key: fetched, then copied, with a button to copy
    /// it again. A LAN host has none.
    #[test]
    fn the_internet_host_is_told_of_its_key() {
        let Some((lan, _)) = session() else {
            return;
        };
        assert_eq!(state(&lan, options::COPY_KEY), OptionState::Hidden);

        let Some(mut host) = internet_sessions() else {
            return;
        };
        click(&mut host, CREATE);
        type_text(&mut host, "Sunday");
        host.take_net_requests();
        let words = crate::sessions::words(open_pod_data::Language::English);
        assert!(texts(&host).contains(&words.getting_key.to_owned()));
        assert_eq!(state(&host, options::COPY_KEY), OptionState::Hidden);
        // Hidden, it is passed by: OFF chosen, GLOBAL, as without it.
        assert_eq!(down_from_message(&mut host), options::DAMAGE[1]);

        host.key_copied();
        let shown = texts(&host);
        for text in [words.key_copied, words.send_key, words.copy_again] {
            assert!(shown.contains(&text.to_owned()), "{text}");
        }
        assert_eq!(state(&host, options::COPY_KEY), OptionState::Selectable);
        assert_eq!(unreached(&mut host), [] as [usize; 0]);
        assert_eq!(down_from_message(&mut host), options::COPY_KEY);
        host.step(Action::Up);
        assert_eq!(host.focus, options::MESSAGES);
        click(&mut host, options::COPY_KEY);
        assert_eq!(host.take_net_requests(), [NetRequest::CopyKey]);
    }

    /// The key's lines fit the centre in every language.
    #[test]
    fn the_key_words_fit_the_centre() {
        let Some((host, _)) = session() else {
            return;
        };
        let font = FontId(usize::from(host.option(options::NAMES).label.font));
        for language in open_pod_data::Language::ALL {
            let words = crate::sessions::words(language);
            for text in [
                words.getting_key,
                words.key_copied,
                words.send_key,
                words.copy_again,
            ] {
                let (width, _) = host
                    .fonts
                    .get(font)
                    .measure(text.as_bytes(), TextSize::Full);
                assert!(width <= 270, "{text}: {width}");
            }
        }
    }

    /// A session's race takes every computer driver, whatever the Options say.
    #[test]
    fn a_session_races_every_computer_driver() {
        let Some((mut host, _)) = session() else {
            return;
        };
        host.settings.opponents = 0;
        assert_eq!(
            host.race_choice().options.opponents,
            crate::handlers::ALL_OPPONENTS
        );
    }

    /// *Port:* the arrows reach whatever host and client can choose.
    #[test]
    fn the_arrows_reach_the_rows() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        assert_eq!(unreached(&mut host), [] as [usize; 0]);
        assert_eq!(unreached(&mut client), [] as [usize; 0]);
    }

    /// The datagrams' round: the client's rows to the host, the host's lobby back.
    fn sync(host: &mut FrontEnd, client: &mut FrontEnd) {
        host.set_seats(&[CLIENT], client.seats());
        client.set_lobby(host.lobby_share());
    }

    fn state(fe: &FrontEnd, option: usize) -> OptionState {
        fe.option(option).state
    }

    fn message(fe: &FrontEnd, slot: u8) -> String {
        match &fe.option(options::MESSAGES + usize::from(slot)).kind {
            OptionKind::EditBox(edit) => edit.text.clone(),
            _ => panic!("not a box"),
        }
    }

    /// The client sees the host's game and every row, changes only its own, and leaves the
    /// game alone.
    #[test]
    fn a_client_sees_the_hosts_lobby() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        click(&mut host, options::CHAMPIONSHIP);
        sync(&mut host, &mut client);
        assert_eq!(client.lobby.game, LobbyGame::Championship);
        assert_eq!(client.lobby.races, host.lobby.races);
        assert_eq!(client.option(options::NAMES).label.text, "Ann");
        for option in [options::CHAMPIONSHIP, options::CONTINUE, options::BOXES] {
            assert_eq!(
                state(&client, option),
                OptionState::Disabled,
                "option {option}"
            );
        }
        assert_eq!(state(&client, options::READY), OptionState::Disabled);
        assert_eq!(state(&client, options::READY + 1), OptionState::Selectable);
        assert_eq!(state(&client, options::READY + 3), OptionState::Hidden);

        click(&mut client, options::SINGLE);
        assert_eq!(client.lobby.game, LobbyGame::Championship);
    }

    /// CONTINUE waits for every other machine's players; then both go to the cars.
    #[test]
    fn continue_waits_for_the_others() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        click(&mut host, options::CHAMPIONSHIP);
        assert_eq!(state(&host, options::CONTINUE), OptionState::Disabled);

        click(&mut client, options::READY + usize::from(CLIENT));
        sync(&mut host, &mut client);
        assert_eq!(
            state(&host, options::CONTINUE),
            OptionState::Disabled,
            "Cid is not"
        );
        host.set_roster(&[(HOST, "Ann".into()), (CLIENT, "Bob".into())]);
        assert_eq!(state(&host, options::CONTINUE), OptionState::Selectable);
        assert!(matches!(
            host.option(options::READY + 1).kind,
            OptionKind::CheckBox { checked: true, .. }
        ));

        click(&mut host, options::CONTINUE);
        assert_eq!(host.menu_id(), MenuId::Cars);
        client.set_lobby(host.lobby_share());
        assert_eq!(client.menu_id(), MenuId::Cars);
    }

    /// A line goes to everybody, or to the names chosen; others see an empty box.
    #[test]
    fn messages_reach_their_recipients() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        let say = |client: &mut FrontEnd, text| {
            click(client, options::MESSAGES + usize::from(CLIENT));
            type_text(client, text);
        };
        say(&mut client, "hi");
        sync(&mut host, &mut client);
        assert_eq!(message(&host, CLIENT), "hi");

        click(&mut client, options::NAMES + usize::from(THIRD));
        assert_eq!(client.option(options::NAMES + 2).label.text, "Cid <");
        say(&mut client, "psst");
        sync(&mut host, &mut client);
        assert_eq!(message(&host, CLIENT), "");
        assert_eq!(message(&client, CLIENT), "psst");
    }

    /// Four players: one pair typing the same word is a team, the other two the other; the host
    /// numbers them, nobody sees the words.
    #[test]
    fn the_same_word_makes_a_team() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        let roster = [(HOST, "Ann"), (CLIENT, "Bob"), (THIRD, "Cid"), (3, "Dan")];
        host.set_roster(&roster.map(|(k, n)| (k, n.into())));
        let word = |fe: &mut FrontEnd, slot: u8, text| {
            click(fe, options::TEAMS + usize::from(slot));
            type_text(fe, text);
        };
        word(&mut host, HOST, "red");
        word(&mut client, CLIENT, "red");
        sync(&mut host, &mut client);
        let teams = |fe: &FrontEnd| fe.poly[TEAM_POLY..TEAM_POLY + 4].to_vec();
        assert_eq!(teams(&client), [1, 1, 2, 2]);
        assert_eq!(teams(&host), [1, 1, 2, 2]);

        word(&mut client, CLIENT, "blue");
        sync(&mut host, &mut client);
        assert_eq!(teams(&client), [0; 4], "no pair alike");
        assert_eq!(message(&client, CLIENT), "", "the box shows its line again");
        let share = host.lobby_share();
        assert!(
            share
                .players
                .iter()
                .flatten()
                .all(|p| p.seat.word.is_empty())
        );
    }

    /// The team button asks for the word in the row's message box: the focus there while typing,
    /// back on the button after, the line shown again; not while the row is ready.
    #[test]
    fn the_team_word_is_typed_in_the_message_box() {
        let Some((_, mut client)) = session() else {
            return;
        };
        let (team, box_) = (
            options::TEAMS + usize::from(CLIENT),
            options::MESSAGES + usize::from(CLIENT),
        );
        click(&mut client, box_);
        type_text(&mut client, "hi");
        click(&mut client, team);
        assert_eq!(client.focus, box_);
        type_text(&mut client, "red");
        assert_eq!(client.focus, team);
        assert_eq!(message(&client, CLIENT), "hi");

        click(&mut client, options::READY + usize::from(CLIENT));
        click(&mut client, team);
        assert!(client.editing.is_none(), "ready: no word");
    }

    /// M, the host's box (its X ticked), then a name: the host throws that machine out; M clears
    /// and takes the focus. Unticked, a name is a recipient.
    #[test]
    fn the_host_kicks_with_m() {
        let Some((mut host, _)) = session() else {
            return;
        };
        let m = options::READY + usize::from(HOST);
        let ticked = |fe: &FrontEnd| matches!(fe.option(m).kind, OptionKind::CheckBox { checked, .. } if checked);
        host.take_net_requests();
        click(&mut host, options::NAMES + usize::from(HOST));
        click(&mut host, options::NAMES + usize::from(THIRD));
        assert_eq!(host.take_net_requests(), [], "the own name arms nothing");

        click(&mut host, m);
        assert!(ticked(&host));
        click(&mut host, options::NAMES + usize::from(THIRD));
        assert_eq!(host.take_net_requests(), [NetRequest::Kick(THIRD)]);
        assert!(!ticked(&host));
        assert_eq!(host.focus, m);
    }

    /// − and +: the host's seconds, 0 to 100, shown on both.
    #[test]
    fn the_countdown_is_the_hosts() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        assert_eq!(state(&host, options::STEPS[1]), OptionState::Selectable);
        click(&mut host, options::STEPS[1]);
        click(&mut host, options::STEPS[1]);
        sync(&mut host, &mut client);
        let text = client.countdown_text(MenuId::Lobby).map(|t| t.text);
        assert_eq!(text.as_deref(), Some("32"));
        assert_eq!(state(&client, options::STEPS[0]), OptionState::Disabled);
        for _ in 0..40 {
            click(&mut host, options::STEPS[0]);
        }
        assert_eq!(host.net.room.countdown, 0);
    }

    /// Back in the lobby after a race, a client waits for the host's next CONTINUE: the
    /// stage left from the race before does not send it to the cars.
    #[test]
    fn only_a_new_continue_opens_the_cars() {
        let Some((mut host, mut client)) = session() else {
            return;
        };
        host.set_roster(&[(HOST, "Ann".into()), (CLIENT, "Bob".into())]);
        click(&mut host, options::CHAMPIONSHIP);
        click(&mut client, options::READY + usize::from(CLIENT));
        sync(&mut host, &mut client);
        let stale = {
            click(&mut host, options::CONTINUE);
            host.lobby_share()
        };
        client.set_lobby(stale.clone());
        assert_eq!(client.menu_id(), MenuId::Cars);

        client.enter(MenuId::Lobby);
        client.set_lobby(stale);
        assert_eq!(client.menu_id(), MenuId::Lobby, "the race before's");
        host.race_over();
        client.set_lobby(host.lobby_share());
        host.net.room.stage = Stage::Cars;
        client.set_lobby(host.lobby_share());
        assert_eq!(client.menu_id(), MenuId::Cars);
    }

    /// A machine that leaves its race leaves the session, for the main menu.
    #[test]
    fn a_race_left_leaves_the_session() {
        let Some((_, mut client)) = session() else {
            return;
        };
        client.take_net_requests();
        client.quit_session();
        assert_eq!(client.take_net_requests(), [NetRequest::Leave]);
        assert_eq!(
            (client.menu_id(), client.role()),
            (MenuId::Main, Role::Alone)
        );
    }

    /// Thrown out or left alone: the sessions again.
    #[test]
    fn a_session_over_returns_to_the_sessions() {
        let Some((_, mut client)) = session() else {
            return;
        };
        client.session_over();
        assert_eq!(
            (client.menu_id(), client.role()),
            (MenuId::Sessions, Role::Alone)
        );
    }
}
