// SPDX-License-Identifier: GPL-3.0-or-later
//! The race's typed codes: the keys read from the window, and what the codes leave for the session.
//!
//! The letters are taken as typed, a racer's digit from the digit row's keys, which it is in the
//! original (`scan code − 2`, `open_pod_menu::codes`).

use open_pod_hud::{DebugKeys, MapMode};
use open_pod_menu::codes::{Code, Context, Key, Typed};
use raylib::prelude::*;

/// The digit row's keys from 1: racer 0, 1, …
const DIGITS: [KeyboardKey; 9] = [
    KeyboardKey::KEY_ONE,
    KeyboardKey::KEY_TWO,
    KeyboardKey::KEY_THREE,
    KeyboardKey::KEY_FOUR,
    KeyboardKey::KEY_FIVE,
    KeyboardKey::KEY_SIX,
    KeyboardKey::KEY_SEVEN,
    KeyboardKey::KEY_EIGHT,
    KeyboardKey::KEY_NINE,
];

/// Whether the other racers' names stand over their cars: `LABEL`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Labels {
    #[default]
    Off,
    On,
}

/// Whether F12 takes a screenshot: `SCRSHOTS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Screenshots {
    #[default]
    Off,
    On,
}

/// The keys typed and what the race codes left, for the session: they hold from race to race.
#[derive(Debug, Default)]
pub(crate) struct RaceCheats {
    typed: Typed,
    pub(crate) debug: DebugKeys,
    pub(crate) map: MapMode,
    pub(crate) labels: Labels,
    pub(crate) screenshots: Screenshots,
    /// The next screenshot's number.
    pub(crate) shots: u32,
}

impl RaceCheats {
    /// This frame's keys; the codes they complete.
    pub(crate) fn read(&mut self, rl: &mut RaylibHandle) -> Vec<Code> {
        let mut keys = Vec::new();
        // Tab types no character.
        if rl.is_key_pressed(KeyboardKey::KEY_TAB) {
            keys.push(Key::Tab);
        }
        while let Some(c) = rl.get_char_pressed() {
            if c.is_ascii_alphabetic() {
                keys.push(Key::Letter(c.to_ascii_uppercase()));
            }
        }
        keys.extend(
            DIGITS
                .iter()
                .enumerate()
                .filter(|&(_, &key)| rl.is_key_pressed(key))
                .map(|(racer, _)| Key::Racer(racer)),
        );
        keys.into_iter()
            .filter_map(|key| self.typed.press(key, Context::Race))
            .collect()
    }

    /// `MAP`: the map mode turned.
    pub(crate) fn toggle_map(&mut self) -> MapMode {
        self.map = match self.map {
            MapMode::Off => MapMode::On,
            MapMode::On => MapMode::Off,
        };
        self.map
    }

    /// `LABEL`: the names turned.
    pub(crate) fn toggle_labels(&mut self) {
        self.labels = match self.labels {
            Labels::Off => Labels::On,
            Labels::On => Labels::Off,
        };
    }

    /// The next screenshot's file, `capt<n>` *(port: PNG, the original's is a raw dump of the
    /// view's pixels, `.raw`)*.
    pub(crate) fn next_shot(&mut self) -> String {
        let name = format!("capt{}.png", self.shots);
        self.shots += 1;
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MAP` and `LABEL` turn on and off; screenshots count up.
    #[test]
    fn the_codes_turn_and_count() {
        let mut cheats = RaceCheats::default();
        assert_eq!(cheats.toggle_map(), MapMode::On);
        assert_eq!(cheats.toggle_map(), MapMode::Off);
        cheats.toggle_labels();
        assert_eq!(cheats.labels, Labels::On);
        assert_eq!(cheats.next_shot(), "capt0.png");
        assert_eq!(cheats.next_shot(), "capt1.png");
    }
}
