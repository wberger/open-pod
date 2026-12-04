// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's network: the sockets behind the front end's requests (`open_pod_menu::NetRequest`).
//!
//! ```text
//!  FrontEnd ── Browse / Host / Join / Leave / Kick ──▶ Network ── Browser, Host, Client
//!           ◀── set_sessions / joined / session_over ─           (open-pod-net)
//!  internet: Host, Client over iroh (open-pod-iroh); the host's ticket copied to the clipboard,
//!            a ticket in the clipboard listed as a session on menu 54
//!  host:   lobby_share ──▶ Lobby to every client;  Seats from each ──▶ set_seats
//!  client: seats ──▶ Seats to the host;            Lobby from it ──▶ set_lobby
//!  race:   pick ──▶ Meeting (`net_meet`) ──▶ take_start ──▶ race_frame: barrier, lockstep
//! ```

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use open_pod_iroh::{Internet, Relays, Ticket};
use open_pod_menu::{
    FrontEnd, LobbyShare, NetNotice, NetRequest, Seats, SessionRow, Stage, Transport,
};
use open_pod_net::{
    Browser, Client, Host, Joining, Link, Message, Refusal, broadcast, host_port, pack, unpack,
};

use crate::net_meet::{Meeting, Seated, decide, seat_client};
use crate::net_race::{LocalFrame, NetRace};
use crate::net_start::{NetRacer, NetStart};

/// Every interface, a free port: a session's link.
const ANY_PORT: (Ipv4Addr, u16) = (Ipv4Addr::UNSPECIFIED, 0);
/// The lobby's state goes out again this often, changed or not: a lost one does no harm.
const SHARE_EVERY: Duration = Duration::from_millis(250);
/// The clipboard is read this often while looking for a ticket.
const PASTE_EVERY: Duration = Duration::from_millis(500);
/// A ticket's session: its name is the ticket's start, as long as a typed one (menu 54's name
/// box).
const TICKET_NAME: usize = 8;
/// What every iroh ticket starts with: no name.
const TICKET_PREFIX: &str = "endpoint";

/// The name a ticket's session shows in its row.
fn ticket_name(ticket: &str) -> String {
    let own = ticket.strip_prefix(TICKET_PREFIX).unwrap_or(ticket);
    own.chars().take(TICKET_NAME).collect()
}

/// What this machine does on the network.
#[derive(Debug, Default)]
enum Part {
    #[default]
    Off,
    /// Listening for the LAN's sessions.
    Browsing(Browser),
    /// Looking for a host's ticket in the clipboard.
    Pasting(Option<String>),
    Hosting(Host),
    Joining(Client),
}

/// The game's network, polled once a menu frame.
#[derive(Debug, Default)]
pub(crate) struct Network {
    part: Part,
    /// The LAN's port (menu 53), as the settings had it at the last request.
    lan_port: u16,
    /// The state last sent, and when.
    sent: Option<(Instant, Vec<u8>)>,
    /// A race's meeting, and when its messages last went out again.
    meeting: Meeting,
    meeting_sent: Option<Instant>,
    /// An internet host's ticket, until copied.
    ticket: Option<Ticket>,
    /// The clipboard: what to copy, when it was last read.
    copy: Option<String>,
    pasted: Option<Instant>,
}

/// The digest of the game data a network race reads (`GameData::network_digest`), or why
/// there is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DataDigest {
    Of(u64),
    /// A track or car lacks its 3dfx file.
    No3dfxData,
}

