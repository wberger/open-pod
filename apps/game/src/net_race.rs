// SPDX-License-Identifier: GPL-3.0-or-later
//! A network race: every machine runs the same session from every human's controls, tick by tick,
//! predicting those still on the way. Once they are in, it rolls back to the first misprediction
//! and resimulates from there.
//!
//! ```text
//!  frame: own controls ──▶ latch ──▶ one input a tick, INPUT_DELAY_TICKS ahead ──▶ Lockstep
//!         Lockstep: inputs known, or predicted (the last held repeated)
//!         predicted: each tick not yet certain, with the race before it and the inputs it ran on
//!           a misprediction ──▶ race restored before it, resimulated to now, silent
//!           ticks certain ──▶ dropped from predicted (a second's ──▶ checksum)
//!           due ticks run, at most MAX_PREDICTION_TICKS past the certain ones, else the race waits
//!  client ── own players' inputs, Held ──▶ host ── every other player's inputs, Held ──▶ client
//! ```
//!
//! Nothing is acknowledged but by `Held`: each frame sends a peer what it lacks.
//!
//! A machine gone, the host retires its players from the first tick it lacks of them: no machine
//! can be certain of that tick, as every input comes through the host. Every machine retires them
//! there (`Session::retire`), resimulating from there if it predicted past it, and they drive on
//! neutral.

use std::io;
use std::net::SocketAddr;

use open_pod_net::{Link, Lockstep, Message, Received, TickInput};
use open_pod_physics::{AnalogControls, Axis, Input, InputLatch};

use crate::bench::{self, Section};
use crate::human::Driving;
use crate::net_stats::{FrameSeen, NetStats, Rollbacks};
use crate::session::{Session, Snapshot, TickRun};

/// Ticks between a control and its tick: the time its input has to reach every machine before
/// it is predicted. *Port's:* 2 ticks (33 ms), a LAN's round trip.
pub(crate) const INPUT_DELAY_TICKS: u32 = 2;
/// Predicted ticks at most: 12 (200 ms), past a wireless LAN's power saving (about 100 ms) and
/// its scans. Further the race waits. Resimulating them costs 1 to 2 ms.
pub(crate) const MAX_PREDICTION_TICKS: u32 = 12;
/// Ticks due that may wait to run, a second's: further, the clock gives them up.
const MAX_PENDING_TICKS: u32 = 60;
/// Ticks run past the frame's own while behind: back in step soon, without a jump.
const CATCH_UP: u32 = 1;
/// A respawn asked, on the wire: a press like the gear keys', which the physics never sees.
pub(crate) const RESPAWN: Input = Input::from_bits(0x8000_0000);
/// The presses: a prediction does not repeat them.
const PRESSES: Input = Input::GEAR_UP.union(Input::GEAR_DOWN).union(RESPAWN);
/// The race's digest is compared once a second.
const CHECK_EVERY: u32 = 60;
/// The host's digests kept for the clients' to come.
const CHECKS_KEPT: usize = 32;

/// Whether the race as run holds predictions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Certainty {
    /// Every tick run had every input.
    Certain,
    /// Some ran on predicted inputs.
    Predicted,
}

/// A tick run, not yet certain: the race before it, the inputs it ran on and who had left.
struct PredictedTick {
    before: Snapshot,
    inputs: Vec<TickInput>,
    leaving: Vec<usize>,
}

/// Who sends this machine's inputs where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// The host: each player's machine, `None` for its own.
    Host { drivers: Vec<Option<SocketAddr>> },
    /// A client: the host relays every other player's.
    Client { host: SocketAddr },
}

/// This machine's part of the lockstep.
pub(crate) struct NetRace {
    players: usize,
    lockstep: Lockstep,
    route: Route,
    /// The players driven here, by view, and their controls since the last tick recorded.
    mine: Vec<(usize, InputLatch)>,
    /// What each peer holds of each player's inputs (its `Held`).
    held: Vec<(SocketAddr, Vec<u32>)>,
    /// Ticks due, not run yet.
    pending: u32,
    /// The ticks run since the last certain one, oldest first.
    predicted: std::collections::VecDeque<PredictedTick>,
    /// The host's digests by tick; a client's to send.
    sums: std::collections::VecDeque<(u32, u64)>,
    /// The players gone, each from its first tick without them.
    retired: Vec<(usize, u32)>,
    stats: NetStats,
}

