// SPDX-License-Identifier: GPL-3.0-or-later
use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// Signed 16.16 fixed-point number (`1.0 == 0x1_0000`).
///
/// Arithmetic follows the game exactly: multiplication is a 64-bit product shifted right by
/// 16 (arithmetic shift, rounding toward negative infinity) and division is
/// `(a << 16) / b` with truncation toward zero, as produced by the Watcom `imul/shrd` and
/// `idiv` sequences in PODMMX.EXE.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fixed(i32);

impl Fixed {
    /// Number of fractional bits.
    pub const FRAC_BITS: u32 = 16;
    /// `0.0`
    pub const ZERO: Self = Self(0);
    /// `1.0`
    pub const ONE: Self = Self(1 << Self::FRAC_BITS);

    /// Wraps a raw 16.16 value as stored in the game files.
    #[inline]
    pub const fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    /// Returns the raw 16.16 representation.
    #[inline]
    pub const fn raw(self) -> i32 {
        self.0
    }

    /// Converts an integer to fixed point (saturating on overflow).
    #[inline]
    pub const fn from_int(value: i32) -> Self {
        Self(value.saturating_mul(1 << Self::FRAC_BITS))
    }

    /// Converts a float to the nearest fixed-point value (saturating).
    #[inline]
    pub fn from_f32(value: f32) -> Self {
        // `as` saturates for floats, which is the behaviour we want at the boundary.
        Self((value * Self::ONE.0 as f32).round() as i32)
    }

    /// Converts to `f32` (exact for every value with at most 24 significant bits).
    #[inline]
    pub const fn to_f32(self) -> f32 {
        self.0 as f32 / Self::ONE.0 as f32
    }

    /// Converts to `f64` (always exact).
    #[inline]
    pub fn to_f64(self) -> f64 {
        f64::from(self.0) / f64::from(Self::ONE.0)
    }

    /// The integer part, rounded toward negative infinity: `raw >> 16`, as the game's `sar`.
    #[inline]
    pub const fn to_int(self) -> i32 {
        self.0 >> Self::FRAC_BITS
    }

    /// Absolute value (wrapping for `i32::MIN`, like the game's `cdq/xor/sub` idiom).
    #[inline]
    #[must_use]
    pub const fn abs(self) -> Self {
        Self(self.0.wrapping_abs())
    }

    /// Fixed-point multiplication: `(a * b) >> 16`.
    #[inline]
    #[must_use]
    pub const fn mul_fx(self, rhs: Self) -> Self {
        Self(((self.0 as i64 * rhs.0 as i64) >> Self::FRAC_BITS) as i32)
    }

    /// Fixed-point division: `(a << 16) / b`, or `None` when `rhs` is zero.
    #[inline]
    pub const fn checked_div_fx(self, rhs: Self) -> Option<Self> {
        if rhs.0 == 0 {
            None
        } else {
            Some(Self(
                (((self.0 as i64) << Self::FRAC_BITS) / rhs.0 as i64) as i32,
            ))
        }
    }
}

impl fmt::Debug for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fixed({} ≈ {})", self.0, self.to_f64())
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.to_f64(), f)
    }
}

impl From<Fixed> for f32 {
    fn from(value: Fixed) -> Self {
        value.to_f32()
    }
}

impl Add for Fixed {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self(self.0.wrapping_add(rhs.0))
    }
}

impl AddAssign for Fixed {
    #[inline]
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Fixed {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.wrapping_sub(rhs.0))
    }
}

impl SubAssign for Fixed {
    #[inline]
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Neg for Fixed {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self(self.0.wrapping_neg())
    }
}

impl Mul for Fixed {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: Self) -> Self {
        self.mul_fx(rhs)
    }
}

impl Div for Fixed {
    type Output = Self;
    /// # Panics
    /// Panics on division by zero, like integer division. Use [`Fixed::checked_div_fx`]
    /// where the divisor comes from untrusted data.
    #[inline]
    fn div(self, rhs: Self) -> Self {
        self.checked_div_fx(rhs)
            .expect("fixed-point division by zero")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_integer_part_floors() {
        assert_eq!(Fixed::from_raw(0x2_8000).to_int(), 2);
        assert_eq!(Fixed::from_raw(-0x8000).to_int(), -1);
    }

    #[test]
    fn constants_and_conversions() {
        assert_eq!(Fixed::ONE.raw(), 0x1_0000);
        assert_eq!(Fixed::from_int(3).to_f32(), 3.0);
        assert_eq!(Fixed::from_f32(0.5).raw(), 0x8000);
        assert_eq!(Fixed::from_raw(-0x8000).to_f64(), -0.5);
    }

    #[test]
    fn multiplication_shifts_arithmetically_like_the_game() {
        let a = Fixed::from_f32(1.5);
        let b = Fixed::from_f32(-2.0);
        assert_eq!((a * b).to_f32(), -3.0);
        // -1 raw * 1 raw = -1 >> 16 = -1 (rounds toward negative infinity, not zero).
        assert_eq!(Fixed::from_raw(-1).mul_fx(Fixed::from_raw(1)).raw(), -1);
    }

    #[test]
    fn division_truncates_toward_zero() {
        let seven = Fixed::from_int(7);
        assert_eq!((seven / Fixed::from_int(2)).to_f32(), 3.5);
        assert_eq!(
            Fixed::from_raw(-1).checked_div_fx(Fixed::from_int(2)),
            Some(Fixed::ZERO)
        );
        assert_eq!(seven.checked_div_fx(Fixed::ZERO), None);
    }

    #[test]
    fn addition_wraps_instead_of_panicking() {
        let max = Fixed::from_raw(i32::MAX);
        assert_eq!((max + Fixed::from_raw(1)).raw(), i32::MIN);
    }
}
