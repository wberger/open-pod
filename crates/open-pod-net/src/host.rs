// SPDX-License-Identifier: GPL-3.0-or-later
//! The two ends of a session, polled once a frame.
//!
//! ```text
//!  Host                                  Client
//!   Announce ──▶ LAN, once a second       Join { names, data } ──▶ host, every half second
//!   Welcome { slots } / Refused  ◀──────  … until answered
//! ```
//!
//! A joiner whose game data differs from the host's (`GameData::network_digest`) is
//! refused: their races would not stay in lockstep.
//!
//! Both hand on every other message to the game. A machine silent for [`GONE_AFTER`] has
//! left: a client its seats, a host its session.

use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use crate::link::Link;
use crate::protocol::Message;
use crate::roster::{Refusal, Roster};

/// How often a host announces itself.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(1);
/// How often a client asks again.
const JOIN_EVERY: Duration = Duration::from_millis(500);
/// Silence that means a machine has gone, µs (the original's 75 s).
pub const GONE_AFTER: u64 = 5_000_000;

/// A message from a peer: who sent it, and what.
pub type Received = (SocketAddr, Message);

/// The session's host: its link, its roster, its name.
#[derive(Debug)]
pub struct Host {
    link: Link,
    roster: Roster,
    name: String,
    /// The digest of the game data a race reads: a joiner's must be the same.
    data: u64,
    announced: Option<Instant>,
}

impl Host {
    /// A session called `name`, its own humans `names` seated first, on game data of digest
    /// `data`.
    #[must_use]
    pub fn new(link: Link, name: String, names: &[String], data: u64) -> Self {
        Self {
            link,
            roster: Roster::new(names),
            name,
            data,
            announced: None,
        }
    }

    /// Who drives which slots.
    #[must_use]
    pub fn roster(&self) -> &Roster {
        &self.roster
    }

    /// The link, for sending.
    #[must_use]
    pub fn link(&self) -> &Link {
        &self.link
    }

    /// Announces itself to `announce` once a second (the LAN's [`crate::broadcast`]),
    /// answers joins, and hands on the other messages.
    pub fn poll(&mut self, announce: SocketAddr) -> io::Result<Vec<Received>> {
        if self
            .announced
            .is_none_or(|at| at.elapsed() >= ANNOUNCE_EVERY)
        {
            self.announced = Some(Instant::now());
            let players = self.roster.players().len() as u8;
            let name = self.name.clone();
            // A LAN without broadcast still lets the host play; it is just not listed.
            if let Err(error) = self
                .link
                .send(announce, &Message::Announce { name, players })
            {
                log_once(&error);
            }
        }
        let mut others = Vec::new();
        for (from, message) in self.link.poll()? {
            match message {
                Message::Join { names, data } => {
                    let joined = if data == self.data {
                        self.roster.join(from, &names)
                    } else {
                        Err(Refusal::Data)
                    };
                    let answer = match joined {
                        Ok(slots) => Message::Welcome { slots },
                        Err(refusal) => Message::Refused(refusal),
                    };
                    self.link.send(from, &answer)?;
                }
                Message::Leave => {
                    self.roster.leave(from);
                }
                other => others.push((from, other)),
            }
        }
        for gone in self.link.silent(GONE_AFTER) {
            self.roster.leave(gone);
        }
        Ok(others)
    }

    /// The race begins: no machine joins any more.
    pub fn close_doors(&mut self) {
        self.roster.doors = crate::roster::Doors::Closed;
    }

    /// The race is over: machines may join again.
    pub fn open_doors(&mut self) {
        self.roster.doors = crate::roster::Doors::Open;
    }

    /// Throws out the machine driving `slot`, unless it is the host's own.
    pub fn kick(&mut self, slot: u8) -> io::Result<()> {
        let Some(addr) = self.roster.driver(slot) else {
            return Ok(());
        };
        self.roster.leave(addr);
        self.link.send(addr, &Message::Refused(Refusal::Kicked))
    }

    /// Sends every machine to the joined ones: the lobby, or the race's messages.
    pub fn send_all(&self, message: &Message) -> io::Result<()> {
        for addr in self.roster.members().iter().filter_map(|m| m.addr) {
            self.link.send(addr, message)?;
        }
        Ok(())
    }

    /// Tells the joined machines the session is over.
    pub fn close(&self) -> io::Result<()> {
        self.send_all(&Message::Leave)
    }
}

fn log_once(error: &io::Error) {
    static LOGGED: std::sync::Once = std::sync::Once::new();
    LOGGED.call_once(|| log::warn!("not announced: {error}"));
}

/// Where a client's join stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joining {
    /// Asked, no answer yet.
    Asking,
    /// Seated: its humans' slots.
    Seated(Vec<u8>),
    /// Turned away, or thrown out.
    Refused(Refusal),
    /// The host closed the session, or went silent.
    Gone,
}

/// A machine joining, or in, a host's session.
#[derive(Debug)]
pub struct Client {
    link: Link,
    host: SocketAddr,
    names: Vec<String>,
    /// The digest of this machine's game data, for the host to compare.
    data: u64,
    joining: Joining,
    asked: Option<Instant>,
}

impl Client {
    /// Asks the host at `host` to seat the humans `names`, on game data of digest `data`.
    #[must_use]
    pub fn new(link: Link, host: SocketAddr, names: Vec<String>, data: u64) -> Self {
        Self {
            link,
            host,
            names,
            data,
            joining: Joining::Asking,
            asked: None,
        }
    }

