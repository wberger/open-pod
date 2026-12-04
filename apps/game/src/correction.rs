// SPDX-License-Identifier: GPL-3.0-or-later
//! *Port:* a network race's cars eased after a rollback (`net_race.rs`). A wrong guess moves
//! the other cars at once; drawn, each keeps the step from where it was shown and lets it
//! fade, so it glides to its true place instead of jumping.
//!
//! ```text
//!  shown before ●─── step ───● after the rollback
//!  drawn: the car's pose moved by the step × weight; the weight falls 1 → 0, e^(−t/80 ms)
//! ```
//!
//! Only the drawing moves: the race, its checksums and the lighting keep the true poses.

use glam::{Mat3, Vec3};
use open_pod_mesh::CarPose;

/// The weight falls by e every this many microseconds: about a quarter second to fade.
const EASE_MICROS: f32 = 80_000.0;
/// A weight below this is gone.
const GONE: f32 = 0.01;
/// A step longer than this, in units (metres), is drawn as it is: a respawn, not a guess.
const SNAP: f32 = 5.0;
/// A step smaller than this, in units and in the turn's matrix entries, is none to see.
const UNSEEN: f32 = 1e-3;

/// The step a car was moved by, fading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Correction {
    /// From the true chassis to the shown one, POD axes.
    offset: Vec3,
    /// From the true orientation to the shown one.
    turn: Mat3,
    weight: f32,
}

/// Whether a correction still shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fading {
    Shows,
    Gone,
}

impl Correction {
    /// The step from the pose `fresh` after a rollback back to the pose `shown` before it;
    /// `None` when there is none to see, or too long to glide.
    pub(crate) fn between(shown: &CarPose, fresh: &CarPose) -> Option<Self> {
        let offset = Vec3::from(shown.chassis) - Vec3::from(fresh.chassis);
        let turn = axes(shown) * axes(fresh).transpose();
        let unseen = offset.length() < UNSEEN && turn.abs_diff_eq(Mat3::IDENTITY, UNSEEN);
        if unseen || offset.length() > SNAP {
            return None;
        }
        Some(Self {
            offset,
            turn,
            weight: 1.0,
        })
    }

    /// `pose` moved by what is left of the step.
    pub(crate) fn apply(&self, pose: &CarPose) -> CarPose {
        let axes = self.turn * axes(pose);
        let moved = CarPose {
            chassis: (Vec3::from(pose.chassis) + self.offset).to_array(),
            rows: [
                axes.x_axis.to_array(),
                axes.y_axis.to_array(),
                axes.z_axis.to_array(),
            ],
            wheels: pose.wheels,
            shadow: pose.shadow.map(|mut shadow| {
                shadow.position = (Vec3::from(shadow.position) + self.offset).to_array();
                shadow
            }),
        };
        pose.lerp(&moved, self.weight)
    }

    /// `micros` later.
    pub(crate) fn fade(&mut self, micros: u64) -> Fading {
        self.weight *= (-(micros as f32) / EASE_MICROS).exp();
        if self.weight < GONE {
            Fading::Gone
        } else {
            Fading::Shows
        }
    }
}

/// A pose's axes as the columns of a matrix.
fn axes(pose: &CarPose) -> Mat3 {
    Mat3::from_cols(
        Vec3::from(pose.rows[0]),
        Vec3::from(pose.rows[1]),
        Vec3::from(pose.rows[2]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_mesh::WheelPose;

    /// A car at `x`, turned `yaw` radians about the up axis.
    fn pose(x: f32, yaw: f32) -> CarPose {
        let (sin, cos) = yaw.sin_cos();
        CarPose {
            chassis: [x, 0.0, 0.0],
            rows: [[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]],
            wheels: [WheelPose::default(); 4],
            shadow: None,
        }
    }

    fn close(a: &CarPose, b: &CarPose) -> bool {
        let near = |p: [f32; 3], q: [f32; 3]| Vec3::from(p).distance(Vec3::from(q)) < 1e-4;
        near(a.chassis, b.chassis) && (0..3).all(|k| near(a.rows[k], b.rows[k]))
    }

    /// At first the car shows where it was; the step fades, and the car comes to its true
    /// pose, moving with it meanwhile.
    #[test]
    fn a_corrected_car_glides_to_its_place() {
        let (shown, fresh) = (pose(10.0, 0.1), pose(11.0, 0.0));
        let mut correction = Correction::between(&shown, &fresh).expect("a step");
        assert!(close(&correction.apply(&fresh), &shown));

        // The car drives on 2 units: still shown 1 behind, then less.
        let ahead = pose(13.0, 0.0);
        assert!(close(&correction.apply(&ahead), &pose(12.0, 0.1)));
        assert_eq!(correction.fade(80_000), Fading::Shows);
        let x = correction.apply(&ahead).chassis[0];
        assert!((12.6..12.7).contains(&x), "{x}");

        assert_eq!(correction.fade(400_000), Fading::Gone);
    }

    /// No step, nothing to ease; a long one jumps.
    #[test]
    fn only_a_short_step_glides() {
        assert_eq!(Correction::between(&pose(1.0, 0.0), &pose(1.0, 0.0)), None);
        assert_eq!(
            Correction::between(&pose(0.0, 0.0), &pose(SNAP + 1.0, 0.0)),
            None
        );
    }
}
