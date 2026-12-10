// SPDX-License-Identifier: GPL-3.0-or-later
//! A car's headlight: a low beam *(port)*.
//!
//! The car files have one lamp each, a cone that starts behind the car's centre, points slightly up
//! and gets brighter with distance, up to a hard end: it lights only what is far away. The port
//! keeps its intensity and length, and makes a headlight of it:
//!
//! ```text
//!        car                     d = p − position,  a = axis·d,  ρ² = |d|² − a²
//!   ┌───────────┐
//!   │           ├◄ nose         index = I · (1 − ρ²/(a·tanθ)²) · (1 − a/r)²
//!   └─O───────O─┘ ╲ ╲ ╲
//!   ───────────────────────     inside the cone (ρ < a·tanθ) and 0 < a < r
//!                 brightest here, fading to r
//! ```

use glam::{Mat4, Vec3};
use open_pod_formats::common::Light;

use crate::coords;

/// How far the beam is turned down from the file's axis, in radians.
const TILT: f32 = 0.2;
/// Half the cone's angle, in radians; the file's 0.92 lights the walls beside the car.
const HALF_ANGLE: f32 = 0.6;

/// A headlight, in its car's frame or the world (renderer space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Headlight {
    /// Where the beam starts.
    pub position: Vec3,
    /// Where it points, unit length.
    pub axis: Vec3,
    /// Its length.
    pub radius: f32,
    /// `tan²` of half its angle.
    pub tan2: f32,
    /// In light-index units.
    pub intensity: f32,
}

impl Headlight {
    /// The lamp of a car's file, in the car's frame: at the nose and turned down.
    #[must_use]
    pub fn new(light: &Light) -> Self {
        let file = coords::to_render(light.position);
        // The car points along X; left is −Z, so a turn about Z by a negative angle lowers the nose.
        let down = Mat4::from_rotation_z(-TILT);
        Self {
            position: Vec3::new(file.x.abs(), file.y, file.z),
            axis: down
                .transform_vector3(coords::to_render(light.rotation.rows[2]))
                .normalize_or_zero(),
            radius: light.radius.to_f32(),
            tan2: HALF_ANGLE.tan().powi(2),
            intensity: light.intensity.raw() as f32,
        }
    }

    /// The lamp in the world: `frame` takes the car's frame there.
    #[must_use]
    pub fn carried(&self, frame: Mat4) -> Self {
        Self {
            position: frame.transform_point3(self.position),
            axis: frame.transform_vector3(self.axis),
            ..*self
        }
    }

    /// The light-index contribution at `point`. The track's shader does the same per pixel.
    #[must_use]
    pub fn index_at(&self, point: Vec3) -> i32 {
        let d = point - self.position;
        let a = self.axis.dot(d);
        if a <= 0.0 || a >= self.radius {
            return 0;
        }
        let across = (d.length_squared() - a * a) / (a * a * self.tan2);
        let along = 1.0 - a / self.radius;
        (self.intensity * (1.0 - across).max(0.0) * along * along) as i32
    }
}

#[cfg(test)]
mod tests {
    use open_pod_formats::common::{LightDiffusion, LightKind};
    use open_pod_math::{Fixed, FixedMat3, FixedVec3};

    use super::*;

    /// A lamp like the files': behind the centre, the beam (row 2) along the car's X.
    fn lamp() -> Headlight {
        let at = |x, y, z| FixedVec3 {
            x: Fixed::from_f32(x),
            y: Fixed::from_f32(y),
            z: Fixed::from_f32(z),
        };
        Headlight::new(&Light {
            kind: LightKind::Cone,
            position: at(-3.0, 0.0, 1.0),
            rotation: FixedMat3 {
                rows: [at(0.0, 0.0, -1.0), at(0.0, 1.0, 0.0), at(1.0, 0.0, 0.0)],
            },
            radius: Fixed::from_f32(80.0),
            intensity: Fixed::from_raw(10000),
            diffusion: LightDiffusion::None,
            angle: Fixed::from_f32(0.9),
        })
    }

    fn pod(x: f32, y: f32, z: f32) -> Vec3 {
        coords::from_pod_f32([x, y, z])
    }

    /// The road just ahead is lit, brighter than farther on; not the car, nor what is behind it.
    #[test]
    fn the_road_ahead_is_lit_brightest_near_the_car() {
        const ROAD: f32 = -1.5;
        let lamp = lamp();
        let [near, middle, far] = [10.0, 30.0, 60.0].map(|x| lamp.index_at(pod(x, 0.0, ROAD)));
        assert!(
            near > middle && middle > far && far > 0,
            "{near} {middle} {far}"
        );
        assert_eq!(lamp.index_at(pod(0.0, 0.0, 0.0)), 0);
        assert_eq!(lamp.index_at(pod(-20.0, 0.0, ROAD)), 0);
        assert_eq!(lamp.index_at(pod(100.0, 0.0, ROAD)), 0);
    }

    /// It points down.
    #[test]
    fn the_beam_is_tilted_down() {
        let lamp = lamp();
        assert!(lamp.axis.y < 0.0 && lamp.axis.x > 0.9);
        assert!(lamp.index_at(pod(20.0, 0.0, -2.0)) > lamp.index_at(pod(20.0, 0.0, 4.0)));
    }

    /// It goes with its car.
    #[test]
    fn a_carried_lamp_moves_and_turns() {
        let lamp = lamp();
        let frame = Mat4::from_translation(Vec3::X * 100.0) * Mat4::from_rotation_y(1.0);
        let ahead = pod(10.0, 0.0, -1.0);
        let moved = lamp.carried(frame).index_at(frame.transform_point3(ahead));
        assert!((moved - lamp.index_at(ahead)).abs() <= 1);
    }
}
