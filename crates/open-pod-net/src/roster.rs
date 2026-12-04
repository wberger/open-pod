// SPDX-License-Identifier: GPL-3.0-or-later
//! The host's roster: which machine drives which player slots.
//!
//! ```text
//!  slot   0      1      2      3    …  7
//!         host   host   Ann    Bob
//!         (split screen: two)  (each machine 1–2 humans, 8 in all)
//! ```
//!
//! Joining is idempotent: a machine asking again, its welcome lost, gets the same slots.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

/// The most humans in a race.
pub const MOST_PLAYERS: usize = 8;

/// Why a host turns a machine away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// Not enough free slots for its humans.
    Full,
    /// The race has begun.
    Started,
    /// Thrown out by the host (menu 51's M).
    Kicked,
    /// Its game data differs from the host's: their races would drift apart.
    Data,
}

/// Whether the host takes new machines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doors {
    /// The lobby: machines may join.
    #[default]
    Open,
    /// The race is loading or running.
    Closed,
}

/// A machine in the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Where it sends from; `None` for the host itself.
    pub addr: Option<SocketAddr>,
    /// Its humans' slots and names.
    pub players: Vec<(u8, String)>,
}

/// The session's machines, the host's first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roster {
    members: Vec<Member>,
    /// Whether new machines are taken.
    pub doors: Doors,
}

impl Roster {
    /// The host's own humans, from slot 0.
    #[must_use]
    pub fn new(names: &[String]) -> Self {
        let mut roster = Self {
            members: Vec::new(),
            doors: Doors::Open,
        };
        roster.seat(None, names);
        roster
    }

    /// The machine at `addr` joins with its humans' `names`: their slots, or why not.
    pub fn join(&mut self, addr: SocketAddr, names: &[String]) -> Result<Vec<u8>, Refusal> {
        if let Some(member) = self.member(addr) {
            return Ok(member.players.iter().map(|(slot, _)| *slot).collect());
        }
        if self.doors == Doors::Closed {
            return Err(Refusal::Started);
        }
        if self.free().len() < names.len() {
            return Err(Refusal::Full);
        }
        Ok(self.seat(Some(addr), names))
    }

    /// The machine at `addr` leaves: its slots, freed.
    pub fn leave(&mut self, addr: SocketAddr) -> Vec<u8> {
        let Some(at) = self.members.iter().position(|m| m.addr == Some(addr)) else {
            return Vec::new();
        };
        let member = self.members.remove(at);
        member.players.iter().map(|(slot, _)| *slot).collect()
    }

    /// The machine driving `slot`, unless the host's.
    #[must_use]
    pub fn driver(&self, slot: u8) -> Option<SocketAddr> {
        let member = self
            .members
            .iter()
            .find(|m| m.players.iter().any(|p| p.0 == slot));
        member.and_then(|m| m.addr)
    }

    /// The machine at `addr`.
    #[must_use]
    pub fn member(&self, addr: SocketAddr) -> Option<&Member> {
        self.members.iter().find(|m| m.addr == Some(addr))
    }

    /// The machines, the host's first.
    #[must_use]
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Every seated human, by slot.
    #[must_use]
    pub fn players(&self) -> Vec<(u8, String)> {
        let mut players: Vec<(u8, String)> = self
            .members
            .iter()
            .flat_map(|m| m.players.iter().cloned())
            .collect();
        players.sort_unstable_by_key(|(slot, _)| *slot);
        players
    }

    fn free(&self) -> Vec<u8> {
        let taken: Vec<u8> = self.players().iter().map(|(slot, _)| *slot).collect();
        (0..MOST_PLAYERS as u8)
            .filter(|slot| !taken.contains(slot))
            .collect()
    }

    fn seat(&mut self, addr: Option<SocketAddr>, names: &[String]) -> Vec<u8> {
        let slots: Vec<u8> = self.free().into_iter().take(names.len()).collect();
        self.members.push(Member {
            addr,
            players: slots.iter().copied().zip(names.iter().cloned()).collect(),
        });
        slots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([192, 168, 0, 2], port))
    }

    /// The host takes slots 0 and 1 for split screen; machines take the next free ones; asking
    /// again gives the same.
    #[test]
    fn machines_take_the_free_slots() {
        let mut roster = Roster::new(&names(&["Host", "Host 2"]));
        assert_eq!(roster.join(addr(1), &names(&["Ann"])), Ok(vec![2]));
        assert_eq!(
            roster.join(addr(2), &names(&["Bob", "Cid"])),
            Ok(vec![3, 4])
        );
        assert_eq!(roster.join(addr(1), &names(&["Ann"])), Ok(vec![2]));
        assert_eq!(roster.players().len(), 5);
        assert_eq!(roster.players()[3], (3, "Bob".to_owned()));
        assert_eq!(roster.driver(4), Some(addr(2)));
        assert_eq!(roster.driver(1), None, "the host's");
    }

    /// Eight at most; a leaver's slots are free again; a started race takes nobody.
    #[test]
    fn a_full_or_started_session_refuses() {
        let mut roster = Roster::new(&names(&["Host"]));
        for port in 1..=7 {
            assert!(roster.join(addr(port), &names(&["P"])).is_ok());
        }
        assert_eq!(roster.join(addr(8), &names(&["P"])), Err(Refusal::Full));

        assert_eq!(roster.leave(addr(3)), [3]);
        assert_eq!(
            roster.join(addr(8), &names(&["P", "Q"])),
            Err(Refusal::Full)
        );
        roster.doors = Doors::Closed;
        assert_eq!(roster.join(addr(8), &names(&["P"])), Err(Refusal::Started));
        roster.doors = Doors::Open;
        assert_eq!(roster.join(addr(8), &names(&["P"])), Ok(vec![3]));
    }
}
