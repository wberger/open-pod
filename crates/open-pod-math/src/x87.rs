// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's FPU vector helpers, computed with integers.
//!
//! The game adds the constant `1.5·2^68` to a product and stores the sum as a double, whose low
//! dword is then `sum / 65536`. The x87 runs at its start-up extended precision (`fninit`), so each
//! addition rounds to 64 significant bits and the store to 53. All values are exact in `i128`,
//! which reproduces that rounding bit for bit.

use crate::tables::sqrt_table;
use crate::{Fixed, FixedVec3};

/// The "magic" addend: the double `0x4438000000000000`.
const MAGIC: i128 = 3 << 67;
/// Squared lengths from here on take the scaled branch of the root.
const LENGTH_SCALE_LIMIT: i128 = MAGIC + (1 << 47);
/// Significant bits of an x87 extended value.
const EXTENDED_BITS: u32 = 64;
/// Significant bits of a double.
const DOUBLE_BITS: u32 = 53;
/// Fractional bits of a 16.16 value, the scale between a product and a result.
const FRAC: u32 = 16;

/// Rounds to `bits` significant bits, ties to even.
fn round(value: i128, bits: u32) -> i128 {
    let magnitude = value.unsigned_abs();
    let length = u128::BITS - magnitude.leading_zeros();
    if length <= bits {
        return value;
    }
    let drop = length - bits;
    let half = 1u128 << (drop - 1);
    let rest = magnitude & ((1u128 << drop) - 1);
    let mut kept = magnitude >> drop;
    if rest > half || (rest == half && kept & 1 == 1) {
        kept += 1;
    }
    let rounded = (kept << drop) as i128;
    if value < 0 { -rounded } else { rounded }
}

/// An x87 addition: exact, then rounded to extended precision.
fn add(a: i128, b: i128) -> i128 {
    round(a + b, EXTENDED_BITS)
}

/// The low dword of `value` stored as a double, i.e. the low bits of its mantissa.
fn low_dword(value: i128) -> i32 {
    let rounded = round(value, DOUBLE_BITS).unsigned_abs();
    let length = u128::BITS - rounded.leading_zeros();
    let mantissa = if length >= DOUBLE_BITS {
        rounded >> (length - DOUBLE_BITS)
    } else {
        rounded << (DOUBLE_BITS - length)
    };
    mantissa as u32 as i32
}

fn product(a: Fixed, b: Fixed) -> i128 {
    i128::from(a.raw()) * i128::from(b.raw())
}

/// `round(a·b / 65536)` with the one addition the game does.
fn scaled(a: Fixed, b: Fixed) -> Fixed {
    Fixed::from_raw(low_dword(add(product(a, b), MAGIC)))
}

impl FixedVec3 {
    /// Dot product.
    #[must_use]
    pub fn dot(self, o: Self) -> Fixed {
        let sum = add(product(self.x, o.x), MAGIC);
        let sum = add(sum, product(self.y, o.y));
        let sum = add(sum, product(self.z, o.z));
        Fixed::from_raw(low_dword(sum))
    }

    /// Cross product. X and Y are rounded by the double store, Z by `fistp`.
    #[must_use]
    pub fn cross(self, o: Self) -> Self {
        let x = add(add(product(self.y, o.z), MAGIC), -product(self.z, o.y));
        let y = add(add(product(self.z, o.x), MAGIC), -product(self.x, o.z));
        let z = round(product(self.x, o.y) - product(self.y, o.x), EXTENDED_BITS);
        Self::from_raw(low_dword(x), low_dword(y), store_integer(z))
    }

    /// The vector times a scalar.
    #[must_use]
    pub fn scale(self, s: Fixed) -> Self {
        Self::new(scaled(self.x, s), scaled(self.y, s), scaled(self.z, s))
    }

    /// Length by the game's table root.
    #[must_use]
    pub fn length(self) -> Fixed {
        let sum = add(product(self.x, self.x), MAGIC);
        let sum = add(sum, product(self.y, self.y));
        let sum = add(sum, product(self.z, self.z));
        if sum >= LENGTH_SCALE_LIMIT {
            // The squared length no longer fits: scale it down by 2^16, root times 2^8.
            let scaled = add(add(sum, -MAGIC), MAGIC << FRAC);
            Fixed::from_raw(table_root(low_dword(scaled), Root::Scaled))
        } else {
            Fixed::from_raw(table_root(low_dword(sum), Root::Plain))
        }
    }

