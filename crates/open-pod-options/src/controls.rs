// SPDX-License-Identifier: GPL-3.0-or-later
use std::ops::{BitOr, BitOrAssign};

use open_pod_math::Fixed;

/// What the driver asks for: a set of controls, combined with `|`. On the wire and in the
/// original's traces, one bit each ([`Input::bits`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input(u32);

impl Input {
    /// Nothing.
    pub const NONE: Self = Self(0);
    /// Accelerate.
    pub const ACCELERATE: Self = Self(0x01);
    /// Brake request, turned into [`Input::BRAKE`] by the tick.
    pub const BRAKE_REQUEST: Self = Self(0x02);
    /// Steer left.
    pub const LEFT: Self = Self(0x04);
    /// Steer right.
    pub const RIGHT: Self = Self(0x08);
    /// Brake.
    pub const BRAKE: Self = Self(0x10);
    /// Shift up.
    pub const GEAR_UP: Self = Self(0x20);
    /// Shift down.
    pub const GEAR_DOWN: Self = Self(0x40);

    /// Whether any of `controls` is asked for.
    #[must_use]
    pub const fn has(self, controls: Self) -> bool {
        self.0 & controls.0 != 0
    }

    /// Both sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Asks for `controls` too.
    pub fn insert(&mut self, controls: Self) {
        self.0 |= controls.0;
    }

    /// No longer asks for `controls`.
    pub fn remove(&mut self, controls: Self) {
        self.0 &= !controls.0;
    }

    /// The input word.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// From an input word.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
}

impl BitOr for Input {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

impl BitOrAssign for Input {
    fn bitor_assign(&mut self, other: Self) {
        self.insert(other);
    }
}

/// How far a control is pushed: by the input's flag, or by an amount.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    /// The flag decides: keys and buttons.
    #[default]
    Digital,
    /// An amount: steering −1 (left) … 1 (right), pedals 0 … 1.
    Analog(Fixed),
}

/// A tick's analog controls, beside the input's flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnalogControls {
    /// Steering.
    pub steer: Axis,
    /// Throttle.
    pub throttle: Axis,
    /// Brake.
    pub brake: Axis,
}

impl AnalogControls {
    /// All by the flags.
    pub const DIGITAL: Self = Self {
        steer: Axis::Digital,
        throttle: Axis::Digital,
        brake: Axis::Digital,
    };
}
