// SPDX-License-Identifier: GPL-3.0-or-later
use std::f32::consts::FRAC_PI_2;

use glam::Vec3;
use raylib::prelude::Camera3D;

use crate::convert;

/// Keeps the camera just short of the poles, where the look-at basis degenerates.
const PITCH_LIMIT: f32 = FRAC_PI_2 - 0.01;
const MIN_DISTANCE: f32 = 0.5;
const MAX_DISTANCE: f32 = 200.0;

/// Camera orbiting a target point (Y up), driven by yaw/pitch/distance.
///
/// Pure math: it can be updated and tested without a window and is converted to raylib's
/// camera only for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    /// Point the camera looks at.
    pub target: Vec3,
    /// Rotation around the Y axis in radians; 0 looks along -Z.
    pub yaw: f32,
    /// Elevation in radians; positive looks down at the target.
    pub pitch: f32,
    /// Distance from the target.
    pub distance: f32,
    /// Vertical field of view in degrees.
    pub fovy: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            distance: 10.0,
            fovy: 45.0,
        }
    }
}

impl OrbitCamera {
    /// Creates a camera that looks at the box `lo..hi` from the front-left, far enough away
    /// for the box to fill most of the view.
    pub fn framing(lo: Vec3, hi: Vec3) -> Self {
        let radius = ((hi - lo).length() * 0.5).max(MIN_DISTANCE);
        let fovy = Self::default().fovy;
        let distance = radius / (fovy.to_radians() * 0.5).sin();
        Self {
            target: (lo + hi) * 0.5,
            yaw: 0.75,
            pitch: 0.35,
            distance: distance.clamp(MIN_DISTANCE, MAX_DISTANCE),
            fovy,
        }
    }

    /// Rotates around the target.
    pub fn orbit(&mut self, d_yaw: f32, d_pitch: f32) {
        self.yaw = (self.yaw + d_yaw).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + d_pitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Moves towards (`steps > 0`) or away from the target; each step is 10 %.
    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * 0.9f32.powf(steps)).clamp(MIN_DISTANCE, MAX_DISTANCE);
    }

    /// Shifts the target in the view plane. `dx`/`dy` are fractions of the distance, so the
    /// same mouse movement pans the same amount on screen at any zoom level.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let forward = (self.target - self.position()).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        self.target += (right * dx + up * dy) * self.distance;
    }

    /// Eye position.
    pub fn position(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let offset = Vec3::new(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch);
        self.target + offset * self.distance
    }

    /// raylib camera for drawing.
    pub fn to_camera3d(&self) -> Camera3D {
        Camera3D::perspective(
            convert::vec3(self.position()),
            convert::vec3(self.target),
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
    fn position_is_at_distance_from_target() {
        let mut cam = OrbitCamera {
            target: Vec3::new(1.0, 2.0, 3.0),
            ..OrbitCamera::default()
        };
        cam.orbit(1.0, 0.4);
        assert!((cam.position().distance(cam.target) - cam.distance).abs() < 1e-4);
    }

    #[test]
    fn zero_angles_look_along_negative_z() {
        let cam = OrbitCamera::default();
        assert!(approx(cam.position(), Vec3::new(0.0, 0.0, 10.0)));
    }

    #[test]
    fn pitch_is_clamped_and_yaw_wraps() {
        let mut cam = OrbitCamera::default();
        cam.orbit(10.0, 10.0);
        assert!(cam.pitch < FRAC_PI_2);
        assert!((0.0..std::f32::consts::TAU).contains(&cam.yaw));
        cam.orbit(0.0, -20.0);
        assert!(cam.pitch > -FRAC_PI_2);
    }

    #[test]
    fn zoom_is_multiplicative_and_bounded() {
        let mut cam = OrbitCamera::default();
        cam.zoom(1.0);
        assert!((cam.distance - 9.0).abs() < 1e-4);
        cam.zoom(-1000.0);
        assert_eq!(cam.distance, MAX_DISTANCE);
        cam.zoom(1000.0);
        assert_eq!(cam.distance, MIN_DISTANCE);
    }

    #[test]
    fn pan_moves_target_in_view_plane() {
        let mut cam = OrbitCamera::default();
        cam.pan(0.1, 0.2);
        // Looking along -Z: right is +X, up is +Y.
        assert!(approx(cam.target, Vec3::new(1.0, 2.0, 0.0)));
    }

    #[test]
    fn framing_centres_the_box() {
        let cam = OrbitCamera::framing(Vec3::new(-2.0, 0.0, -1.0), Vec3::new(2.0, 1.0, 1.0));
        assert!(approx(cam.target, Vec3::new(0.0, 0.5, 0.0)));
        assert!(cam.distance > 2.0);
    }
}
