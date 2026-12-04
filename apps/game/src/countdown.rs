// SPDX-License-Identifier: GPL-3.0-or-later
//! The start countdown: 5 to 1, a second each, then "GO!" at 5.5 s.
//!
//! The game counts by the PC's clock in whole seconds, `(start + 5500)/1000 − now/1000`, so its
//! digits change on the clock's seconds: the first lasts 0.5 to 1.5 s, and a start in the second
//! half of a second shows a 6 first, without a sound. Here the count runs from the start, in ticks,
//! so every machine of a network race starts on the same one.

/// Ticks per number, and to "GO!".
const SECOND: u32 = 60;
const GO_AT: u32 = 330;
/// The first number.
const FIRST: u8 = 5;

/// What happens as the countdown runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Beat {
    /// A number shows, and its sound plays.
    Number(u8),
    /// The race starts.
    Go,
}

/// The countdown of a race start.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Countdown {
    /// Ticks run.
    elapsed: u32,
    /// The number shown last, so that each plays once.
    shown: Option<u8>,
    done: bool,
}

impl Countdown {
    /// Moves on by a tick, and says what happened in it.
    pub(crate) fn tick(&mut self) -> Option<Beat> {
        if self.done {
            return None;
        }
        self.elapsed += 1;
        if self.elapsed >= GO_AT {
            self.done = true;
            return Some(Beat::Go);
        }
        let number = self.number().filter(|&n| self.shown != Some(n))?;
        self.shown = Some(number);
        Some(Beat::Number(number))
    }

    /// The number to show: 5 to 1, none in the half second before "GO!" (0 is not drawn).
    pub(crate) fn number(self) -> Option<u8> {
        if self.done {
            return None;
        }
        let passed = u8::try_from(self.elapsed / SECOND).unwrap_or(u8::MAX);
        FIRST.checked_sub(passed).filter(|&n| n > 0)
    }
}

/// The FIX.MEG events of the countdown: "Depart 5" to "Depart 1", then "Depart GO".
pub(crate) fn sound_event(beat: Beat) -> Option<u16> {
    match beat {
        Beat::Number(5) => Some(0x1F),
        Beat::Number(4) => Some(0x1E),
        Beat::Number(3) => Some(0x1D),
        Beat::Number(2) => Some(0x1C),
        Beat::Number(1) => Some(0x04),
        Beat::Go => Some(0x20),
        Beat::Number(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(countdown: &mut Countdown, ticks: u32) -> Vec<Beat> {
        (0..ticks).filter_map(|_| countdown.tick()).collect()
    }

    /// 5 to 1 a second apart, then "GO!" on tick 330: 5.5 s of 60 ticks.
    #[test]
    fn it_counts_from_five_and_starts_on_tick_330() {
        let mut countdown = Countdown::default();
        let beats = run(&mut countdown, 329);
        assert_eq!(
            beats,
            [5, 4, 3, 2, 1].map(Beat::Number),
            "each number once, a second apart"
        );
        assert_eq!(countdown.number(), None, "no 0 in the last half second");

        assert_eq!(countdown.tick(), Some(Beat::Go));
        assert_eq!(run(&mut countdown, 60), []);
    }

    #[test]
    fn every_beat_has_its_sound() {
        for beat in [5, 4, 3, 2, 1]
            .map(Beat::Number)
            .into_iter()
            .chain([Beat::Go])
        {
            assert!(sound_event(beat).is_some(), "{beat:?}");
        }
    }
}