impl Network {
    /// Takes the front end's requests, polls the sockets, and tells the front end what came.
    /// `digest` gives the game data's ([`DataDigest`]) when a session is asked for.
    pub(crate) fn frame(
        &mut self,
        front_end: &mut FrontEnd,
        digest: &mut impl FnMut() -> DataDigest,
    ) {
        for request in front_end.take_net_requests() {
            self.lan_port = front_end.settings().lan_port;
            // A session's race runs on the 3dfx files: without them, none.
            let data = match request {
                NetRequest::Browse | NetRequest::Host(_) | NetRequest::Join(_) => match digest() {
                    DataDigest::Of(data) => data,
                    DataDigest::No3dfxData => {
                        self.replace(Part::Off);
                        front_end.refuse_network(NetNotice::No3dfxData);
                        continue;
                    }
                },
                NetRequest::Leave | NetRequest::Kick(_) => 0,
            };
            match request {
                NetRequest::Browse => match front_end.transport() {
                    Transport::Internet => self.replace(Part::Pasting(None)),
                    Transport::Lan | Transport::None => self.replace(browse(self.lan_port)),
                },
                NetRequest::Host(name) => {
                    let names = front_end.local_names();
                    match front_end.transport() {
                        Transport::Internet => self.host_internet(name, &names, data),
                        Transport::Lan | Transport::None => {
                            self.replace(host(name, &names, data, self.lan_port));
                        }
                    }
                }
                NetRequest::Join(addr) => {
                    let names = front_end.local_names();
                    let part = match &self.part {
                        Part::Pasting(Some(ticket)) => join_internet(ticket, names, data),
                        _ => join(addr, names, data),
                    };
                    self.replace(part);
                }
                NetRequest::Leave => self.replace(Part::Off),
                NetRequest::Kick(slot) => {
                    if let Part::Hosting(host) = &mut self.part
                        && let Err(error) = host.kick(slot)
                    {
                        log::warn!("no kick: {error}");
                    }
                }
            }
        }
        if let Err(error) = self.poll(front_end) {
            log::warn!("network: {error}");
            self.replace(Part::Off);
            front_end.session_over();
        }
    }

    /// Another part; the session left, if one was on.
    fn replace(&mut self, part: Part) {
        let goodbye = match &self.part {
            Part::Hosting(host) => host.close(),
            Part::Joining(client) => client.leave(),
            Part::Off | Part::Browsing(_) | Part::Pasting(_) => Ok(()),
        };
        if let Err(error) = goodbye {
            log::warn!("no goodbye: {error}");
        }
        self.part = part;
        self.sent = None;
        self.meeting = Meeting::Off;
        self.ticket = None;
    }

    /// A session over the internet: its ticket goes to the clipboard once online.
    fn host_internet(&mut self, name: String, names: &[String], data: u64) {
        let internet = Internet::host(Relays::N0);
        let ticket = internet.ticket_handle();
        self.replace(Part::Hosting(Host::new(
            Link::over(Box::new(internet)),
            name,
            names,
            data,
        )));
        self.ticket = Some(ticket);
    }

    /// Whether the clipboard is due to be read: looking for a ticket.
    pub(crate) fn wants_paste(&mut self) -> bool {
        matches!(self.part, Part::Pasting(_)) && every_so(&mut self.pasted, PASTE_EVERY)
    }

    /// The clipboard's text: a ticket there is a session to join.
    pub(crate) fn paste(&mut self, text: Option<String>) {
        if let Part::Pasting(ticket) = &mut self.part
            && let Some(text) = text.filter(|text| Internet::is_ticket(text))
        {
            *ticket = Some(text.trim().to_owned());
        }
    }

    /// What to copy to the clipboard: the host's ticket, once.
    pub(crate) fn take_copy(&mut self) -> Option<String> {
        if let Some(ticket) = self.ticket.as_ref().and_then(Ticket::get) {
            log::info!("the ticket is in the clipboard");
            self.ticket = None;
            self.copy = Some(ticket);
        }
        self.copy.take()
    }

    /// This machine's race chosen in a session: its humans' cars for the host, and the
    /// host's own track and levels for the start.
    pub(crate) fn pick(&mut self, own: Vec<NetRacer>, start: NetStart) {
        self.meeting = Meeting::Picked {
            own,
            start,
            theirs: Vec::new(),
        };
    }

