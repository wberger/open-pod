// SPDX-License-Identifier: GPL-3.0-or-later
//! The C library's `rand`, as the game draws with it: menus, smoke, generated records.

use std::time::{SystemTime, UNIX_EPOCH};

const MULTIPLIER: u32 = 0x41C6_4E6D;
const INCREMENT: u32 = 0x3039;
/// `rand` gives 15 bits, from bit 16 of the state.
const SHIFT: u32 = 16;
const MASK: u32 = 0x7FFF;

/// A `rand` state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rand {
    state: u32,
}

impl Rand {
    /// A state as `srand(seed)` leaves it.
    #[must_use]
    pub const fn seeded(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Seeded with the seconds since 1970, as `srand(time(NULL))`.
    #[must_use]
    pub fn from_clock() -> Self {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self::seeded(seconds as u32)
    }

    /// 0 to 32767.
    pub fn draw(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT);
        (self.state >> SHIFT) & MASK
    }

    /// `rand() % count`.
    pub fn below(&mut self, count: usize) -> usize {
        self.draw() as usize % count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `srand(1)`: the C library's first values.
    #[test]
    fn it_draws_as_the_c_library() {
        let mut rand = Rand::seeded(1);
        assert_eq!(
            [rand.draw(), rand.draw(), rand.draw()],
            [16838, 5758, 10113]
        );
    }
}
