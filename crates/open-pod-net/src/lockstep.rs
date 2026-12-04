// SPDX-License-Identifier: GPL-3.0-or-later
//! Every human's inputs by tick: those known, and guesses for those still on the way.
//!
//! ```text
//!  player 0  [n n | i i i i i]          n: neutral, the input delay's first ticks
//!  player 1  [n n | i i i] g g          i: inputs, kept in tick order without gaps
//!                        ▲ certain      g: guessed, the last held controls repeated
//! ```
//!
//! Inputs arrive as runs from a tick on, sent again until acknowledged. A run that starts past
//! the end leaves a gap and is dropped: it comes again. So every player's inputs are kept
//! without gaps, and "held" is both the acknowledgement and the readiness. The race runs on
//! guesses and runs again from the first one that was wrong (`net_race.rs` of the game).

use serde::{Deserialize, Serialize};

/// The most inputs a message carries: a second's.
pub const RUN: usize = 60;

/// A human's controls for one tick. The analog amounts are raw 16.16 fixed point, `None` where
/// the flag decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickInput {
    /// The input flags: held and pressed (`open_pod_physics::Input`).
    pub flags: u32,
    /// Steering, −1 … 1.
    pub steer: Option<i32>,
    /// Throttle, 0 … 1.
    pub throttle: Option<i32>,
    /// Brake, 0 … 1.
    pub brake: Option<i32>,
}

impl TickInput {
    /// Nothing pressed: the input delay's first ticks, and a retired human's.
    pub const NEUTRAL: Self = Self {
        flags: 0,
        steer: None,
        throttle: None,
        brake: None,
    };
}

/// Every racing human's inputs, by player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lockstep {
    inputs: Vec<Vec<TickInput>>,
    /// The tick from which a player drives no more.
    retired: Vec<Option<u32>>,
}

impl Lockstep {
    /// `players` humans; their first `delay` ticks neutral, as every machine agrees.
    #[must_use]
    pub fn new(players: usize, delay: u32) -> Self {
        Self {
            inputs: vec![vec![TickInput::NEUTRAL; delay as usize]; players],
            retired: vec![None; players],
        }
    }

    /// How many ticks of `player`'s inputs are held, from tick 0: the acknowledgement.
    #[must_use]
    pub fn held(&self, player: usize) -> u32 {
        self.inputs[player].len() as u32
    }

    /// A run of `player`'s inputs from tick `first`: what is new is kept, the rest ignored. A
    /// run past the end is dropped.
    pub fn record(&mut self, player: usize, first: u32, run: &[TickInput]) {
        let kept = &mut self.inputs[player];
        let Some(known) = (kept.len() as u32).checked_sub(first) else {
            return;
        };
        kept.extend(run.iter().skip(known as usize));
    }

    /// The local `player`'s input for the next tick it lacks.
    pub fn push(&mut self, player: usize, input: TickInput) {
        self.inputs[player].push(input);
    }

    /// `player`'s inputs from tick `from` on, at most [`RUN`]: what a peer that holds `from`
    /// ticks lacks.
    #[must_use]
    pub fn since(&self, player: usize, from: u32) -> &[TickInput] {
        let kept = &self.inputs[player];
        let from = (from as usize).min(kept.len());
        &kept[from..kept.len().min(from + RUN)]
    }

    /// `player` drives no more from tick `at`: neutral inputs from then on, on every machine.
    pub fn retire(&mut self, player: usize, at: u32) {
        self.retired[player] = Some(at);
    }

    /// `player`'s input at `tick`, if known: neutral once retired.
    fn input(&self, player: usize, tick: u32) -> Option<TickInput> {
        match self.retired[player] {
            Some(at) if at <= tick => Some(TickInput::NEUTRAL),
            _ => self.inputs[player].get(tick as usize).copied(),
        }
    }

    /// Every player's input at `tick`, if all are known.
    #[must_use]
    pub fn inputs(&self, tick: u32) -> Option<Vec<TickInput>> {
        (0..self.inputs.len())
            .map(|player| self.input(player, tick))
            .collect()
    }

    /// The inputs at `tick`, guessed where missing: the player's last known, without the
    /// `presses` flags, which happen once.
    #[must_use]
    pub fn guess(&self, tick: u32, presses: u32) -> Vec<TickInput> {
        (0..self.inputs.len())
            .map(|player| {
                self.input(player, tick).unwrap_or_else(|| {
                    let last = self.inputs[player].last().copied();
                    let last = last.unwrap_or(TickInput::NEUTRAL);
                    TickInput {
                        flags: last.flags & !presses,
                        ..last
                    }
                })
            })
            .collect()
    }

