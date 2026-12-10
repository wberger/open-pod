// SPDX-License-Identifier: GPL-3.0-or-later
//! Typed cheat codes: the keys typed, newest first, matched against the codes.
//!
//! The original matches scan codes, its letters through the keyboard layout, so a code is typed
//! with the same letters on any layout. The port takes the letters as typed characters and a
//! racer's digit from the digit row's keys, which it is in the original (`scan code − 2`).
//!
//! ```text
//!   typed:   … X R A C E 3        history, newest first: 3 E C A R X …
//!   RACE n:  the digit newest, the letters before it   → Code::Race(2)
//! ```

use std::collections::VecDeque;

/// The history's length.
const HISTORY: usize = 256;

/// A key as the codes see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A letter, upper case.
    Letter(char),
    /// The racer of a digit: `1` is racer 0.
    Racer(usize),
    /// Tab.
    Tab,
}

impl Key {
    /// The key of a code's character.
    fn of(character: char) -> Self {
        match character {
            '\t' => Self::Tab,
            letter => Self::Letter(letter),
        }
    }
}

/// Where the codes are matched: each place has its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// The menus.
    Menu,
    /// A race.
    Race,
}

/// A code typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// `RACE`*n*: racer *n* − 1 takes first place and the race ends.
    Race(usize),
    /// `CHAMP`*n*: as `RACE`*n*, in a championship, whose last race this one becomes.
    Championship(usize),
    /// Tab, `FOX`*n*: the headlights of racer *n* − 1, or not.
    Headlights(usize),
    /// `BONZAI`: the debug elements' keys work.
    Debug,
    /// `HOLIGAN`: every car wrecked.
    Wreck,
    /// `GARAG`: every car repaired.
    Repair,
    /// `CRASH`: collisions and damage off, or on again.
    Collisions,
    /// `MAP`: the track map, or not.
    Map,
    /// `LABEL`: the other racers' names over their cars, or not.
    Labels,
    /// `RETRO`: the rear-view mirror, or not.
    Mirror,
    /// `SCRSHOTS`: F12 takes screenshots.
    Screenshots,
    /// `ROCKET`: the setup's budget 400.
    Rocket,
    /// `DFMSAVE`: the standings' Save.
    Save,
    /// `MIROR`: the mirrored tracks of the difficulty.
    Mirrored,
    /// `DURAL`: the setup beyond its limits.
    Dural,
    /// `VALAY`: the damage may go off at every difficulty.
    Damage,
}

impl Code {
    /// Whether the code works in a network race: the last group, which changes this machine's view
    /// only (`MAP`, `LABEL`).
    #[must_use]
    pub fn in_session(self) -> bool {
        matches!(self, Self::Map | Self::Labels)
    }
}