    /// The race to run, once the host has decided it: loading begins.
    pub(crate) fn take_start(&mut self) -> Option<Seated> {
        if !matches!(self.meeting, Meeting::Ready(_)) {
            return None;
        }
        let Meeting::Ready(seated) = std::mem::take(&mut self.meeting) else {
            return None;
        };
        self.meeting = Meeting::Loading {
            start: seated.start.clone(),
            loaded: Vec::new(),
        };
        Some(*seated)
    }

    /// Whether this machine's race is chosen and the session's start not yet taken.
    pub(crate) fn picked(&self) -> bool {
        matches!(self.meeting, Meeting::Picked { .. } | Meeting::Ready(_))
    }

    /// Whether every machine has loaded: the lockstep runs.
    pub(crate) fn racing(&self) -> bool {
        matches!(self.meeting, Meeting::Racing { .. })
    }

    /// The race over: the next one meets again.
    pub(crate) fn race_over(&mut self) {
        self.meeting = Meeting::Off;
    }

    /// A network race's frame: until every machine has loaded, the barrier; then the
    /// lockstep.
    pub(crate) fn race_frame(
        &mut self,
        race: &mut NetRace,
        local: LocalFrame<'_>,
    ) -> io::Result<()> {
        let again = if every(&mut self.meeting_sent) {
            Resend::Due
        } else {
            Resend::NotYet
        };
        let lan = broadcast(self.lan_port);
        let meeting = &mut self.meeting;
        match &mut self.part {
            Part::Hosting(host) => host_race_frame(host, lan, meeting, again, race, local)?,
            Part::Joining(client) => client_race_frame(client, meeting, again, race, local)?,
            Part::Off | Part::Browsing(_) | Part::Pasting(_) => {
                return Err(io::Error::other("no session"));
            }
        }
        Ok(())
    }

    fn poll(&mut self, front_end: &mut FrontEnd) -> std::io::Result<()> {
        match &mut self.part {
            Part::Off => {}
            Part::Pasting(ticket) => {
                let rows = ticket.iter().map(|ticket| SessionRow {
                    addr: SocketAddr::from(ANY_PORT),
                    name: ticket_name(ticket),
                });
                front_end.set_sessions(rows.collect());
            }
            Part::Browsing(browser) => {
                let rows = browser.poll()?.iter().map(|session| SessionRow {
                    addr: session.addr,
                    name: session.name.clone(),
                });
                front_end.set_sessions(rows.collect());
            }
            Part::Hosting(host) => poll_host(
                host,
                broadcast(self.lan_port),
                &mut self.meeting,
                &mut self.sent,
                front_end,
            )?,
            Part::Joining(client) => {
                let was = client.joining().clone();
                let received = client.poll()?;
                match client.joining().clone() {
                    Joining::Asking => {}
                    Joining::Seated(slots) => {
                        if was == Joining::Asking {
                            front_end.joined(slots.clone());
                        }
                        for (_, message) in received {
                            match message {
                                Message::Lobby(bytes) => match unpack::<LobbyShare>(&bytes) {
                                    Ok(share) => front_end.set_lobby(share),
                                    Err(error) => log::debug!("lobby: {error}"),
                                },
                                Message::Start(bytes) => {
                                    if let Meeting::Picked { .. } = self.meeting
                                        && let Ok(start) = unpack::<NetStart>(&bytes)
                                    {
                                        let seated = seat_client(start, &slots, client.host());
                                        self.meeting = Meeting::Ready(Box::new(seated));
                                    }
                                }
                                _ => {}
                            }
                        }
                        let bytes = pack(&front_end.seats());
                        if due(&mut self.sent, &bytes) {
                            client.send(&Message::Seats(bytes))?;
                        }
                        if let Meeting::Picked { own, .. } = &self.meeting
                            && every(&mut self.meeting_sent)
                        {
                            client.send(&Message::Picks(pack(own)))?;
                        }
                    }
                    Joining::Refused(refusal) => {
                        log::warn!("the host refused: {refusal:?}");
                        // Still on the sessions when asking: listening again.
                        self.part = match was {
                            Joining::Asking => browse(self.lan_port),
                            _ => Part::Off,
                        };
                        match refusal {
                            Refusal::Data => front_end.refuse_network(NetNotice::OtherData),
                            Refusal::Full | Refusal::Started | Refusal::Kicked => {
                                front_end.session_over();
                            }
                        }
                    }
                    Joining::Gone => {
                        log::warn!("the host is gone");
                        self.part = Part::Off;
                        front_end.session_over();
                    }
                }
            }
        }
        Ok(())
    }
}

