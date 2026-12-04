// SPDX-License-Identifier: GPL-3.0-or-later
use std::f32::consts::FRAC_PI_2;

use glam::Vec3;
use raylib::prelude::Camera3D;

use crate::convert;

/// Keeps the view just short of straight up or down, where the look-at basis degenerates.
const PITCH_LIMIT: f32 = FRAC_PI_2 - 0.01;

/// Free-flying first-person camera (Y up), driven by position, yaw and pitch.
///
/// Pure math like [`crate::OrbitCamera`]; converted to raylib's camera only for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyCamera {
    /// Eye position.
    pub position: Vec3,
    /// Heading in radians; 0 looks along +X, positive turns towards −Z (to the left).
    pub yaw: f32,
    /// Elevation in radians; positive looks up.
    pub pitch: f32,
    /// Vertical field of view in degrees.
    pub fovy: f32,
}

impl Default for FlyCamera {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 10.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            fovy: 60.0,
        }
    }
}

impl FlyCamera {
    /// A camera at `position` looking towards `target`.
    pub fn looking_at(position: Vec3, target: Vec3) -> Self {
        let d = (target - position).normalize_or(Vec3::X);
        Self {
            position,
            yaw: (-d.z).atan2(d.x),
            pitch: d.y.clamp(-1.0, 1.0).asin().clamp(-PITCH_LIMIT, PITCH_LIMIT),
            ..Self::default()
        }
    }

    /// Unit view direction.
    pub fn forward(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        Vec3::new(cos_yaw * cos_pitch, sin_pitch, -sin_yaw * cos_pitch)
    }

    /// Unit vector to the right of the view, horizontal.
    pub fn right(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        Vec3::new(sin_yaw, 0.0, cos_yaw)
    }

    /// Turns the view.
    pub fn look(&mut self, d_yaw: f32, d_pitch: f32) {
        self.yaw = (self.yaw + d_yaw).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + d_pitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Moves along the view direction, to the right, and straight up (world Y).
    pub fn travel(&mut self, forward: f32, right: f32, up: f32) {
        self.position += self.forward() * forward + self.right() * right + Vec3::Y * up;
    }

    /// raylib camera for drawing.
    pub fn to_camera3d(&self) -> Camera3D {
        Camera3D::perspective(
            convert::vec3(self.position),
            convert::vec3(self.position + self.forward()),
            convert::vec3(Vec3::Y),
            self.fovy,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn zero_angles_look_along_x() {
        let cam = FlyCamera::default();
        assert!(approx(cam.forward(), Vec3::X));
        assert!(approx(cam.right(), Vec3::Z));
        assert!(approx(cam.right().cross(cam.forward()), Vec3::Y));
    }

    #[test]
    fn looking_at_points_at_the_target() {
        let target = Vec3::new(3.0, 7.0, -12.0);
        let cam = FlyCamera::looking_at(Vec3::new(1.0, 2.0, 3.0), target);
        let expected = (target - cam.position).normalize();
        assert!(approx(cam.forward(), expected));
    }

    #[test]
    fn travel_follows_the_view() {
        let mut cam = FlyCamera::default();
        cam.look(FRAC_PI_2, 0.0);
        cam.travel(2.0, 1.0, 3.0);
        // Turned left by 90°: forward is −Z, right is +X.
        assert!(approx(cam.position, Vec3::new(1.0, 13.0, -2.0)));
    }

    #[test]
    fn pitch_is_clamped() {
        let mut cam = FlyCamera::default();
        cam.look(0.0, 10.0);
        assert!(cam.pitch < FRAC_PI_2);
        assert!(cam.forward().y < 1.0);
    }
}