/// A code that takes a racer digit, and the code it makes.
type RacerCode = (&'static str, fn(usize) -> Code);

/// The race's codes with a racer digit, `CHAMP` first as the original tests it. `FOX` needs
/// Tab before it, so that driving with those letters does not type it. The original wants Backspace
/// before that, which here puts the car back on the track.
const RACER_CODES: [RacerCode; 3] = [
    ("CHAMP", Code::Championship),
    ("RACE", Code::Race),
    ("\tFOX", Code::Headlights),
];
/// The race's other codes. The original's `DAMAG`, `BROAD` (network), `GAMA` and
/// `SINC` (3dfx hardware) are not in.
const RACE_CODES: [(&str, Code); 8] = [
    ("BONZAI", Code::Debug),
    ("HOLIGAN", Code::Wreck),
    ("GARAG", Code::Repair),
    ("CRASH", Code::Collisions),
    ("RETRO", Code::Mirror),
    ("SCRSHOTS", Code::Screenshots),
    ("MAP", Code::Map),
    ("LABEL", Code::Labels),
];
/// The menus' codes. The original's `BIGVIDEO` (no picture change on 3dfx), `DEBUG` (empty),
/// `GAMA`, `DUPLEX`, `BOUGIE` and `MIPMAP` (3dfx hardware) are not in.
const MENU_CODES: [(&str, Code); 5] = [
    ("ROCKET", Code::Rocket),
    ("DFMSAVE", Code::Save),
    ("MIROR", Code::Mirrored),
    ("DURAL", Code::Dural),
    ("VALAY", Code::Damage),
];

/// The keys typed, newest first.
#[derive(Debug, Default)]
pub struct Typed {
    history: VecDeque<Key>,
}

impl Typed {
    /// A key typed; the code of `context` it completes, if any. A repeat of the last key is left
    /// out.
    pub fn press(&mut self, key: Key, context: Context) -> Option<Code> {
        if self.history.front() == Some(&key) {
            return None;
        }
        self.history.push_front(key);
        self.history.truncate(HISTORY);

        match context {
            Context::Menu => self.letters(&MENU_CODES),
            Context::Race => self.racer().or_else(|| self.letters(&RACE_CODES)),
        }
    }

    /// A code ending in a racer digit: the digit newest, the letters before it.
    fn racer(&self) -> Option<Code> {
        let &Key::Racer(racer) = self.history.front()? else {
            return None;
        };
        RACER_CODES
            .iter()
            .find(|(code, _)| self.ends_with(code, 1))
            .map(|&(_, make)| make(racer))
    }

    /// A code of letters only, its last the newest key.
    fn letters(&self, codes: &[(&str, Code)]) -> Option<Code> {
        codes
            .iter()
            .find(|(code, _)| self.ends_with(code, 0))
            .map(|&(_, code)| code)
    }

    /// The history from `skip` keys back holds `code`, backwards.
    fn ends_with(&self, code: &str, skip: usize) -> bool {
        self.history.len() >= code.len() + skip
            && code
                .chars()
                .rev()
                .zip(self.history.iter().skip(skip))
                .all(|(letter, &key)| key == Key::of(letter))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &str, context: Context) -> Vec<Code> {
        let mut typed = Typed::default();
        keys.chars()
            .filter_map(|c| {
                let key = match c.to_digit(10) {
                    Some(digit) => Key::Racer(digit as usize - 1),
                    None => Key::of(c),
                };
                typed.press(key, context)
            })
            .collect()
    }

    /// `RACE3` puts racer 2 first; a code needs its letters in a row.
    #[test]
    fn race_takes_a_racer_digit() {
        assert_eq!(typed("XRACE3", Context::Race), [Code::Race(2)]);
        assert_eq!(
            typed("RACE1RACE8", Context::Race),
            [Code::Race(0), Code::Race(7)]
        );
        assert_eq!(typed("RAC3", Context::Race), []);
        assert_eq!(typed("RACXE3", Context::Race), []);
    }

    /// `CHAMP2` puts racer 1 first in a championship.
    #[test]
    fn champ_takes_a_racer_digit() {
        assert_eq!(
            typed("CHAMP2RACE1", Context::Race),
            [Code::Championship(1), Code::Race(0)]
        );
        assert_eq!(typed("CHAP2", Context::Race), []);
    }

    /// A key held repeats; the original counts it once, so `RRACE` still matches.
    #[test]
    fn a_repeated_key_counts_once() {
        assert_eq!(typed("RRAACCEE22", Context::Race), [Code::Race(1)]);
    }

    /// The race's letter codes, ended by their last letter.
    #[test]
    fn race_codes_end_on_their_last_letter() {
        assert_eq!(
            typed("HOLIGANGARAGCRASH", Context::Race),
            [Code::Wreck, Code::Repair, Code::Collisions]
        );
        assert_eq!(
            typed("BONZAIMAPLABELRETROSCRSHOTS", Context::Race),
            [
                Code::Debug,
                Code::Map,
                Code::Labels,
                Code::Mirror,
                Code::Screenshots
            ]
        );
    }

    /// A network race takes the codes that change a machine's view only.
    #[test]
    fn a_session_takes_the_view_codes() {
        let codes = typed(
            "RACE1BONZAIHOLIGANGARAGCRASHRETROSCRSHOTSMAPLABEL",
            Context::Race,
        );
        let kept: Vec<Code> = codes.into_iter().filter(|c| c.in_session()).collect();
        assert_eq!(kept, [Code::Map, Code::Labels]);
    }

    /// `FOX2` needs Tab before it and stays out of a network race.
    #[test]
    fn fox_takes_tab_and_a_racer_digit() {
        assert_eq!(typed("\tFOX2", Context::Race), [Code::Headlights(1)]);
        assert_eq!(typed("FOX2", Context::Race), []);
        assert!(!Code::Headlights(1).in_session());
    }

    /// Each place has its codes: `MIROR` only in the menus, `CRASH` only in a race.
    #[test]
    fn codes_belong_to_their_place() {
        assert_eq!(typed("MIROR", Context::Race), []);
        assert_eq!(typed("CRASH", Context::Menu), []);
        assert_eq!(
            typed("MIRORROCKETDFMSAVEDURALVALAY", Context::Menu),
            [
                Code::Mirrored,
                Code::Rocket,
                Code::Save,
                Code::Dural,
                Code::Damage
            ]
        );
    }
}
