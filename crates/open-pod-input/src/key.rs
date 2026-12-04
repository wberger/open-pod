// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard keys by their GLFW code, which raylib's `KeyboardKey` uses: keys by position
//! on a US keyboard, so `Z` is the key left of `X` on any layout.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A key, by its GLFW code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(u16);

/// Codes in runs: letters, digits, function and keypad keys (GLFW's `GLFW_KEY_*`).
const LETTER_A: u16 = 65;
const LETTER_Z: u16 = 90;
const DIGIT_0: u16 = 48;
const DIGIT_9: u16 = 57;
const F1: u16 = 290;
const F12: u16 = 301;
const KEYPAD_0: u16 = 320;
const KEYPAD_9: u16 = 329;

/// The other keys' names.
const NAMED: [(u16, &str); 43] = [
    (32, "Space"),
    (39, "'"),
    (44, ","),
    (45, "-"),
    (46, "."),
    (47, "/"),
    (59, ";"),
    (61, "="),
    (91, "["),
    (92, "\\"),
    (93, "]"),
    (96, "`"),
    (256, "Escape"),
    (257, "Enter"),
    (258, "Tab"),
    (259, "Backspace"),
    (260, "Insert"),
    (261, "Delete"),
    (262, "Right"),
    (263, "Left"),
    (264, "Down"),
    (265, "Up"),
    (266, "Page up"),
    (267, "Page down"),
    (268, "Home"),
    (269, "End"),
    (280, "Caps lock"),
    (283, "Print"),
    (284, "Pause"),
    (330, "Keypad ."),
    (331, "Keypad /"),
    (332, "Keypad *"),
    (333, "Keypad -"),
    (334, "Keypad +"),
    (335, "Keypad enter"),
    (340, "Left shift"),
    (341, "Left ctrl"),
    (342, "Left alt"),
    (344, "Right shift"),
    (345, "Right ctrl"),
    (346, "Right alt"),
    (348, "Menu"),
    (282, "Num lock"),
];

/// Keys without a name are written by code: `Key 123`.
const CODE_PREFIX: &str = "Key ";
const KEYPAD_PREFIX: &str = "Keypad ";

impl Key {
    /// Arrow up.
    pub const UP: Self = Self(265);
    /// Arrow down.
    pub const DOWN: Self = Self(264);
    /// Arrow left.
    pub const LEFT: Self = Self(263);
    /// Arrow right.
    pub const RIGHT: Self = Self(262);
    /// The letter keys of the defaults.
    pub const A: Self = Self::letter(b'A');
    /// See [`Key::A`].
    pub const Z: Self = Self::letter(b'Z');
    /// See [`Key::A`].
    pub const I: Self = Self::letter(b'I');
    /// See [`Key::A`].
    pub const J: Self = Self::letter(b'J');
    /// See [`Key::A`].
    pub const K: Self = Self::letter(b'K');
    /// See [`Key::A`].
    pub const L: Self = Self::letter(b'L');
    /// See [`Key::A`].
    pub const O: Self = Self::letter(b'O');
    /// See [`Key::A`].
    pub const U: Self = Self::letter(b'U');

    /// The race's own keys, which no action takes: Escape (pause), F2 (camera), Backspace (back on
    /// the track), Insert (player 2's camera in split screen), the HUD's (`HABI.BIN`: F3–F9 for
    /// player 1; Home, Page up, Delete, End, Page down for player 2 in split screen).
    pub const RESERVED: [Self; 16] = [
        Self(256),
        Self(F1 + 1),
        Self(259),
        Self(260),
        Self(F1 + 2),
        Self(F1 + 3),
        Self(F1 + 4),
        Self(F1 + 5),
        Self(F1 + 6),
        Self(F1 + 7),
        Self(F1 + 8),
        Self(268),
        Self(266),
        Self(261),
        Self(269),
        Self(267),
    ];

    /// Whether the race keeps the key for itself.
    #[must_use]
    pub fn is_reserved(self) -> bool {
        Self::RESERVED.contains(&self)
    }

    /// A letter key: its code is the capital's ASCII code.
    const fn letter(capital: u8) -> Self {
        Self(capital as u16)
    }

    /// The key of a GLFW code.
    #[must_use]
    pub const fn from_code(code: u16) -> Self {
        Self(code)
    }

    /// Its GLFW code.
    #[must_use]
    pub const fn code(self) -> u16 {
        self.0
    }

    /// The key a name gives, as [`Key`]'s `Display` writes it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        if let Some((code, _)) = NAMED.iter().find(|(_, named)| *named == name) {
            return Some(Self(*code));
        }
        if let Some(digits) = name.strip_prefix(CODE_PREFIX) {
            return digits.parse().ok().map(Self);
        }
        if let Some(digit) = name.strip_prefix(KEYPAD_PREFIX).and_then(single) {
            return digit
                .is_ascii_digit()
                .then(|| Self(KEYPAD_0 + u16::from(digit - b'0')));
        }
        if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
            return (1..=F12 - F1 + 1)
                .contains(&number)
                .then(|| Self(F1 + number - 1));
        }
        // Letters and digits are their own codes.
        single(name)
            .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            .map(|c| Self(u16::from(c)))
    }
}

fn single(text: &str) -> Option<u8> {
    match text.as_bytes() {
        [c] => Some(*c),
        _ => None,
    }
}

impl fmt::Display for Key {
    /// Its name: `Up`, `A`, `F5`, `Keypad 3`, `Key 123`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.0;
        if let Some((_, name)) = NAMED.iter().find(|(named, _)| *named == code) {
            return f.write_str(name);
        }
        match code {
            LETTER_A..=LETTER_Z | DIGIT_0..=DIGIT_9 => write!(f, "{}", char::from(code as u8)),
            F1..=F12 => write!(f, "F{}", code - F1 + 1),
            KEYPAD_0..=KEYPAD_9 => write!(f, "{KEYPAD_PREFIX}{}", code - KEYPAD_0),
            _ => write!(f, "{CODE_PREFIX}{code}"),
        }
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown key `{name}`")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key reads back from its name.
    #[test]
    fn names_read_back() {
        for code in 0..=400 {
            let key = Key::from_code(code);
            assert_eq!(Key::from_name(&key.to_string()), Some(key), "{key}");
        }
    }

    #[test]
    fn names() {
        assert_eq!(Key::UP.to_string(), "Up");
        assert_eq!(Key::Z.to_string(), "Z");
        assert_eq!(Key::from_code(F1 + 4).to_string(), "F5");
        assert_eq!(Key::from_code(KEYPAD_0 + 3).to_string(), "Keypad 3");
        assert_eq!(Key::from_code(500).to_string(), "Key 500");
        assert_eq!(Key::from_name("Pedal"), None);
        assert_eq!(Key::from_name("F13"), None);
    }

    #[test]
    fn reserved() {
        let names: Vec<String> = Key::RESERVED.iter().map(Key::to_string).collect();
        assert_eq!(
            names,
            [
                "Escape",
                "F2",
                "Backspace",
                "Insert",
                "F3",
                "F4",
                "F5",
                "F6",
                "F7",
                "F8",
                "F9",
                "Home",
                "Page up",
                "Delete",
                "End",
                "Page down"
            ]
        );
        assert!(!Key::from_name("F10").unwrap().is_reserved());
    }
}