/// A frame of the race on this machine: its session, its humans' controls by view, the
/// frame's time.
pub(crate) struct LocalFrame<'a> {
    pub(crate) session: &'a mut Session,
    pub(crate) driving: &'a [Driving],
    pub(crate) micros: u64,
}

impl NetRace {
    /// `players` humans in all, `mine` of them driven here, by view.
    pub(crate) fn new(players: usize, mine: Vec<usize>, route: Route) -> Self {
        let held = match &route {
            Route::Host { drivers } => {
                let mut peers: Vec<SocketAddr> = drivers.iter().flatten().copied().collect();
                peers.sort_unstable();
                peers.dedup();
                peers
                    .into_iter()
                    .map(|peer| (peer, vec![0; players]))
                    .collect()
            }
            Route::Client { host } => vec![(*host, vec![0; players])],
        };
        Self {
            players,
            lockstep: Lockstep::new(players, INPUT_DELAY_TICKS),
            route,
            mine: mine
                .into_iter()
                .map(|p| (p, InputLatch::default()))
                .collect(),
            held,
            pending: 0,
            predicted: std::collections::VecDeque::new(),
            sums: std::collections::VecDeque::new(),
            retired: Vec::new(),
            stats: NetStats::default(),
        }
    }

    /// The host's: the players of machines no longer in the session (`members`) retire.
    pub(crate) fn keep_machines(&mut self, members: &[SocketAddr]) {
        let Route::Host { drivers } = &self.route else {
            return;
        };
        let gone: Vec<usize> = (drivers.iter().enumerate())
            .filter(|(_, driver)| driver.is_some_and(|addr| !members.contains(&addr)))
            .map(|(player, _)| player)
            .collect();
        for player in gone {
            if self.retired.iter().any(|(p, _)| *p == player) {
                continue;
            }
            let at = self.lockstep.held(player);
            log::info!("player {player} left: retired from tick {at}");
            self.lockstep.retire(player, at);
            self.retired.push((player, at));
        }
        self.held.retain(|(peer, _)| members.contains(peer));
    }

    fn retire(&mut self, player: usize, at: u32) {
        if player < self.players && !self.retired.iter().any(|(p, _)| *p == player) {
            self.lockstep.retire(player, at);
            self.retired.push((player, at));
        }
    }

    /// A frame: the peers' messages in, own controls (by view) recorded, a
    /// misprediction rolled back, the due ticks run, and each peer sent what it lacks.
    pub(crate) fn frame(
        &mut self,
        link: &Link,
        received: Vec<Received>,
        local: LocalFrame<'_>,
    ) -> io::Result<()> {
        let LocalFrame {
            session,
            driving,
            micros: frame_micros,
        } = local;
        for (from, message) in received {
            self.receive(from, message);
        }
        for ((_, latch), driving) in self.mine.iter_mut().zip(driving) {
            latch.poll(driving.held, driving.presses);
            latch.hold_analog(driving.analog);
        }

        session.fade_corrections(frame_micros);
        let pending = self.pending + session.due_ticks(frame_micros);
        self.pending = pending.min(MAX_PENDING_TICKS);
        let lost = pending - self.pending;
        // A race over runs no further: once certain, it ends (`Self::certainty`).
        if session.race_over() {
            self.pending = 0;
        }
        let due = self.pending.min(1 + CATCH_UP);
        let wanted = session.ticks + due + INPUT_DELAY_TICKS;
        for (player, latch) in &mut self.mine {
            while self.lockstep.held(*player) < wanted {
                let analog = latch.analog();
                self.lockstep
                    .push(*player, tick_input(latch.take(), analog));
            }
        }

        let resimulated = self.resimulate(session);
        self.settle(session);
        let mut run = 0;
        while run < due
            && session.ticks < self.lockstep.certain().saturating_add(MAX_PREDICTION_TICKS)
        {
            self.run_tick(session, TickRun::First);
            run += 1;
        }
        self.pending -= run;
        self.settle(session);

        let peers: Vec<SocketAddr> = self.held.iter().map(|(peer, _)| *peer).collect();
        let seen = FrameSeen {
            tick: session.ticks,
            frame_micros,
            // Ticks due left unrun: too many predicted.
            waiting_for: if run < due {
                self.lockstep.waiting_for(self.lockstep.certain())
            } else {
                Vec::new()
            },
            lost,
            resimulated,
        };
        self.stats.frame(link, &peers, seen)?;

        if let Route::Client { host } = &self.route {
            for (tick, sum) in self.sums.drain(..) {
                link.send(*host, &Message::Check { tick, sum })?;
            }
        }
        self.send(link)
    }

