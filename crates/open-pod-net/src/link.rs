// SPDX-License-Identifier: GPL-3.0-or-later
//! A datagram socket and the machines heard on it, polled once a frame: no thread, no
//! runtime. The LAN's is UDP; another transport (the internet's) brings its own
//! [`Datagrams`].
//!
//! Pings measure each peer's round trip and its clock against ours, as NTP does:
//!
//! ```text
//!  us    sent ──────────▶            received          rtt    = received − sent
//!  peer             answered ──▶                         offset = answered − (sent + received)/2
//! ```
//!
//! The sample with the shortest round trip is kept: its offset errs least.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::Instant;

use crate::protocol::{self, Message};

/// Large enough for any message.
const DATAGRAM: usize = 1500;

/// A machine heard on the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer {
    /// Where it sends from.
    pub addr: SocketAddr,
    /// When it was last heard, on our clock.
    pub heard: u64,
    /// The shortest round trip measured, µs.
    pub rtt: Option<u64>,
    /// The latest round trip measured, µs.
    pub latest_rtt: Option<u64>,
    /// Its clock minus ours, µs, from that round trip.
    pub offset: Option<i64>,
}

/// Datagrams to and from addresses, without waiting: what a link sends through.
pub trait Datagrams: std::fmt::Debug + Send {
    /// Sends `bytes` to `to`; a lost datagram is not reported.
    fn send_to(&self, bytes: &[u8], to: SocketAddr) -> io::Result<()>;

    /// The next datagram waiting, with its sender; `None` when none waits.
    fn recv_from(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>>;

    /// The address peers reach us at.
    fn local_addr(&self) -> io::Result<SocketAddr>;
}

impl Datagrams for UdpSocket {
    fn send_to(&self, bytes: &[u8], to: SocketAddr) -> io::Result<()> {
        UdpSocket::send_to(self, bytes, to).map(drop)
    }

