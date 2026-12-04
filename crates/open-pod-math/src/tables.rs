// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's lookup tables.

use std::sync::LazyLock;

use crate::Fixed;

/// Number of quarter-wave sine entries; entries step 8/65536 radians.
const SIN_ENTRIES: usize = 0x3245;
/// `π` in 16.16.
const PI: i32 = 0x3_243F;
/// `2π` as the game subtracts it.
const TWO_PI: i32 = 0x6_487F;
/// `π/2` in 16.16.
pub const HALF_PI: i32 = 0x1_9220;
/// Reciprocal entries on either side of zero.
const RECIP_HALF: i32 = 0x4000;
/// First and one-past-last index of the root table.
const SQRT_RANGE: std::ops::Range<i32> = 0x2000..0x8000;
/// Divisors up to this magnitude use the reciprocal table.
const RECIP_LIMIT: i32 = 0x20_0000;

static RECIP: LazyLock<Vec<i32>> = LazyLock::new(|| {
    (-RECIP_HALF..RECIP_HALF)
        .map(|i| {
            if i == 0 {
                0
            } else {
                ((1i64 << 32) / i64::from(i << 8)) as i32
            }
        })
        .collect()
});

static SQRT: LazyLock<Vec<i32>> = LazyLock::new(|| {
    SQRT_RANGE
        .map(|i| (f64::from(i).sqrt() * f64::from(Fixed::ONE.raw())) as i32)
        .collect()
});

static SIN: LazyLock<Vec<i32>> = LazyLock::new(|| {
    (0..SIN_ENTRIES)
        .map(|i| {
            let angle = (i * 8) as f64 / f64::from(Fixed::ONE.raw());
            (angle.sin() * f64::from(Fixed::ONE.raw()) + 0.5) as i32
        })
        .collect()
});

/// The reciprocal of `i << 8` in 16.16; 0 for `i = 0`.
pub(crate) fn recip_table(i: i32) -> i32 {
    RECIP[(i + RECIP_HALF) as usize]
}

/// The root of `i` in 16.16, for `i` in `0x2000..0x8000`.
pub(crate) fn sqrt_table(i: i32) -> i32 {
    SQRT[(i - SQRT_RANGE.start) as usize]
}

/// `sin` of 16.16 radians.
pub fn sin(angle: Fixed) -> Fixed {
    let mut a = angle.raw();
    if a < 0 {
        while a < -PI {
            a += TWO_PI;
        }
    } else {
        while a > PI {
            a -= TWO_PI;
        }
    }
    let magnitude = a.abs();
    let quarter = if magnitude <= HALF_PI {
        magnitude
    } else {
        PI - magnitude
    };
    let value = SIN[((quarter + 4) >> 3) as usize];
    Fixed::from_raw(if a < 0 { -value } else { value })
}

/// `cos` of 16.16 radians.
pub fn cos(angle: Fixed) -> Fixed {
    sin(Fixed::from_raw(angle.raw().wrapping_add(HALF_PI)))
}

/// `1 + x + x²/2`, the game's `exp(x)`.
pub fn exp2(x: Fixed) -> Fixed {
    (x * x).sar(1) + x + Fixed::ONE
}

impl Fixed {
    /// Arithmetic shift right of the raw value.
    #[inline]
    #[must_use]
    pub const fn sar(self, bits: u32) -> Self {
        Self::from_raw(self.raw() >> bits)
    }

    /// Shift left of the raw value.
    #[inline]
    #[must_use]
    pub const fn shl(self, bits: u32) -> Self {
        Self::from_raw(self.raw().wrapping_shl(bits))
    }

    /// `(a << 16) / b` with the game's `idiv`; 0 where the game would fault on `b = 0`.
    #[inline]
    #[must_use]
    pub const fn div_or_zero(self, rhs: Self) -> Self {
        match self.checked_div_fx(rhs) {
            Some(value) => value,
            None => Self::ZERO,
        }
    }

    /// `a / x`, by the reciprocal table when `|x| ≤ 32`.
    #[must_use]
    pub fn div_recip(self, x: Self) -> Self {
        let raw = x.raw();
        if (-RECIP_LIMIT..=RECIP_LIMIT).contains(&raw) {
            self * Self::recip(x)
        } else {
            self.div_or_zero(x)
        }
    }

    /// `1 / x`, the bare table entry the game often multiplies with itself.
    #[must_use]
    pub fn recip(x: Self) -> Self {
        // `|x| == 32` indexes one past the end in the game's table: the next table's first
        // word. No shipped value reaches it.
        let index = (x.raw() >> 8).clamp(-RECIP_HALF, RECIP_HALF - 1);
        Self::from_raw(recip_table(index))
    }
}