    /// Rolls back to the first mispredicted tick and resimulates from it, silent; how many ticks.
    fn resimulate(&mut self, session: &mut Session) -> u32 {
        let first = session.ticks - self.predicted.len() as u32;
        let wrong = (self.predicted.iter().zip(first..)).position(|(ran, tick)| {
            ran.inputs != self.lockstep.predict(tick, PRESSES.bits())
                || ran.leaving != self.leaving(tick)
        });
        let Some(wrong) = wrong else {
            return 0;
        };
        let now = session.ticks;
        let Some(from) = self.predicted.drain(wrong..).next() else {
            return 0;
        };
        let shown = session.shown_poses();
        bench::time(Section::Restore, || session.restore(&from.before));
        bench::time(Section::Resimulate, || {
            while session.ticks < now {
                self.run_tick(session, TickRun::Resimulated);
            }
        });
        session.correct(&shown);
        now - (first + wrong as u32)
    }

    /// The ticks whose every input is in are certain: dropped, a second's checksum kept.
    fn settle(&mut self, session: &Session) {
        let certain = self.lockstep.certain();
        while !self.predicted.is_empty() {
            let tick = session.ticks - self.predicted.len() as u32;
            if tick >= certain {
                break;
            }
            let Some(ran) = self.predicted.pop_front() else {
                break;
            };
            if tick.is_multiple_of(CHECK_EVERY) {
                let sum = bench::time(Section::Checksum, || ran.before.checksum());
                self.sums.push_back((tick, sum));
                if self.sums.len() > CHECKS_KEPT {
                    self.sums.pop_front();
                }
            }
        }
    }

    /// Whether the race as run holds predictions: its end is only taken when certain.
    pub(crate) fn certainty(&self) -> Certainty {
        if self.predicted.is_empty() {
            Certainty::Certain
        } else {
            Certainty::Predicted
        }
    }

    /// What mispredictions cost so far.
    pub(crate) fn rollbacks(&self) -> Rollbacks {
        self.stats.rollbacks()
    }

    /// The players gone by `tick`.
    fn leaving(&self, tick: u32) -> Vec<usize> {
        (self.retired.iter())
            .filter(|(_, at)| *at <= tick)
            .map(|(player, _)| *player)
            .collect()
    }

    /// The next tick, on the inputs known or predicted, the race before it kept.
    fn run_tick(&mut self, session: &mut Session, run: TickRun) {
        let tick = session.ticks;
        let inputs = self.lockstep.predict(tick, PRESSES.bits());
        let leaving = self.leaving(tick);
        let mut driving: Vec<Driving> = inputs.iter().map(tick_driving).collect();
        self.predicted.push_back(PredictedTick {
            before: bench::time(Section::Snapshot, || session.snapshot()),
            inputs,
            leaving: leaving.clone(),
        });
        // Every machine respawns the car at the same tick.
        for (player, driving) in driving.iter_mut().enumerate() {
            if driving.held.has(RESPAWN) {
                driving.held.remove(RESPAWN);
                session.respawn(player);
            }
        }
        session.step_tick(&driving, &leaving, run);
    }