    fn recv_from(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        loop {
            match UdpSocket::recv_from(self, buffer) {
                Ok(received) => return Ok(Some(received)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                // Windows reports a peer's closed port on the next receive.
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        UdpSocket::local_addr(self)
    }
}

/// The socket, our clock and the peers.
#[derive(Debug)]
pub struct Link {
    socket: Box<dyn Datagrams>,
    epoch: Instant,
    peers: Vec<Peer>,
}

impl Link {
    /// A UDP link on `addr`; port 0 takes a free one.
    pub fn bind(addr: impl ToSocketAddrs) -> io::Result<Self> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        // A host announces itself to the LAN through it.
        socket.set_broadcast(true)?;
        Ok(Self::over(Box::new(socket)))
    }

    /// A UDP link on every interface at `port`, or at a free one when `port` is taken.
    pub fn bind_or_any(port: u16) -> io::Result<Self> {
        Self::bind((Ipv4Addr::UNSPECIFIED, port))
            .or_else(|_| Self::bind((Ipv4Addr::UNSPECIFIED, 0)))
    }

    /// A link through another transport.
    #[must_use]
    pub fn over(socket: Box<dyn Datagrams>) -> Self {
        Self {
            socket,
            epoch: Instant::now(),
            peers: Vec::new(),
        }
    }

    /// The address peers reach us at.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Our clock: µs since the link was made.
    #[must_use]
    pub fn now(&self) -> u64 {
        self.epoch.elapsed().as_micros() as u64
    }

    /// Sends `message` to `to`; a lost datagram is not reported.
    pub fn send(&self, to: SocketAddr, message: &Message) -> io::Result<()> {
        self.socket.send_to(&protocol::encode(message), to)
    }

    /// Asks `to` for its clock.
    pub fn ping(&self, to: SocketAddr) -> io::Result<()> {
        self.send(to, &Message::Ping { sent: self.now() })
    }

    /// Takes what arrived: answers pings, measures pongs, and hands on the other messages.
    /// Datagrams of strangers are dropped.
    pub fn poll(&mut self) -> io::Result<Vec<(SocketAddr, Message)>> {
        let mut buffer = [0; DATAGRAM];
        let mut messages = Vec::new();
        while let Some((length, from)) = self.socket.recv_from(&mut buffer)? {
            let Ok(message) = protocol::decode(&buffer[..length]) else {
                continue;
            };
            let now = self.now();
            self.heard(from, now);
            match message {
                Message::Ping { sent } => self.send(
                    from,
                    &Message::Pong {
                        sent,
                        answered: now,
                    },
                )?,
                Message::Pong { sent, answered } => self.measure(from, sent, answered, now),
                other => messages.push((from, other)),
            }
        }
        Ok(messages)
    }

    /// The peer at `addr`, if heard.
    #[must_use]
    pub fn peer(&self, addr: SocketAddr) -> Option<&Peer> {
        self.peers.iter().find(|peer| peer.addr == addr)
    }

    /// The peers not heard for longer than `micros`.
    #[must_use]
    pub fn silent(&self, micros: u64) -> Vec<SocketAddr> {
        let now = self.now();
        self.peers
            .iter()
            .filter(|peer| now.saturating_sub(peer.heard) > micros)
            .map(|peer| peer.addr)
            .collect()
    }

    fn heard(&mut self, addr: SocketAddr, now: u64) {
        match self.peers.iter_mut().find(|peer| peer.addr == addr) {
            Some(peer) => peer.heard = now,
            None => self.peers.push(Peer {
                addr,
                heard: now,
                rtt: None,
                latest_rtt: None,
                offset: None,
            }),
        }
    }

    fn measure(&mut self, addr: SocketAddr, sent: u64, answered: u64, received: u64) {
        let Some(peer) = self.peers.iter_mut().find(|peer| peer.addr == addr) else {
            return;
        };
        let Some(rtt) = received.checked_sub(sent) else {
            return;
        };
        peer.latest_rtt = Some(rtt);
        if peer.rtt.is_none_or(|best| rtt < best) {
            peer.rtt = Some(rtt);
            peer.offset = Some(answered as i64 - (sent + rtt / 2) as i64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;
    use std::time::Duration;

    const LOOPBACK: &str = "127.0.0.1:0";

    /// Polls both until `done` holds, at most a second.
    fn settle(a: &mut Link, b: &mut Link, done: impl Fn(&Link) -> bool) {
        for _ in 0..1000 {
            a.poll().expect("poll");
            b.poll().expect("poll");
            if done(a) {
                return;
            }
            sleep(Duration::from_millis(1));
        }
        panic!("not settled");
    }

    /// A free port is taken; a taken one gives way to a free one.
    #[test]
    fn a_taken_port_gives_way() {
        let held = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("bind");
        let taken = held.local_addr().expect("addr").port();
        let link = Link::bind_or_any(taken).expect("a free port");
        assert_ne!(link.local_addr().expect("addr").port(), taken);

        drop(held);
        let link = Link::bind_or_any(taken).expect("the port");
        assert_eq!(link.local_addr().expect("addr").port(), taken);
    }

    /// A ping comes back with the round trip, and the other clock: made later, it is behind by
    /// the time between, as measured on ours (a loaded machine oversleeps).
    #[test]
    fn a_ping_measures_the_round_trip_and_the_clock() {
        let mut a = Link::bind(LOOPBACK).expect("bind");
        sleep(Duration::from_millis(50));
        let before = a.now() as i64;
        let mut b = Link::bind(LOOPBACK).expect("bind");
        let after = a.now() as i64;
        let to_b = b.local_addr().expect("addr");

        a.ping(to_b).expect("ping");
        settle(&mut a, &mut b, |a| {
            a.peer(to_b).is_some_and(|p| p.rtt.is_some())
        });

        let peer = a.peer(to_b).expect("peer");
        assert!(peer.rtt.expect("rtt") < 100_000, "{peer:?}");
        assert_eq!(peer.latest_rtt, peer.rtt);
        // Off by at most half the round trip.
        let offset = peer.offset.expect("offset");
        let error = peer.rtt.expect("rtt") as i64;
        assert!(
            (-after - error..=-before + error).contains(&offset),
            "{offset} not in -{after}..=-{before} ± {error}"
        );
        // B heard A's ping.
        assert!(b.peer(a.local_addr().expect("addr")).is_some());
    }

    /// Strangers' datagrams are dropped, unheard.
    #[test]
    fn strangers_are_not_peers() {
        let mut a = Link::bind(LOOPBACK).expect("bind");
        let stranger = UdpSocket::bind(LOOPBACK).expect("bind");
        stranger
            .send_to(b"hello", a.local_addr().expect("addr"))
            .expect("send");
        sleep(Duration::from_millis(20));
        assert_eq!(a.poll().expect("poll"), []);
        assert_eq!(a.peer(stranger.local_addr().expect("addr")), None);
    }

    /// A peer goes silent once nothing came from it for the given time.
    #[test]
    fn silence_is_noticed() {
        let mut a = Link::bind(LOOPBACK).expect("bind");
        let mut b = Link::bind(LOOPBACK).expect("bind");
        let to_b = b.local_addr().expect("addr");
        a.ping(to_b).expect("ping");
        settle(&mut a, &mut b, |a| a.peer(to_b).is_some());

        assert_eq!(a.silent(1_000_000), []);
        sleep(Duration::from_millis(30));
        assert_eq!(a.silent(10_000), [to_b]);
    }
}