/// The host's menu frame: the clients' rows and cars in, the lobby out; the race's start
/// once every machine has picked.
fn poll_host(
    host: &mut Host,
    lan: SocketAddr,
    meeting: &mut Meeting,
    sent: &mut Option<(Instant, Vec<u8>)>,
    front_end: &mut FrontEnd,
) -> io::Result<()> {
    for (from, message) in host.poll(lan)? {
        let Some(member) = host.roster().member(from) else {
            continue;
        };
        match message {
            Message::Seats(bytes) => {
                let slots: Vec<u8> = member.players.iter().map(|(slot, _)| *slot).collect();
                match unpack::<Seats>(&bytes) {
                    Ok(seats) => front_end.set_seats(&slots, seats),
                    Err(error) => log::debug!("seats from {from}: {error}"),
                }
            }
            Message::Picks(bytes) => {
                if let Meeting::Picked { theirs, .. } = &mut *meeting
                    && let Ok(picks) = unpack::<Vec<NetRacer>>(&bytes)
                {
                    theirs.retain(|(addr, _)| *addr != from);
                    theirs.push((from, picks));
                }
            }
            _ => {}
        }
    }
    if let Meeting::Picked { own, start, theirs } = &*meeting
        && let Some(seated) = decide(own, start, theirs, host.roster())
    {
        host.send_all(&Message::Start(pack(&seated.start)))?;
        *meeting = Meeting::Ready(Box::new(seated));
    }
    // Machines join in the lobby only: a joiner's missing car would hold the start.
    match front_end.stage() {
        Stage::Lobby => host.open_doors(),
        Stage::Cars => host.close_doors(),
    }
    front_end.set_roster(&host.roster().players());
    let bytes = pack(&front_end.lobby_share());
    if due(sent, &bytes) {
        host.send_all(&Message::Lobby(bytes))?;
    }
    Ok(())
}

/// Whether the meeting's messages go out again this frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Resend {
    Due,
    NotYet,
}

/// The host's race frame: the clients' loaded and inputs in; the start sent until every
/// machine has loaded, then the go and the lockstep.
fn host_race_frame(
    host: &mut Host,
    lan: SocketAddr,
    meeting: &mut Meeting,
    again: Resend,
    race: &mut NetRace,
    local: LocalFrame<'_>,
) -> io::Result<()> {
    let mut rest = Vec::new();
    for (from, message) in host.poll(lan)? {
        match (&mut *meeting, message) {
            (Meeting::Loading { loaded, .. }, Message::Loaded) => {
                if !loaded.contains(&from) {
                    loaded.push(from);
                }
            }
            (Meeting::Racing { quiet }, message @ Message::Inputs { .. }) => {
                quiet.retain(|client| *client != from);
                rest.push((from, message));
            }
            (_, message) => rest.push((from, message)),
        }
    }
    // Read after the poll: a machine gone or silent has left the roster.
    let clients: Vec<SocketAddr> = (host.roster().members().iter())
        .filter_map(|m| m.addr)
        .collect();
    race.keep_machines(&clients);
    if let Meeting::Racing { quiet } = &mut *meeting {
        quiet.retain(|client| clients.contains(client));
    }
    if let Meeting::Loading { start, loaded } = &*meeting {
        if clients.iter().all(|client| loaded.contains(client)) {
            *meeting = Meeting::Racing { quiet: clients };
        } else if again == Resend::Due {
            let bytes = pack(start);
            for client in clients.iter().filter(|c| !loaded.contains(c)) {
                host.link().send(*client, &Message::Start(bytes.clone()))?;
            }
        }
    }
    if let Meeting::Racing { quiet } = &*meeting {
        for client in quiet {
            host.link().send(*client, &Message::Go)?;
        }
        race.frame(host.link(), rest, local)?;
    }
    Ok(())
}