    fn receive(&mut self, from: SocketAddr, message: Message) {
        match message {
            Message::Inputs { player, first, run } => {
                let player = usize::from(player);
                let allowed = match &self.route {
                    Route::Host { drivers } => drivers.get(player) == Some(&Some(from)),
                    Route::Client { host } => {
                        *host == from && !self.mine.iter().any(|(p, _)| *p == player)
                    }
                };
                if allowed && player < self.players {
                    self.lockstep.record(player, first, &run);
                }
            }
            Message::Held { ticks } => {
                if let Some((_, held)) = self.held.iter_mut().find(|(peer, _)| *peer == from) {
                    *held = ticks;
                }
            }
            Message::Retired { players } => {
                if matches!(&self.route, Route::Client { host } if *host == from) {
                    for (player, at) in players {
                        self.retire(usize::from(player), at);
                    }
                }
            }
            // *Port:* a desync is told, not mended yet.
            Message::Check { tick, sum } => {
                let ours = self.sums.iter().find(|(at, _)| *at == tick);
                if let Some((_, own)) = ours
                    && *own != sum
                {
                    log::error!("{from} is out of step from tick {tick} on");
                }
            }
            _ => {}
        }
    }

    fn held_by_us(&self) -> Vec<u32> {
        (0..self.players).map(|p| self.lockstep.held(p)).collect()
    }

    /// Each peer: the inputs it lacks of the players it does not drive, and what we hold.
    fn send(&self, link: &Link) -> io::Result<()> {
        let ours = self.held_by_us();
        for (peer, theirs) in &self.held {
            for (player, &from) in theirs.iter().enumerate() {
                let drives = match &self.route {
                    Route::Host { drivers } => drivers[player] == Some(*peer),
                    Route::Client { .. } => !self.mine.iter().any(|(p, _)| *p == player),
                };
                let run = self.lockstep.since(player, from);
                if drives || run.is_empty() {
                    continue;
                }
                let message = Message::Inputs {
                    player: player as u8,
                    first: from,
                    run: run.to_vec(),
                };
                link.send(*peer, &message)?;
            }
            let ticks = ours.clone();
            link.send(*peer, &Message::Held { ticks })?;
            if !self.retired.is_empty() {
                let players = (self.retired.iter())
                    .map(|&(player, at)| (player as u8, at))
                    .collect();
                link.send(*peer, &Message::Retired { players })?;
            }
        }
        Ok(())
    }
}

/// A tick's controls on the wire: the flags, the amounts as raw fixed point.
fn tick_input(input: Input, analog: AnalogControls) -> TickInput {
    let amount = |axis: Axis| match axis {
        Axis::Digital => None,
        Axis::Analog(value) => Some(value.raw()),
    };
    TickInput {
        flags: input.bits(),
        steer: amount(analog.steer),
        throttle: amount(analog.throttle),
        brake: amount(analog.brake),
    }
}

