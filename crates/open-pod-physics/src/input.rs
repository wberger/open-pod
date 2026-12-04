// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;

/// What the driver asks for: the low half of the input word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input(pub u32);

impl Input {
    /// Accelerate.
    pub const ACCELERATE: u32 = 0x01;
    /// Brake request, turned into [`Input::BRAKE`] by the tick.
    pub const BRAKE_REQUEST: u32 = 0x02;
    /// Steer left.
    pub const LEFT: u32 = 0x04;
    /// Steer right.
    pub const RIGHT: u32 = 0x08;
    /// Brake.
    pub const BRAKE: u32 = 0x10;
    /// Shift up.
    pub const GEAR_UP: u32 = 0x20;
    /// Shift down.
    pub const GEAR_DOWN: u32 = 0x40;

    /// Whether any of `flags` is set.
    #[must_use]
    pub const fn has(self, flags: u32) -> bool {
        self.0 & flags != 0
    }
}

/// How far a control is pushed: by the input's flag, or by an amount (§4.2).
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
