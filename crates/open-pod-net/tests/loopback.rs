// SPDX-License-Identifier: GPL-3.0-or-later
//! Two machines in lockstep over loopback UDP, a third of the datagrams lost: both run every
//! tick with the same inputs.

use std::net::SocketAddr;
use std::thread::sleep;
use std::time::Duration;

use open_pod_net::{Link, Lockstep, Message, TickInput};

const PLAYERS: usize = 2;
const DELAY: u32 = 2;
const TICKS: u32 = 300;

/// A machine of one player: its link, its lockstep, and what its peer holds.
struct Machine {
    link: Link,
    lockstep: Lockstep,
    player: usize,
    peer: SocketAddr,
    peer_holds: Vec<u32>,
    ran: Vec<Vec<TickInput>>,
    sent: u32,
}

/// The player's input at a tick: anything that tells ticks and players apart.
fn input(player: usize, tick: u32) -> TickInput {
    TickInput {
        flags: tick * 2 + player as u32,
        ..TickInput::NEUTRAL
    }
}

impl Machine {
    fn new(player: usize) -> Self {
        Self {
            link: Link::bind("127.0.0.1:0").expect("bind"),
            lockstep: Lockstep::new(PLAYERS, DELAY),
            player,
            peer: "127.0.0.1:1".parse().expect("addr"),
            peer_holds: vec![0; PLAYERS],
            ran: Vec::new(),
            sent: 0,
        }
    }

    /// Every third datagram is lost.
    fn send(&mut self, message: &Message) {
        self.sent += 1;
        if !self.sent.is_multiple_of(3) {
            self.link.send(self.peer, message).expect("send");
        }
    }

    /// A frame: the own input for the tick the delay ahead, what the peer lacks, the
    /// acknowledgement, what arrived, and every tick that can run.
    fn frame(&mut self) {
        let due = self.ran.len() as u32 + DELAY;
        if self.lockstep.held(self.player) <= due && self.ran.len() < TICKS as usize {
            let tick = self.lockstep.held(self.player);
            self.lockstep.push(self.player, input(self.player, tick));
        }
        let from = self.peer_holds[self.player];
        let run = self.lockstep.since(self.player, from).to_vec();
        if !run.is_empty() {
            let player = self.player as u8;
            self.send(&Message::Inputs {
                player,
                first: from,
                run,
            });
        }
        let ticks = (0..PLAYERS).map(|p| self.lockstep.held(p)).collect();
        self.send(&Message::Held { ticks });

        for (_, message) in self.link.poll().expect("poll") {
            match message {
                Message::Inputs { player, first, run } => {
                    self.lockstep.record(player as usize, first, &run);
                }
                Message::Held { ticks } => self.peer_holds = ticks,
                _ => {}
            }
        }
        while self.ran.len() < TICKS as usize {
            let Some(inputs) = self.lockstep.inputs(self.ran.len() as u32) else {
                break;
            };
            self.ran.push(inputs);
        }
    }
}

#[test]
fn two_machines_run_the_same_ticks() {
    let (mut a, mut b) = (Machine::new(0), Machine::new(1));
    a.peer = b.link.local_addr().expect("addr");
    b.peer = a.link.local_addr().expect("addr");

    for _ in 0..5000 {
        a.frame();
        b.frame();
        if a.ran.len() == TICKS as usize && b.ran.len() == TICKS as usize {
            break;
        }
        sleep(Duration::from_micros(200));
    }
    assert_eq!(a.ran.len(), TICKS as usize, "a stalled");
    assert_eq!(a.ran, b.ran);

    // The delay's ticks neutral, then each tick its players' inputs.
    for (tick, inputs) in a.ran.iter().enumerate() {
        let expected: Vec<TickInput> = (0..PLAYERS)
            .map(|player| match (tick as u32).checked_sub(DELAY) {
                Some(_) => input(player, tick as u32),
                None => TickInput::NEUTRAL,
            })
            .collect();
        assert_eq!(*inputs, expected, "tick {tick}");
    }
}
