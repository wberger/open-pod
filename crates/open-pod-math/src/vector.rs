// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Fixed;

/// Three-component fixed-point vector, the `vec3` of the game files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FixedVec3 {
    /// X component (POD: forward on cars).
    pub x: Fixed,
    /// Y component (POD: left on cars).
    pub y: Fixed,
    /// Z component (POD: up).
    pub z: Fixed,
}

impl FixedVec3 {
    /// The zero vector.
    pub const ZERO: Self = Self::new(Fixed::ZERO, Fixed::ZERO, Fixed::ZERO);

    /// Creates a vector from its components.
    #[inline]
    pub const fn new(x: Fixed, y: Fixed, z: Fixed) -> Self {
        Self { x, y, z }
    }

    /// Creates a vector from raw 16.16 components.
    #[inline]
    pub const fn from_raw(x: i32, y: i32, z: i32) -> Self {
        Self::new(Fixed::from_raw(x), Fixed::from_raw(y), Fixed::from_raw(z))
    }

    /// Returns `true` if all components are zero.
    #[inline]
    pub fn is_zero(self) -> bool {
        self == Self::ZERO
    }

    /// Converts to `[x, y, z]` floats in POD's own coordinate system (Z up).
    #[inline]
    pub fn to_f32_array(self) -> [f32; 3] {
        [self.x.to_f32(), self.y.to_f32(), self.z.to_f32()]
    }

    /// Converts to a `glam` vector in POD's own coordinate system (Z up).
    #[cfg(feature = "glam")]
    #[inline]
    pub fn to_glam(self) -> glam::Vec3 {
        glam::Vec3::from_array(self.to_f32_array())
    }
}

/// Row-major 3×3 fixed-point matrix, the `mat33` of the game files.
///
/// The rows are the object's X, Y and Z axes expressed in the parent frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FixedMat3 {
    /// The three rows (X, Y, Z axis).
    pub rows: [FixedVec3; 3],
}

impl FixedMat3 {
    /// The identity matrix.
    pub const IDENTITY: Self = Self {
        rows: [
            FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
            FixedVec3::new(Fixed::ZERO, Fixed::ONE, Fixed::ZERO),
            FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE),
        ],
    };
}

impl std::ops::Add for FixedVec3 {
    type Output = Self;
    #[inline]
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl std::ops::AddAssign for FixedVec3 {
    #[inline]
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl std::ops::Sub for FixedVec3 {
    type Output = Self;
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl std::ops::SubAssign for FixedVec3 {
    #[inline]
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

impl std::ops::Neg for FixedVec3 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl FixedVec3 {
    /// Every component shifted right, the game's cheap halving.
    #[inline]
    #[must_use]
    pub const fn sar(self, bits: u32) -> Self {
        Self::new(self.x.sar(bits), self.y.sar(bits), self.z.sar(bits))
    }

    /// Every component times `s` by the integer multiply, not the FPU helper.
    #[inline]
    #[must_use]
    pub fn mul_fx(self, s: Fixed) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_conversion() {
        let v = FixedVec3::from_raw(0x1_0000, -0x8000, 0);
        assert_eq!(v.to_f32_array(), [1.0, -0.5, 0.0]);
        assert!(!v.is_zero());
        assert!(FixedVec3::ZERO.is_zero());
    }

    #[test]
    fn identity_has_unit_diagonal() {
        let m = FixedMat3::IDENTITY;
        assert_eq!(m.rows[0].x, Fixed::ONE);
        assert_eq!(m.rows[1].y, Fixed::ONE);
        assert_eq!(m.rows[2].z, Fixed::ONE);
        assert_eq!(m.rows[0].y, Fixed::ZERO);
    }

    #[cfg(feature = "glam")]
    #[test]
    fn glam_conversion() {
        let v = FixedVec3::from_raw(0x2_0000, 0, -0x1_0000);
        assert_eq!(v.to_glam(), glam::Vec3::new(2.0, 0.0, -1.0));
    }
}