    /// The vector made unit, pre-scaled so its square fits.
    pub fn normalize(&mut self) {
        /// Components up to this size are scaled up first.
        const SMALL: i32 = 0x2000;
        /// Components beyond this size are scaled down first.
        const LARGE: i32 = 0x40_0000;
        /// The scaling step.
        const STEP: u32 = 8;

        let within = |v: &Self, limit: i32| {
            v.x.raw().wrapping_abs() <= limit
                && v.y.raw().wrapping_abs() <= limit
                && v.z.raw().wrapping_abs() <= limit
        };
        let (mut may_grow, mut may_shrink) = (true, true);
        while may_grow || may_shrink {
            if may_grow {
                if within(self, SMALL) {
                    *self = Self::new(self.x.shl(STEP), self.y.shl(STEP), self.z.shl(STEP));
                    may_shrink = false;
                    continue;
                }
                may_grow = false;
            }
            if may_shrink {
                if within(self, LARGE) {
                    may_shrink = false;
                } else {
                    *self = self.sar(STEP);
                    may_grow = false;
                }
            }
        }
        let inverse = Fixed::ONE.div_or_zero(self.length());
        *self = self.mul_fx(inverse);
    }

    /// Length, and the vector made unit. A zero vector becomes an axis.
    pub fn normalize_len(&mut self) -> Fixed {
        let length = self.length();
        if length == Fixed::ZERO {
            *self = if self.x != Fixed::ZERO || self.y != Fixed::ZERO {
                if self.x == Fixed::ZERO && self.z == Fixed::ZERO {
                    Self::new(self.x, Fixed::ONE, self.x)
                } else {
                    Self::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO)
                }
            } else {
                Self::new(self.x, self.x, Fixed::ONE)
            };
            return length;
        }
        let inverse = Fixed::ONE.div_or_zero(length);
        *self = Self::new(self.x * inverse, self.y * inverse, self.z * inverse);
        length
    }
}

/// `fistp` of a product scaled by 2^-16: nearest, ties to even.
fn store_integer(value: i128) -> i32 {
    let magnitude = value.unsigned_abs();
    let half = 1u128 << (FRAC - 1);
    let rest = magnitude & ((1u128 << FRAC) - 1);
    let mut kept = magnitude >> FRAC;
    if rest > half || (rest == half && kept & 1 == 1) {
        kept += 1;
    }
    let signed = if value < 0 {
        -(kept as i128)
    } else {
        kept as i128
    };
    i32::try_from(signed).unwrap_or(i32::MIN)
}

/// Which side of the table split the argument of the root came from.
#[derive(Clone, Copy)]
pub(crate) enum Root {
    /// The argument is the squared length.
    Plain,
    /// The argument is the squared length / 2^16.
    Scaled,
}

/// Picks the table index with 13 to 15 significant bits; each pair of bits halves the root.
pub(crate) fn table_root(argument: i32, kind: Root) -> i32 {
    /// (argument from, index shift right, halvings of the root), as the game's table.
    const STEPS: [(i32, i32, i32); 15] = [
        (0x2000_0000, 16, 0),
        (0x0800_0000, 14, 1),
        (0x0200_0000, 12, 2),
        (0x0080_0000, 10, 3),
        (0x0020_0000, 8, 4),
        (0x0008_0000, 6, 5),
        (0x0002_0000, 4, 6),
        (0x0000_8000, 2, 7),
        (0x0000_2000, 0, 8),
        (0x0000_0800, -2, 9),
        (0x0000_0200, -4, 10),
        (0x0000_0080, -6, 11),
        (0x0000_0020, -8, 12),
        (0x0000_0008, -10, 13),
        (0x0000_0002, -12, 14),
    ];
    /// In the scaled branch the root is 2^8 larger.
    const SCALED_HALVINGS: i32 = 8;

    for (from, shift, halvings) in STEPS {
        if (argument as u32) < from as u32 {
            continue;
        }
        let index = if shift >= 0 {
            argument >> shift
        } else {
            argument << -shift
        };
        let root = sqrt_table(index);
        return match kind {
            Root::Plain => root >> halvings,
            Root::Scaled if halvings <= SCALED_HALVINGS => root << (SCALED_HALVINGS - halvings),
            Root::Scaled => root >> (halvings - SCALED_HALVINGS),
        };
    }
    0
}
