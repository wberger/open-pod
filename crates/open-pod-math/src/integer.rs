// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's integer-only lengths: products truncated by `imul`/`shrd`, the square table and the
//! integer root (the table root of [`crate::x87`] without the FPU).

use crate::x87::{Root, table_root};
use crate::{Fixed, FixedVec3};

/// `hypot` takes the coarse branch from 100 on.
const HYPOT_LIMIT: i32 = 0x64_0000;
/// The square table covers `(−64, 64)`.
const SQUARES_LIMIT: i32 = 0x40_0000;
/// Index steps of the square table: `x / 256` near, `x / 16384` far.
const NEAR_SHIFT: u32 = 8;
const FAR_SHIFT: u32 = 14;
/// The far root is too small by this.
const FAR_ROOT_SHIFT: u32 = 6;

fn root(x: i32) -> Fixed {
    Fixed::from_raw(table_root(x, Root::Plain))
}

/// `√(a² + b²)`: from 100 on with both scaled down by 256.
#[must_use]
pub fn hypot(a: Fixed, b: Fixed) -> Fixed {
    let (a, b) = (a.abs(), b.abs());
    if a.raw() < HYPOT_LIMIT && b.raw() < HYPOT_LIMIT {
        return root((a * a + b * b).raw());
    }
    let (a, b) = (a.sar(NEAR_SHIFT), b.sar(NEAR_SHIFT));
    root((a * a + b * b).raw()).shl(NEAR_SHIFT)
}

/// The square table's entry for `x >> shift`: `(x / 2^shift)²` in units of 2^-16 · 2^(2·shift−16).
/// Exact, as the table holds `i²` for `i = x / 256` in 16.16.
fn square(x: Fixed, shift: u32) -> i32 {
    let i = x.raw() >> shift;
    i.wrapping_mul(i)
}

impl FixedVec3 {
    /// Length by the square table. Components must stay below `2^28` in size, the table's end.
    #[must_use]
    pub fn length_by_squares(self) -> Fixed {
        let near = [self.x, self.y, self.z]
            .iter()
            .all(|c| c.raw() < SQUARES_LIMIT && c.raw() > -SQUARES_LIMIT);
        let sum = |shift| {
            square(self.x, shift)
                .wrapping_add(square(self.y, shift))
                .wrapping_add(square(self.z, shift))
        };
        if near {
            root(sum(NEAR_SHIFT))
        } else {
            root(sum(FAR_SHIFT)).shl(FAR_ROOT_SHIFT)
        }
    }

    /// The length as [`Self::length_by_squares`], and the vector made unit. A zero length gives an
    /// axis, as [`Self::normalize_len`].
    pub fn normalize_len_by_squares(&mut self) -> Fixed {
        let length = self.length_by_squares();
        if length == Fixed::ZERO {
            let (zero, one) = (Fixed::ZERO, Fixed::ONE);
            *self = if self.x == zero && self.y == zero {
                Self::new(zero, zero, one)
            } else if self.x != zero || self.z != zero {
                Self::new(one, zero, zero)
            } else {
                Self::new(zero, one, zero)
            };
            return length;
        }
        *self = Self::new(
            self.x.div_recip(length),
            self.y.div_recip(length),
            self.z.div_recip(length),
        );
        length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(v: i32) -> Fixed {
        Fixed::from_int(v)
    }

    #[test]
    fn hypot_of_a_right_triangle() {
        assert_eq!(hypot(fx(3), fx(-4)), fx(5));
        assert_eq!(hypot(fx(300), fx(400)), fx(500));
    }

    #[test]
    fn a_vector_becomes_unit_with_its_length() {
        let mut v = FixedVec3::new(fx(0), fx(3), fx(4));
        assert_eq!(v.normalize_len_by_squares(), fx(5));
        assert!((v.y.to_f32() - 0.6).abs() < 1e-3 && (v.z.to_f32() - 0.8).abs() < 1e-3);

        // Too short for the table: an axis.
        let mut tiny = FixedVec3::from_raw(0, 0xFF, 0x80);
        assert_eq!(tiny.normalize_len_by_squares(), Fixed::ZERO);
        assert_eq!(tiny, FixedVec3::new(fx(1), fx(0), fx(0)));
    }
}
