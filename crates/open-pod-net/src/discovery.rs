// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding sessions on the LAN: a host broadcasts [`Message::Announce`] once a second to the
//! LAN's port ([`DISCOVERY_PORT`] unless chosen otherwise); a browser there lists whom it hears,
//! and forgets the silent.
//!
//! Only the browsing machine binds the port, so two games on one PC (one hosting, one
//! browsing) get along.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use crate::protocol::{self, Message};

/// Where browsers listen by default: the original's TCP port.
pub const DISCOVERY_PORT: u16 = 1616;
/// A session not heard for this long is gone.
pub const STALE: Duration = Duration::from_secs(3);

/// Where hosts announce: every machine of the LAN, on its `port`.
#[must_use]
pub fn broadcast(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::BROADCAST, port))
}

/// Where a host takes its link, if free, on the LAN's `port`: the next, so one firewall rule
/// (1616–1617 UDP by default) opens both.
#[must_use]
pub fn host_port(port: u16) -> u16 {
    port.wrapping_add(1)
}

/// A session heard on the LAN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The host's link: where to join.
    pub addr: SocketAddr,
    /// Its name (menu 54).
    pub name: String,
    /// Its humans.
    pub players: u8,
    heard: Instant,
}

/// Listens for announcements.
#[derive(Debug)]
pub struct Browser {
    socket: UdpSocket,
    sessions: Vec<Session>,
}

impl Browser {
    /// A browser on `addr`: every interface on the LAN's port in the game.
    pub fn bind(addr: impl ToSocketAddrs) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            sessions: Vec::new(),
        })
    }

    /// The address it listens on.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Takes the announcements that arrived, forgets the stale; the sessions heard.
    pub fn poll(&mut self) -> io::Result<&[Session]> {
        let mut buffer = [0; 512];
        loop {
            let (length, from) = match self.socket.recv_from(&mut buffer) {
                Ok(received) => received,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => continue,
                Err(e) => return Err(e),
            };
            if let Ok(Message::Announce { name, players }) = protocol::decode(&buffer[..length]) {
                self.heard(from, name, players);
            }
        }
        self.forget(STALE);
        Ok(&self.sessions)
    }

    /// Forgets the sessions not heard for `age`.
    pub fn forget(&mut self, age: Duration) {
        self.sessions
            .retain(|session| session.heard.elapsed() <= age);
    }

    fn heard(&mut self, addr: SocketAddr, name: String, players: u8) {
        let heard = Instant::now();
        let session = Session {
            addr,
            name,
            players,
            heard,
        };
        match self.sessions.iter_mut().find(|s| s.addr == addr) {
            Some(known) => *known = session,
            None => self.sessions.push(session),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Link;
    use std::thread::sleep;

    /// The port is the player's (menu 53): announcements go to it, a host takes the next.
    #[test]
    fn hosts_announce_to_the_chosen_port_and_take_the_next() {
        assert_eq!(
            broadcast(2000),
            SocketAddr::from((Ipv4Addr::BROADCAST, 2000))
        );
        assert_eq!(host_port(DISCOVERY_PORT), 1617);
    }

    /// A host's announcement lists it, at its link's address; again, it is listed once.
    #[test]
    fn an_announced_session_is_listed() {
        let mut browser = Browser::bind("127.0.0.1:0").expect("bind");
        let to = browser.local_addr().expect("addr");
        let host = Link::bind("127.0.0.1:0").expect("bind");
        let announce = Message::Announce {
            name: "POD".into(),
            players: 2,
        };
        for _ in 0..2 {
            host.send(to, &announce).expect("send");
        }
        // Other messages are not announcements.
        host.send(to, &Message::Ping { sent: 0 }).expect("send");
        sleep(Duration::from_millis(20));

        let sessions = browser.poll().expect("poll");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].addr, host.local_addr().expect("addr"));
        assert_eq!((sessions[0].name.as_str(), sessions[0].players), ("POD", 2));

        browser.forget(Duration::ZERO);
        assert_eq!(browser.poll().expect("poll"), []);
    }
}
