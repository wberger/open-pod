// SPDX-License-Identifier: GPL-3.0-or-later
//! Coordinate-system conversion. This is the only place where POD axes become renderer axes.
//!
//! POD is right-handed and Z-up: on a car, X points forward, Y to the left and Z up. The
//! renderer (raylib / OpenGL) is right-handed and Y-up. The mapping `(x, y, z) → (x, z, −y)`
//! is a proper rotation (−90° about X, determinant +1). It keeps handedness, so triangle
//! winding and cross products survive the conversion.

use glam::{Mat3, Mat4, Vec3};
use open_pod_math::{FixedMat3, FixedVec3};

/// Converts a POD position or direction into renderer space.
#[inline]
pub fn to_render(v: FixedVec3) -> Vec3 {
    from_pod_f32(v.to_f32_array())
}

/// Converts POD-space floats into renderer space.
#[inline]
pub fn from_pod_f32([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(x, z, -y)
}

/// A renderer-space transform taking the rows of `rotation` as the object's axes: a POD
/// point maps to `position + Σ local[i] · rows[i]`. The result applies that to points that
/// are already in renderer space.
fn placement(position: FixedVec3, rotation: FixedMat3) -> Mat4 {
    let [x, y, z] = rotation.rows.map(to_render);
    // In renderer space the local X, Y, Z axes of POD become the columns for render X, Y, Z
    // in the order (X, Z, −Y), mirroring `from_pod_f32`.
    let basis = Mat3::from_cols(x, z, -y);
    Mat4::from_translation(to_render(position)) * Mat4::from_mat3(basis)
}

/// Converts a decoration's or an animation's placement into a renderer-space transform. The game
/// draws them with the matrix's **columns** as the model's axes (the camera
/// rows are composed by dotting the columns), as its physics moves them: a POD point maps to
/// `position + Σ local[i] · column[i]`.
pub fn decoration(position: FixedVec3, rotation: FixedMat3) -> Mat4 {
    let [r0, r1, r2] = rotation.rows;
    let columns = FixedMat3 {
        rows: [
            FixedVec3::new(r0.x, r1.x, r2.x),
            FixedVec3::new(r0.y, r1.y, r2.y),
            FixedVec3::new(r0.z, r1.z, r2.z),
        ],
    };
    placement(position, columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_map_to_renderer_axes() {
        assert_eq!(from_pod_f32([1.0, 0.0, 0.0]), Vec3::X); // forward stays +X
        assert_eq!(from_pod_f32([0.0, 0.0, 1.0]), Vec3::Y); // up becomes +Y
        assert_eq!(from_pod_f32([0.0, 1.0, 0.0]), Vec3::NEG_Z); // left becomes −Z
    }

    #[test]
    fn decorations_take_the_columns_as_axes() {
        use open_pod_math::Fixed;
        let f = |x: f32, y: f32, z: f32| {
            FixedVec3::new(Fixed::from_f32(x), Fixed::from_f32(y), Fixed::from_f32(z))
        };
        // Columns: local X along POD Y, local Y along −X.
        let rotation = FixedMat3 {
            rows: [f(0.0, -1.0, 0.0), f(1.0, 0.0, 0.0), f(0.0, 0.0, 1.0)],
        };
        let m = decoration(f(10.0, 20.0, 30.0), rotation);
        let got = m.transform_point3(from_pod_f32([1.0, 0.0, 0.0]));
        assert!(
            got.abs_diff_eq(from_pod_f32([10.0, 21.0, 30.0]), 1e-5),
            "{got}"
        );
    }

    #[test]
    fn placement_matches_the_pod_formula() {
        use open_pod_math::Fixed;
        let f = |x: f32, y: f32, z: f32| {
            FixedVec3::new(Fixed::from_f32(x), Fixed::from_f32(y), Fixed::from_f32(z))
        };
        // 90° about POD Z: local X points along POD Y.
        let rotation = FixedMat3 {
            rows: [f(0.0, 1.0, 0.0), f(-1.0, 0.0, 0.0), f(0.0, 0.0, 1.0)],
        };
        let position = f(10.0, 20.0, 30.0);
        let m = placement(position, rotation);
        for local in [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.5, -1.0, 3.0]] {
            let pod = Vec3::from(position.to_f32_array())
                + rotation
                    .rows
                    .iter()
                    .zip(local)
                    .map(|(r, k)| Vec3::from(r.to_f32_array()) * k)
                    .sum::<Vec3>();
            let got = m.transform_point3(from_pod_f32(local));
            assert!(
                got.abs_diff_eq(from_pod_f32(pod.to_array()), 1e-5),
                "{got} vs {pod}"
            );
        }
    }

    #[test]
    fn handedness_is_preserved() {
        let (a, b) = ([1.0, 2.0, 3.0], [-2.0, 0.5, 1.0]);
        let pod_cross = Vec3::from(a).cross(Vec3::from(b));
        let converted = from_pod_f32(a).cross(from_pod_f32(b));
        assert!(converted.abs_diff_eq(from_pod_f32(pod_cross.to_array()), 1e-6));
    }
}
