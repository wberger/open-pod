// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_physics::Input;

/// A driving action: the six of the original's controls screen (`CC_ACCELERATE` … `CC_TURN_RIGHT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Throttle.
    Accelerate,
    /// Brake.
    Brake,
    /// Shift up.
    GearUp,
    /// Shift down.
    GearDown,
    /// Steer left.
    TurnLeft,
    /// Steer right.
    TurnRight,
}

/// When an action counts: while its source is down, or once when it goes down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Trigger {
    /// While down.
    Held,
    /// Once, as it goes down.
    Pressed,
}

impl Action {
    /// All, in the screen's order.
    pub const ALL: [Self; 6] = [
        Self::Accelerate,
        Self::Brake,
        Self::GearUp,
        Self::GearDown,
        Self::TurnLeft,
        Self::TurnRight,
    ];

    /// Its input flag.
    #[must_use]
    pub const fn flag(self) -> u32 {
        match self {
            Self::Accelerate => Input::ACCELERATE,
            Self::Brake => Input::BRAKE,
            Self::GearUp => Input::GEAR_UP,
            Self::GearDown => Input::GEAR_DOWN,
            Self::TurnLeft => Input::LEFT,
            Self::TurnRight => Input::RIGHT,
        }
    }

    /// Gears shift once per press; the rest act while held.
    pub(crate) const fn trigger(self) -> Trigger {
        match self {
            Self::GearUp | Self::GearDown => Trigger::Pressed,
            _ => Trigger::Held,
        }
    }

    /// Its place in [`Action::ALL`].
    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}