    /// Where the join stands.
    #[must_use]
    pub fn joining(&self) -> &Joining {
        &self.joining
    }

    /// The host's address.
    #[must_use]
    pub fn host(&self) -> SocketAddr {
        self.host
    }

    /// The link, for sending.
    #[must_use]
    pub fn link(&self) -> &Link {
        &self.link
    }

    /// Asks again until answered; takes the answer; hands on the host's other messages.
    pub fn poll(&mut self) -> io::Result<Vec<Received>> {
        if self.joining == Joining::Asking && self.asked.is_none_or(|at| at.elapsed() >= JOIN_EVERY)
        {
            self.asked = Some(Instant::now());
            let names = self.names.clone();
            let data = self.data;
            self.link.send(self.host, &Message::Join { names, data })?;
        }
        let mut others = Vec::new();
        for (from, message) in self.link.poll()? {
            if from != self.host {
                continue;
            }
            match message {
                Message::Welcome { slots } => self.joining = Joining::Seated(slots),
                Message::Refused(refusal) => self.joining = Joining::Refused(refusal),
                Message::Leave => self.joining = Joining::Gone,
                other => others.push((from, other)),
            }
        }
        if self.link.silent(GONE_AFTER).contains(&self.host) {
            self.joining = Joining::Gone;
        }
        Ok(others)
    }

    /// Sends the host a message.
    pub fn send(&self, message: &Message) -> io::Result<()> {
        self.link.send(self.host, message)
    }

    /// Tells the host this machine leaves.
    pub fn leave(&self) -> io::Result<()> {
        self.send(&Message::Leave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::Browser;
    use std::thread::sleep;

    const LOOPBACK: &str = "127.0.0.1:0";
    /// The game data's digest.
    const DATA: u64 = 0x5EED;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    /// A host announces itself to a browser, and seats a client that asks: slot 1, after its
    /// own player.
    #[test]
    fn a_client_is_seated() {
        let mut browser = Browser::bind(LOOPBACK).expect("bind");
        let lan = browser.local_addr().expect("addr");
        let mut host = Host::new(
            Link::bind(LOOPBACK).expect("bind"),
            "Sunday".into(),
            &names(&["Ann"]),
            DATA,
        );
        let to_host = host.link().local_addr().expect("addr");
        let mut client = Client::new(
            Link::bind(LOOPBACK).expect("bind"),
            to_host,
            names(&["Bob"]),
            DATA,
        );

        for _ in 0..1000 {
            host.poll(lan).expect("poll");
            client.poll().expect("poll");
            if client.joining() != &Joining::Asking {
                break;
            }
            sleep(Duration::from_millis(1));
        }
        assert_eq!(client.joining(), &Joining::Seated(vec![1]));
        assert_eq!(host.roster().players()[1], (1, "Bob".to_owned()));

        let sessions = browser.poll().expect("poll");
        assert_eq!(sessions[0].addr, to_host);
        assert_eq!(sessions[0].name, "Sunday");
    }

    /// Polls both until `done`, a second at most.
    fn exchange(host: &mut Host, client: &mut Client, done: impl Fn(&Host, &Client) -> bool) {
        let lan = SocketAddr::from(([127, 0, 0, 1], 9));
        for _ in 0..1000 {
            host.poll(lan).expect("poll");
            client.poll().expect("poll");
            if done(host, client) {
                return;
            }
            sleep(Duration::from_millis(1));
        }
        panic!("not done");
    }

    fn seated() -> (Host, Client) {
        let mut host = Host::new(
            Link::bind(LOOPBACK).expect("bind"),
            "S".into(),
            &names(&["A"]),
            DATA,
        );
        let to_host = host.link().local_addr().expect("addr");
        let mut client = Client::new(
            Link::bind(LOOPBACK).expect("bind"),
            to_host,
            names(&["B"]),
            DATA,
        );
        exchange(&mut host, &mut client, |_, c| {
            c.joining() != &Joining::Asking
        });
        (host, client)
    }

    /// A machine with other game data is refused, and not seated.
    #[test]
    fn other_game_data_is_refused() {
        let mut host = Host::new(
            Link::bind(LOOPBACK).expect("bind"),
            "S".into(),
            &names(&["A"]),
            DATA,
        );
        let to_host = host.link().local_addr().expect("addr");
        let mut client = Client::new(
            Link::bind(LOOPBACK).expect("bind"),
            to_host,
            names(&["B"]),
            DATA + 1,
        );
        exchange(&mut host, &mut client, |_, c| {
            c.joining() != &Joining::Asking
        });
        assert_eq!(client.joining(), &Joining::Refused(Refusal::Data));
        assert_eq!(host.roster().players().len(), 1);
    }

    /// A kicked client hears why; a leaving one frees its slot; a closing host is gone.
    #[test]
    fn clients_are_kicked_leave_and_see_the_host_go() {
        let (mut host, mut client) = seated();
        host.kick(1).expect("kick");
        assert_eq!(host.roster().players().len(), 1);
        exchange(&mut host, &mut client, |_, c| {
            c.joining() == &Joining::Refused(Refusal::Kicked)
        });

        let (mut host, mut client) = seated();
        client.leave().expect("leave");
        exchange(&mut host, &mut client, |h, _| {
            h.roster().players().len() == 1
        });

        let (mut host, mut client) = seated();
        host.close().expect("close");
        exchange(&mut host, &mut client, |_, c| c.joining() == &Joining::Gone);
    }
}
