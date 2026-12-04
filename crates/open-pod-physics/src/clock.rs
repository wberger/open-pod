// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;

use crate::input::{AnalogControls, Input};

/// The simulation step, the game's own 1/60 s. The game ties a tick to a rendered frame and its
/// smallest time step is 10.7 ms, so above 93 FPS it runs too fast. Here ticks are independent of
/// rendering.
pub const TICK_DT: Fixed = Fixed::from_raw(0x444);
/// The game's clock: 65 time units per millisecond.
const UNITS_PER_MS: u64 = 65;
/// Microseconds in a millisecond.
const MICROS_PER_MS: u64 = 1000;
/// Longest time step the game accepts (`0x7530`); a longer frame slows the game down.
const MAX_FRAME_UNITS: u64 = 0x7530;

/// Turns frame times into simulation ticks, in integers so nothing drifts.
#[derive(Clone, Debug, Default)]
pub struct FrameClock {
    /// Pending time, in thousandths of a time unit.
    pending: u64,
}

impl FrameClock {
    /// Adds a frame's duration; returns how many ticks are due.
    pub fn advance(&mut self, frame_micros: u64) -> u32 {
        let units = (frame_micros * UNITS_PER_MS).min(MAX_FRAME_UNITS * MICROS_PER_MS);
        self.pending += units;
        let tick = u64::from(TICK_DT.raw() as u32) * MICROS_PER_MS;
        let due = self.pending / tick;
        self.pending %= tick;
        due as u32
    }

    /// How far rendering is between the last two ticks, 0 to 1.
    #[must_use]
    pub fn blend(&self) -> f32 {
        let tick = u64::from(TICK_DT.raw() as u32) * MICROS_PER_MS;
        self.pending as f32 / tick as f32
    }
}

/// Collects input polled once per rendered frame for the ticks that follow.
///
/// Held keys count as they are at the tick. A gear press is kept until a tick has seen it,
/// exactly once, whether frames are much shorter or much longer than ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputLatch {
    held: u32,
    presses: u32,
    analog: AnalogControls,
}

impl InputLatch {
    /// Records this frame's held controls and new gear presses.
    pub fn poll(&mut self, held: u32, presses: u32) {
        self.held = held;
        self.presses |= presses;
    }

    /// Records this frame's analog controls: as they are at the tick, as held keys.
    pub fn hold_analog(&mut self, analog: AnalogControls) {
        self.analog = analog;
    }

    /// The analog controls of the next tick.
    #[must_use]
    pub const fn analog(&self) -> AnalogControls {
        self.analog
    }

    /// The input of the next tick.
    pub fn take(&mut self) -> Input {
        let input = Input(self.held | self.presses);
        self.presses = 0;
        input
    }
}
