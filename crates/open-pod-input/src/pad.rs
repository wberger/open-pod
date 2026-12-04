// SPDX-License-Identifier: GPL-3.0-or-later
//! Gamepads: their buttons and sticks in the standard layout (SDL's, as gilrs maps them), and
//! which pad is which.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A pad: its model's UUID and its place among the connected pads of that model, from 1, so
/// two identical pads are told apart by the order they came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pad {
    /// The model's UUID.
    pub uuid: [u8; 16],
    /// The n-th connected pad of the model, from 1.
    pub number: u8,
}

/// A button, Xbox names; the triggers give an amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PadButton {
    /// The bottom face button.
    A,
    /// The right face button.
    B,
    /// The left face button.
    X,
    /// The top face button.
    Y,
    /// Left bumper.
    #[serde(rename = "LB")]
    LeftBumper,
    /// Right bumper.
    #[serde(rename = "RB")]
    RightBumper,
    /// Left trigger: an amount.
    #[serde(rename = "LT")]
    LeftTrigger,
    /// Right trigger: an amount.
    #[serde(rename = "RT")]
    RightTrigger,
    /// Back, select or view.
    Back,
    /// Start or menu.
    Start,
    /// The left stick pressed.
    #[serde(rename = "LS")]
    LeftStick,
    /// The right stick pressed.
    #[serde(rename = "RS")]
    RightStick,
    /// D-pad up.
    #[serde(rename = "Up")]
    DPadUp,
    /// D-pad down.
    #[serde(rename = "Down")]
    DPadDown,
    /// D-pad left.
    #[serde(rename = "Left")]
    DPadLeft,
    /// D-pad right.
    #[serde(rename = "Right")]
    DPadRight,
}

impl PadButton {
    /// Every button.
    pub const ALL: [Self; 16] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::LeftBumper,
        Self::RightBumper,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::Back,
        Self::Start,
        Self::LeftStick,
        Self::RightStick,
        Self::DPadUp,
        Self::DPadDown,
        Self::DPadLeft,
        Self::DPadRight,
    ];

    /// The triggers give an amount, the rest are on or off.
    #[must_use]
    pub const fn is_analog(self) -> bool {
        matches!(self, Self::LeftTrigger | Self::RightTrigger)
    }

    /// Its name on the controls screen.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::LeftBumper => "LB",
            Self::RightBumper => "RB",
            Self::LeftTrigger => "LT",
            Self::RightTrigger => "RT",
            Self::Back => "Back",
            Self::Start => "Start",
            Self::LeftStick => "LS",
            Self::RightStick => "RS",
            Self::DPadUp | Self::DPadDown | Self::DPadLeft | Self::DPadRight => "D-pad",
        }
    }

    /// A D-pad button's way.
    #[must_use]
    pub const fn way(self) -> Option<Way> {
        Some(match self {
            Self::DPadUp => Way::Up,
            Self::DPadDown => Way::Down,
            Self::DPadLeft => Way::Left,
            Self::DPadRight => Way::Right,
            _ => return None,
        })
    }
}

impl PadAxis {
    /// Every axis.
    pub const ALL: [Self; 4] = [
        Self::LeftStickX,
        Self::LeftStickY,
        Self::RightStickX,
        Self::RightStickY,
    ];

    /// Its stick's name on the controls screen, as the stick's button: `LS`, `RS`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::LeftStickX | Self::LeftStickY => "LS",
            Self::RightStickX | Self::RightStickY => "RS",
        }
    }

    /// A half's way.
    #[must_use]
    pub const fn way(self, direction: Direction) -> Way {
        match (self, direction) {
            (Self::LeftStickX | Self::RightStickX, Direction::Negative) => Way::Left,
            (Self::LeftStickX | Self::RightStickX, Direction::Positive) => Way::Right,
            (Self::LeftStickY | Self::RightStickY, Direction::Negative) => Way::Down,
            (Self::LeftStickY | Self::RightStickY, Direction::Positive) => Way::Up,
        }
    }
}

/// Where a stick half or a D-pad button points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    /// Up.
    Up,
    /// Down.
    Down,
    /// Left.
    Left,
    /// Right.
    Right,
}

impl Way {
    /// Its English name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// A stick's axis: X positive right, Y positive up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PadAxis {
    /// Left stick, sideways.
    #[serde(rename = "Left stick X")]
    LeftStickX,
    /// Left stick, up and down.
    #[serde(rename = "Left stick Y")]
    LeftStickY,
    /// Right stick, sideways.
    #[serde(rename = "Right stick X")]
    RightStickX,
    /// Right stick, up and down.
    #[serde(rename = "Right stick Y")]
    RightStickY,
}

/// Which half of an axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Left or down.
    Negative,
    /// Right or up.
    Positive,
}

impl Direction {
    /// Both halves.
    pub const ALL: [Self; 2] = [Self::Negative, Self::Positive];

    /// How far an axis value goes this way, 0 … 1.
    #[must_use]
    pub fn of(self, value: f32) -> f32 {
        match self {
            Self::Negative => (-value).clamp(0.0, 1.0),
            Self::Positive => value.clamp(0.0, 1.0),
        }
    }
}

/// Written as the UUID in hex, `#`, the number: `030000005e0400008e02000014010000#1`.
impl fmt::Display for Pad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.uuid {
            write!(f, "{byte:02x}")?;
        }
        write!(f, "#{}", self.number)
    }
}

impl Pad {
    /// The pad [`Pad`]'s `Display` writes.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let (hex, number) = text.split_once('#')?;
        if hex.len() != 32 || !hex.is_ascii() {
            return None;
        }
        let mut uuid = [0; 16];
        for (byte, pair) in uuid.iter_mut().zip(hex.as_bytes().chunks(2)) {
            *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
        }
        let number = number.parse().ok().filter(|&n| n >= 1)?;
        Some(Self { uuid, number })
    }
}

impl Serialize for Pad {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Pad {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_text(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("not a pad: `{text}`")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_read_back() {
        let pad = Pad {
            uuid: std::array::from_fn(|i| (i * 17) as u8),
            number: 2,
        };
        let text = pad.to_string();
        assert_eq!(text, "00112233445566778899aabbccddeeff#2");
        assert_eq!(Pad::from_text(&text), Some(pad));
        for bad in ["00#1", "00112233445566778899aabbccddeeff#0", "nonsense"] {
            assert_eq!(Pad::from_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn halves() {
        assert_eq!(Direction::Negative.of(-0.25), 0.25);
        assert_eq!(Direction::Negative.of(0.5), 0.0);
        assert_eq!(Direction::Positive.of(1.5), 1.0);
    }
}
