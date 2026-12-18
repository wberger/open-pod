// SPDX-License-Identifier: GPL-3.0-or-later
//! *Port:* what makes a network race stutter, logged: each wait for another machine's inputs
//! (more than the prediction allowed), each slow frame of our own, the ticks lost to them, and the
//! round trips (pinged every 250 ms). A summary when the race ends, with the rollbacks.
//!
//! ```text
//!  waited 85 ms at tick 1520 for players [1], 2 ticks lost; round trips: 192.168.1.20:1616 12 ms
//!  slow frame: 70 ms at tick 2210, 0 ticks lost
//!  network race: 3 waits (longest 85 ms, 140 ms in all), 1 slow frame, 2 ticks lost;
//!  412 rollbacks (deepest 9 ticks, 1630 ticks resimulated); round trips: 192.168.1.20:1616 4..96 ms
//! ```

use std::io;
use std::net::SocketAddr;

use open_pod_net::Link;

const PING_EVERY: u64 = 250_000;
/// A frame longer than 3 ticks shows as a jump.
const SLOW_FRAME: u64 = 50_000;
const MICROS_PER_MS: u64 = 1_000;

/// A wait under way.
struct Wait {
    since: u64,
    tick: u32,
    players: Vec<usize>,
    lost: u32,
}

/// A peer's round trips, µs.
struct RoundTripTimes {
    peer: SocketAddr,
    least: u64,
    most: u64,
}

/// What mispredictions cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rollbacks {
    /// The frames that resimulated ticks.
    pub(crate) frames: u32,
    /// The most ticks resimulated in one.
    pub(crate) deepest: u32,
    /// The ticks resimulated in all.
    pub(crate) ticks: u32,
}

/// The race's stutters so far.
#[derive(Default)]
pub(crate) struct NetStats {
    pinged: Option<u64>,
    wait: Option<Wait>,
    waits: u32,
    longest: u64,
    waited: u64,
    slow_frames: u32,
    lost: u32,
    rollbacks: Rollbacks,
    round_trips: Vec<RoundTripTimes>,
}

/// A frame as the lockstep left it.
pub(crate) struct FrameSeen {
    pub(crate) tick: u32,
    pub(crate) frame_micros: u64,
    /// The players whose inputs the next tick lacks.
    pub(crate) waiting_for: Vec<usize>,
    /// Ticks given up: more were due than may wait.
    pub(crate) lost: u32,
    /// Ticks resimulated after a misprediction.
    pub(crate) resimulated: u32,
}

impl NetStats {
    /// After a frame: pings due sent, round trips read, a wait begun or ended.
    pub(crate) fn frame(
        &mut self,
        link: &Link,
        peers: &[SocketAddr],
        seen: FrameSeen,
    ) -> io::Result<()> {
        let now = link.now();
        if self.pinged.is_none_or(|at| now - at >= PING_EVERY) {
            self.pinged = Some(now);
            for peer in peers {
                link.ping(*peer)?;
            }
        }
        for peer in peers {
            if let Some(rtt) = link.peer(*peer).and_then(|p| p.latest_rtt) {
                self.trip(*peer, rtt);
            }
        }

        self.lost += seen.lost;
        if seen.resimulated > 0 {
            self.rollbacks.frames += 1;
            self.rollbacks.deepest = self.rollbacks.deepest.max(seen.resimulated);
            self.rollbacks.ticks += seen.resimulated;
        }
        match (&mut self.wait, seen.waiting_for.is_empty()) {
            (Some(wait), false) => wait.lost += seen.lost,
            (Some(_), true) => self.end_wait(link, now),
            (None, false) => {
                self.wait = Some(Wait {
                    since: now,
                    tick: seen.tick,
                    players: seen.waiting_for,
                    lost: seen.lost,
                });
            }
            (None, true) => {
                if seen.frame_micros > SLOW_FRAME {
                    self.slow_frames += 1;
                    log::info!(
                        "slow frame: {} ms at tick {}, {} ticks lost",
                        seen.frame_micros / MICROS_PER_MS,
                        seen.tick,
                        seen.lost
                    );
                }
            }
        }
        Ok(())
    }

    /// How many waits ended so far.
    #[cfg(test)]
    pub(crate) fn waits(&self) -> u32 {
        self.waits
    }

    /// The rollbacks so far.
    pub(crate) fn rollbacks(&self) -> Rollbacks {
        self.rollbacks
    }

    fn trip(&mut self, peer: SocketAddr, rtt: u64) {
        match self.round_trips.iter_mut().find(|t| t.peer == peer) {
            Some(round_trips) => {
                round_trips.least = round_trips.least.min(rtt);
                round_trips.most = round_trips.most.max(rtt);
            }
            None => self.round_trips.push(RoundTripTimes {
                peer,
                least: rtt,
                most: rtt,
            }),
        }
    }

    fn end_wait(&mut self, link: &Link, now: u64) {
        let Some(wait) = self.wait.take() else {
            return;
        };
        let took = now - wait.since;
        self.waits += 1;
        self.longest = self.longest.max(took);
        self.waited += took;

        let latest: Vec<String> = (self.round_trips.iter())
            .filter_map(|t| {
                link.peer(t.peer)
                    .and_then(|p| p.latest_rtt)
                    .map(|rtt| (t.peer, rtt))
            })
            .map(|(peer, rtt)| format!("{peer} {} ms", rtt / MICROS_PER_MS))
            .collect();
        log::info!(
            "waited {} ms at tick {} for players {:?}, {} ticks lost; round trips: {}",
            took / MICROS_PER_MS,
            wait.tick,
            wait.players,
            wait.lost,
            latest.join(", ")
        );
    }
}

impl Drop for NetStats {
    fn drop(&mut self) {
        let round_trips: Vec<String> = (self.round_trips.iter())
            .map(|t| {
                format!(
                    "{} {}..{} ms",
                    t.peer,
                    t.least / MICROS_PER_MS,
                    t.most / MICROS_PER_MS
                )
            })
            .collect();
        log::info!(
            "network race: {} waits (longest {} ms, {} ms in all), {} slow frames, {} ticks lost; \
             {} rollbacks (deepest {} ticks, {} ticks resimulated); round trips: {}",
            self.waits,
            self.longest / MICROS_PER_MS,
            self.waited / MICROS_PER_MS,
            self.slow_frames,
            self.lost,
            self.rollbacks.frames,
            self.rollbacks.deepest,
            self.rollbacks.ticks,
            round_trips.join(", ")
        );
    }
}
