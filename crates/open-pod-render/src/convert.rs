// SPDX-License-Identifier: GPL-3.0-or-later
//! Conversions between the `glam`/`open-pod-mesh` types and raylib's FFI math types.
//!
//! raylib-rs only ships `From` impls for an older `glam`, so the few conversions are written
//! out here.

use glam::{Mat4, Vec2, Vec3};
use open_pod_mesh::Rgba;
use raylib::prelude::{Color, Matrix, Vector2, Vector3};

/// Converts a vector.
pub fn vec3(v: Vec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

/// Converts a raylib vector back.
pub fn vec3_from(v: Vector3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Converts a 2-D vector.
pub fn vec2(v: Vec2) -> Vector2 {
    Vector2::new(v.x, v.y)
}

/// Converts an RGBA colour.
pub fn color([r, g, b, a]: Rgba) -> Color {
    Color::new(r, g, b, a)
}

/// Converts a transform.
///
/// raylib's `Matrix` is column-major like `glam`: `m0..m3` is the first column and
/// `m12..m14` hold the translation.
pub fn matrix(m: Mat4) -> Matrix {
    let [
        m0,
        m1,
        m2,
        m3,
        m4,
        m5,
        m6,
        m7,
        m8,
        m9,
        m10,
        m11,
        m12,
        m13,
        m14,
        m15,
    ] = m.to_cols_array();
    Matrix {
        m0,
        m1,
        m2,
        m3,
        m4,
        m5,
        m6,
        m7,
        m8,
        m9,
        m10,
        m11,
        m12,
        m13,
        m14,
        m15,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_ends_up_in_m12_to_m14() {
        let m = matrix(Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!((m.m12, m.m13, m.m14, m.m15), (1.0, 2.0, 3.0, 1.0));
        assert_eq!((m.m0, m.m5, m.m10), (1.0, 1.0, 1.0));
    }

    #[test]
    fn matches_raylib_semantics() {
        // raymath's MatrixRotateY puts sin(a) into m8 and -sin(a) into m2.
        let a = 0.5f32;
        let m = matrix(Mat4::from_rotation_y(a));
        assert!((m.m8 - a.sin()).abs() < 1e-6);
        assert!((m.m2 + a.sin()).abs() < 1e-6);
    }

    #[test]
    fn scalar_conversions() {
        assert_eq!(vec3(Vec3::new(1.0, 2.0, 3.0)), Vector3::new(1.0, 2.0, 3.0));
        assert_eq!(vec2(Vec2::new(1.0, 2.0)), Vector2::new(1.0, 2.0));
        assert_eq!(color([1, 2, 3, 4]), Color::new(1, 2, 3, 4));
    }
}