/// A client's race frame: the host's go starts the race; until then the loaded sent.
fn client_race_frame(
    client: &mut Client,
    meeting: &mut Meeting,
    again: Resend,
    race: &mut NetRace,
    local: LocalFrame<'_>,
) -> io::Result<()> {
    let received = client.poll()?;
    if matches!(client.joining(), Joining::Gone | Joining::Refused(_)) {
        return Err(io::Error::other("the host is gone"));
    }
    let mut rest = Vec::new();
    for (from, message) in received {
        let go = matches!(message, Message::Go | Message::Inputs { .. });
        if go && matches!(meeting, Meeting::Loading { .. }) {
            *meeting = Meeting::Racing { quiet: Vec::new() };
        }
        if !matches!(message, Message::Go) {
            rest.push((from, message));
        }
    }
    match meeting {
        Meeting::Loading { .. } if again == Resend::Due => client.send(&Message::Loaded)?,
        Meeting::Racing { .. } => {
            race.frame(client.link(), rest, local)?;
        }
        _ => {}
    }
    Ok(())
}

/// Whether `bytes` go out now: changed since last sent, or [`SHARE_EVERY`] passed.
fn due(sent: &mut Option<(Instant, Vec<u8>)>, bytes: &[u8]) -> bool {
    let due = sent
        .as_ref()
        .is_none_or(|(at, last)| last != bytes || at.elapsed() >= SHARE_EVERY);
    if due {
        *sent = Some((Instant::now(), bytes.to_vec()));
    }
    due
}

/// Whether [`SHARE_EVERY`] has passed since the last time this said so.
fn every(sent: &mut Option<Instant>) -> bool {
    every_so(sent, SHARE_EVERY)
}

/// Whether `often` has passed since the last time this said so.
fn every_so(last: &mut Option<Instant>, often: Duration) -> bool {
    let due = last.is_none_or(|at| at.elapsed() >= often);
    if due {
        *last = Some(Instant::now());
    }
    due
}

/// Listens for the sessions announced on the LAN's `port`.
fn browse(port: u16) -> Part {
    match Browser::bind((Ipv4Addr::UNSPECIFIED, port)) {
        Ok(browser) => Part::Browsing(browser),
        Err(error) => {
            log::warn!("no session list, port {port}: {error}");
            Part::Off
        }
    }
}

/// Hosts a session, on the port after the LAN's `port` if free.
fn host(name: String, names: &[String], data: u64, port: u16) -> Part {
    match Link::bind_or_any(host_port(port)) {
        Ok(link) => Part::Hosting(Host::new(link, name, names, data)),
        Err(error) => {
            log::warn!("no session: {error}");
            Part::Off
        }
    }
}

/// A client of the host the ticket names, over the internet.
fn join_internet(ticket: &str, names: Vec<String>, data: u64) -> Part {
    match Internet::join(ticket, Relays::N0) {
        Ok((internet, host)) => Part::Joining(Client::new(
            Link::over(Box::new(internet)),
            host,
            names,
            data,
        )),
        Err(error) => {
            log::warn!("no join: {error}");
            Part::Off
        }
    }
}

fn join(addr: SocketAddr, names: Vec<String>, data: u64) -> Part {
    match Link::bind(ANY_PORT) {
        Ok(link) => Part::Joining(Client::new(link, addr, names, data)),
        Err(error) => {
            log::warn!("no join: {error}");
            Part::Off
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ticket's row fits the box of a typed name (8 characters), without the word every
    /// ticket starts with.
    #[test]
    fn a_ticket_shows_its_own_start() {
        assert_eq!(ticket_name("endpointabw4qx7zk2mfa"), "abw4qx7z");
        assert_eq!(ticket_name("endpointab"), "ab");
        assert_eq!(ticket_name("other"), "other");
    }
}