    /// The first tick some input of is missing: the ticks before it are certain.
    #[must_use]
    pub fn certain(&self) -> u32 {
        (0..self.inputs.len())
            .map(|player| match self.retired[player] {
                Some(at) if at <= self.held(player) => u32::MAX,
                _ => self.held(player),
            })
            .min()
            .unwrap_or(u32::MAX)
    }

    /// The players whose input at `tick` is missing.
    #[must_use]
    pub fn waiting_for(&self, tick: u32) -> Vec<usize> {
        (0..self.inputs.len())
            .filter(|&player| self.input(player, tick).is_none())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GEAR: u32 = 0x20;

    fn input(flags: u32) -> TickInput {
        TickInput {
            flags,
            ..TickInput::NEUTRAL
        }
    }

    fn run(flags: std::ops::Range<u32>) -> Vec<TickInput> {
        flags.map(input).collect()
    }

    /// The delay's ticks are certain at once, neutral; then each tick once every player's
    /// input is in.
    #[test]
    fn a_tick_is_certain_once_every_input_is_in() {
        let mut lockstep = Lockstep::new(2, 2);
        assert_eq!(lockstep.certain(), 2);
        assert_eq!(lockstep.inputs(1), Some(vec![TickInput::NEUTRAL; 2]));
        assert_eq!(lockstep.inputs(2), None);

        lockstep.push(0, input(1));
        assert_eq!(lockstep.waiting_for(2), [1]);
        assert_eq!(lockstep.certain(), 2);
        lockstep.record(1, 2, &[input(5)]);
        assert_eq!(lockstep.inputs(2), Some(vec![input(1), input(5)]));
        assert_eq!(lockstep.certain(), 3);
    }

    /// A missing input is guessed as the player's last, held controls only: a press happens
    /// once.
    #[test]
    fn a_missing_input_repeats_the_last_held() {
        let mut lockstep = Lockstep::new(2, 1);
        lockstep.push(0, input(1));
        lockstep.push(0, input(2));
        lockstep.record(1, 1, &[input(4 | GEAR)]);

        assert_eq!(
            lockstep.guess(2, GEAR),
            [input(2), input(4)],
            "player 0 known, player 1 guessed"
        );
        assert_eq!(lockstep.guess(1, GEAR), [input(1), input(4 | GEAR)]);
        assert_eq!(lockstep.guess(9, GEAR), [input(2), input(4)]);
    }

    /// Runs sent again overlap: only what is new is kept. A run past the end waits for its
    /// resend; lost and reordered packets leave no gap.
    #[test]
    fn overlapping_and_early_runs_leave_no_gap() {
        let mut lockstep = Lockstep::new(1, 0);
        lockstep.record(0, 0, &run(0..3));
        lockstep.record(0, 5, &run(5..7));
        assert_eq!(lockstep.held(0), 3, "the early run is dropped");

        lockstep.record(0, 1, &run(1..6));
        assert_eq!(lockstep.held(0), 6);
        assert_eq!(lockstep.since(0, 0), run(0..6).as_slice());
    }

    /// What a peer lacks: from what it holds, a second at most.
    #[test]
    fn a_peer_gets_what_it_lacks() {
        let mut lockstep = Lockstep::new(1, 0);
        lockstep.record(0, 0, &run(0..100));
        assert_eq!(lockstep.since(0, 90), run(90..100).as_slice());
        assert_eq!(lockstep.since(0, 10).len(), RUN);
        assert_eq!(lockstep.since(0, 100), []);
        assert_eq!(lockstep.since(0, 200), []);
    }

    /// A retired player is waited for no more: neutral from its tick on, known and guessed.
    #[test]
    fn a_retired_player_drives_neutral() {
        let mut lockstep = Lockstep::new(2, 0);
        lockstep.push(0, input(1));
        lockstep.push(1, input(2));
        lockstep.retire(1, 1);
        assert_eq!(lockstep.inputs(0), Some(vec![input(1), input(2)]));

        lockstep.push(0, input(3));
        assert_eq!(lockstep.waiting_for(1), []);
        assert_eq!(lockstep.inputs(1), Some(vec![input(3), TickInput::NEUTRAL]));
        assert_eq!(lockstep.certain(), 2);
        assert_eq!(lockstep.guess(5, 0)[1], TickInput::NEUTRAL);
    }
}