/// [`tick_input`] back, as a tick's controls.
fn tick_driving(input: &TickInput) -> Driving {
    let axis = |amount: Option<i32>| {
        amount.map_or(Axis::Digital, |raw| {
            Axis::Analog(open_pod_math::Fixed::from_raw(raw))
        })
    };
    Driving {
        held: Input::from_bits(input.flags),
        presses: Input::NONE,
        analog: AnalogControls {
            steer: axis(input.steer),
            throttle: axis(input.throttle),
            brake: axis(input.brake),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::FRAME;
    use open_pod_physics::Input;
    use std::time::Duration;

    fn local<'a>(session: &'a mut Session, driving: &'a [Driving], micros: u64) -> LocalFrame<'a> {
        LocalFrame {
            session,
            driving,
            micros,
        }
    }

    const LOOPBACK: &str = "127.0.0.1:0";

    /// A host and a client race over loopback, each driving its own human: both run the
    /// same race, checksum for checksum.
    #[test]
    fn two_machines_race_the_same_race() {
        const TICKS: u32 = 1200;
        let (Some((mut a, _)), Some((mut b, _))) = (
            crate::session::tests::two_humans(),
            crate::session::tests::two_humans(),
        ) else {
            eprintln!("no game data: skipped");
            return;
        };
        a.show(&[0]);
        b.show(&[1]);
        let (mut host_link, mut client_link) = (
            Link::bind(LOOPBACK).expect("bind"),
            Link::bind(LOOPBACK).expect("bind"),
        );
        let to_client = client_link.local_addr().expect("addr");
        let to_host = host_link.local_addr().expect("addr");
        let mut host = NetRace::new(
            2,
            vec![0],
            Route::Host {
                drivers: vec![None, Some(to_client)],
            },
        );
        let mut client = NetRace::new(2, vec![1], Route::Client { host: to_host });

        let weave = |tick: u32, flip: u32| {
            let side = [Input::LEFT, Input::RIGHT, Input::NONE][((tick / 90 + flip) % 3) as usize];
            // The host's human respawns once on the way.
            let respawn = if flip == 0 && (600..610).contains(&tick) {
                RESPAWN
            } else {
                Input::NONE
            };
            [Driving {
                held: Input::ACCELERATE | side,
                presses: respawn,
                analog: AnalogControls::DIGITAL,
            }]
        };
        // Till both stand on the same tick past the start: the one ahead waits.
        let time = |mine: u32, theirs: u32| {
            if mine <= theirs && mine < TICKS {
                FRAME
            } else {
                0
            }
        };
        while a.ticks < TICKS || a.ticks != b.ticks {
            let received = host_link.poll().expect("poll");
            let driving = weave(a.ticks, 0);
            let micros = time(a.ticks, b.ticks);
            host.frame(&host_link, received, local(&mut a, &driving, micros))
                .expect("host");
            let received = client_link.poll().expect("poll");
            let driving = weave(b.ticks, 1);
            let micros = time(b.ticks, a.ticks);
            client
                .frame(&client_link, received, local(&mut b, &driving, micros))
                .expect("client");
            std::thread::sleep(Duration::from_micros(200));
        }
        assert_eq!(a.checksum(), b.checksum(), "apart at tick {}", a.ticks);
        assert_ne!(a.cars[0].pos, a.cars[1].pos);
    }

    /// Every datagram arrives up to 100 ms late, as over a wireless LAN saving power: neither machine
    /// waits, both predict, and both run the same race.
    #[test]
    fn late_inputs_are_predicted_and_rolled_back() {
        const TICKS: u32 = 900;
        /// Datagrams are taken every 6th frame only.
        const BURST: u32 = 6;
        let (Some((mut a, _)), Some((mut b, _))) = (
            crate::session::tests::two_humans(),
            crate::session::tests::two_humans(),
        ) else {
            eprintln!("no game data: skipped");
            return;
        };
        a.show(&[0]);
        b.show(&[1]);
        let (mut host_link, mut client_link) = (
            Link::bind(LOOPBACK).expect("bind"),
            Link::bind(LOOPBACK).expect("bind"),
        );
        let to_client = client_link.local_addr().expect("addr");
        let to_host = host_link.local_addr().expect("addr");
        let mut host = NetRace::new(
            2,
            vec![0],
            Route::Host {
                drivers: vec![None, Some(to_client)],
            },
        );
        let mut client = NetRace::new(2, vec![1], Route::Client { host: to_host });

        // Steering changes every 20 ticks: many predictions are wrong.
        let weave = |tick: u32, flip: u32| {
            let side = [Input::LEFT, Input::RIGHT, Input::NONE][((tick / 20 + flip) % 3) as usize];
            [Driving {
                held: Input::ACCELERATE | side,
                presses: Input::NONE,
                analog: AnalogControls::DIGITAL,
            }]
        };
        let (mut to_a, mut to_b) = (Vec::new(), Vec::new());
        let mut frame = 0;
        let mut glided = Vec::new();
        while a.ticks < TICKS {
            frame += 1;
            to_a.extend(host_link.poll().expect("poll"));
            to_b.extend(client_link.poll().expect("poll"));
            let burst = frame % BURST == 0;
            let received = if burst {
                std::mem::take(&mut to_a)
            } else {
                Vec::new()
            };
            let driving = weave(a.ticks, 0);
            host.frame(&host_link, received, local(&mut a, &driving, FRAME))
                .expect("host");
            let received = if burst {
                std::mem::take(&mut to_b)
            } else {
                Vec::new()
            };
            let driving = weave(b.ticks, 1);
            client
                .frame(&client_link, received, local(&mut b, &driving, FRAME))
                .expect("client");
            glided.extend(a.corrected());
            std::thread::sleep(Duration::from_micros(200));
        }
        // The client's car glided on the host's screen after mispredictions; the host's own never.
        assert!(glided.contains(&1), "the other car eased");
        assert!(!glided.contains(&0), "our own car follows its camera");
        assert_eq!(host.stats.waits(), 0, "the host never waited");
        assert_eq!(client.stats.waits(), 0, "the client never waited");
        assert!(host.rollbacks().frames > 0 && client.rollbacks().frames > 0);

        // Time stopped and every datagram in: both certain of the same tick, the same race.
        let neutral = [Driving::default()];
        for _ in 0..200 {
            let received = host_link.poll().expect("poll");
            let micros = if a.ticks < b.ticks { FRAME } else { 0 };
            host.frame(&host_link, received, local(&mut a, &neutral, micros))
                .expect("host");
            let received = client_link.poll().expect("poll");
            let micros = if b.ticks < a.ticks { FRAME } else { 0 };
            client
                .frame(&client_link, received, local(&mut b, &neutral, micros))
                .expect("client");
            if a.ticks == b.ticks && host.predicted.is_empty() && client.predicted.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        assert!(
            host.predicted.is_empty() && client.predicted.is_empty(),
            "every tick certain"
        );
        assert_eq!(a.ticks, b.ticks);
        assert_eq!(a.checksum(), b.checksum(), "apart at tick {}", a.ticks);
    }

    /// A race over on predictions runs no further: it ends only once every tick is certain, so
    /// every machine ends on the same race.
    #[test]
    fn a_race_over_on_predictions_waits_to_be_certain() {
        let Some((mut a, _)) = crate::session::tests::two_humans() else {
            eprintln!("no game data: skipped");
            return;
        };
        a.show(&[0]);
        let link = Link::bind(LOOPBACK).expect("bind");
        let away = SocketAddr::from(([127, 0, 0, 1], 9));
        let mut host = NetRace::new(
            2,
            vec![0],
            Route::Host {
                drivers: vec![None, Some(away)],
            },
        );
        let neutral = [Driving::default()];
        for _ in 0..5 {
            host.frame(&link, Vec::new(), local(&mut a, &neutral, FRAME))
                .expect("host");
        }
        for human in &mut a.humans {
            human.race.as_mut().expect("race").over = true;
        }
        let ticks = a.ticks;
        for _ in 0..5 {
            host.frame(&link, Vec::new(), local(&mut a, &neutral, FRAME))
                .expect("host");
        }
        assert_eq!(a.ticks, ticks, "no tick past the end");
        assert_eq!(host.certainty(), Certainty::Predicted);
    }

    /// The client's machine goes: the host retires its human from the first tick it lacks,
    /// and races on alone.
    #[test]
    fn a_gone_machine_is_retired() {
        let Some((mut a, _)) = crate::session::tests::two_humans() else {
            eprintln!("no game data: skipped");
            return;
        };
        a.show(&[0]);
        let link = Link::bind(LOOPBACK).expect("bind");
        let away = SocketAddr::from(([127, 0, 0, 1], 9));
        let mut host = NetRace::new(
            2,
            vec![0],
            Route::Host {
                drivers: vec![None, Some(away)],
            },
        );
        let neutral = [Driving::default()];
        for _ in 0..30 {
            host.frame(&link, Vec::new(), local(&mut a, &neutral, FRAME))
                .expect("host");
        }
        assert_eq!(
            a.ticks,
            INPUT_DELAY_TICKS + MAX_PREDICTION_TICKS,
            "predicting, then waiting for the client"
        );

        host.keep_machines(&[]);
        for _ in 0..100 {
            host.frame(&link, Vec::new(), local(&mut a, &neutral, FRAME))
                .expect("host");
        }
        assert_eq!(a.retired, [1]);
        assert!(a.ticks > 90, "on alone: {}", a.ticks);
        assert_eq!(host.stats.waits(), 1, "the wait for the client, logged");
    }
}
