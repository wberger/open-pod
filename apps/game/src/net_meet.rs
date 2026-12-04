// SPDX-License-Identifier: GPL-3.0-or-later
//! A network race's meeting: the cars gathered, the start decided, everyone loaded, go.
//!
//! ```text
//!  client: Picks, again ──▶ host            host: own + every client's picks ──▶ NetStart
//!  host:   Start, again ──▶ each client     client: loads the race ──▶ Loaded, again
//!  host:   every client loaded ──▶ races; Go to each until its inputs come
//! ```

use std::net::SocketAddr;

use open_pod_net::Roster;

use crate::net_race::Route;
use crate::net_start::{NetRacer, NetStart};

/// Where a network race stands on this machine.
#[derive(Debug, Default)]
pub(crate) enum Meeting {
    #[default]
    Off,
    /// This machine's humans' cars given; the host gathers the others'.
    Picked {
        own: Vec<NetRacer>,
        /// The host's track and levels, its racers to come.
        start: NetStart,
        theirs: Vec<(SocketAddr, Vec<NetRacer>)>,
    },
    /// The start known: the race to load.
    Ready(Box<Seated>),
    /// The race loading or loaded here: the host waits for every client's Loaded.
    Loading {
        start: NetStart,
        loaded: Vec<SocketAddr>,
    },
    /// Racing: the host sends Go to the clients not yet heard racing.
    Racing { quiet: Vec<SocketAddr> },
}

/// A network race as this machine runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seated {
    pub(crate) start: NetStart,
    /// The racers driven here, by view.
    pub(crate) mine: Vec<usize>,
    pub(crate) route: Route,
}

/// The host's start once every machine has picked: the racers in slot order, the host's
/// own driven here; `None` while a machine's picks are missing.
pub(crate) fn decide(
    own: &[NetRacer],
    start: &NetStart,
    theirs: &[(SocketAddr, Vec<NetRacer>)],
    roster: &Roster,
) -> Option<Seated> {
    let mut seats: Vec<(u8, NetRacer, Option<SocketAddr>)> = Vec::new();
    for member in roster.members() {
        let picks = match member.addr {
            None => own,
            Some(addr) => &theirs.iter().find(|(from, _)| *from == addr)?.1,
        };
        if picks.len() != member.players.len() {
            return None;
        }
        for ((slot, name), pick) in member.players.iter().zip(picks) {
            let racer = NetRacer {
                name: name.clone(),
                ..pick.clone()
            };
            seats.push((*slot, racer, member.addr));
        }
    }
    seats.sort_by_key(|(slot, ..)| *slot);
    let mut start = start.clone();
    start.slots = seats.iter().map(|(slot, ..)| *slot).collect();
    start.racers = seats.iter().map(|(_, racer, _)| racer.clone()).collect();
    start.pacers = u8::try_from(own.len()).unwrap_or(1);
    let mine = (seats.iter().enumerate())
        .filter(|(_, (.., addr))| addr.is_none())
        .map(|(racer, _)| racer)
        .collect();
    let drivers = seats.iter().map(|(.., addr)| *addr).collect();
    Some(Seated {
        start,
        mine,
        route: Route::Host { drivers },
    })
}

/// A client's race from the host's start: its own slots' racers driven here.
pub(crate) fn seat_client(start: NetStart, slots: &[u8], host: SocketAddr) -> Seated {
    let mine = (start.slots.iter().enumerate())
        .filter(|(_, slot)| slots.contains(slot))
        .map(|(racer, _)| racer)
        .collect();
    Seated {
        start,
        mine,
        route: Route::Client { host },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_formats::car::CarSettings;
    use open_pod_physics::Gearbox;

    fn racer(car: &str) -> NetRacer {
        NetRacer {
            name: String::new(),
            car: car.into(),
            settings: CarSettings::default(),
            gearbox: Gearbox::Automatic,
        }
    }

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([192, 168, 0, 9], port))
    }

    /// The start waits for every machine; then racers stand in slot order, named by the
    /// roster, each machine driving its own.
    #[test]
    fn the_host_starts_once_every_machine_picked() {
        let names = |n: &[&str]| n.iter().map(|&n| n.to_owned()).collect::<Vec<_>>();
        let mut roster = Roster::new(&names(&["Ann"]));
        roster
            .join(addr(1), &names(&["Bob", "Cid"]))
            .expect("seated");
        roster.join(addr(2), &names(&["Dan"])).expect("seated");
        roster.leave(addr(1));
        roster.join(addr(3), &names(&["Eve"])).expect("seated");
        let start = NetStart::for_tests();
        let own = [racer("AV1")];
        let mut theirs = vec![(addr(2), vec![racer("SABER")])];
        assert_eq!(decide(&own, &start, &theirs, &roster), None);

        theirs.push((addr(3), vec![racer("BAKAR")]));
        let seated = decide(&own, &start, &theirs, &roster).expect("all picked");
        // Eve took Bob's freed slot 1, Dan has 3.
        assert_eq!(seated.start.slots, [0, 1, 3]);
        let cars: Vec<&str> = seated.start.racers.iter().map(|r| r.car.as_str()).collect();
        assert_eq!(cars, ["AV1", "BAKAR", "SABER"]);
        assert_eq!(seated.start.racers[2].name, "Dan");
        assert_eq!(seated.mine, [0]);
        assert_eq!(seated.start.pacers, 1, "the host's humans");
        assert_eq!(
            seated.route,
            Route::Host {
                drivers: vec![None, Some(addr(3)), Some(addr(2))]
            }
        );

        let client = seat_client(seated.start, &[3], addr(9));
        assert_eq!(client.mine, [2]);
    }
}
