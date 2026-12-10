// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Mat3, Mat4, Vec3};
use open_pod_formats::car::{Car, CarPart, ChassisPiece, DamageState};
use open_pod_formats::common::Mesh;

use crate::coords::from_pod_f32;
use crate::vehicle::{PartKind, body_origin};

/// Lift of the shadow over the road, in units.
const SHADOW_LIFT: f32 = 0.02;

/// Normals this aligned count as one face, whose shadow can blend between ticks.
const SAME_FACE: f32 = 0.9999;

/// A wheel at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelPose {
    /// Live suspension travel.
    pub travel: f32,
    /// Steering angle; positive steers right.
    pub steer: f32,
    /// Rolling angle.
    pub roll: f32,
}

/// Where a car's shadow lies, in POD axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowPose {
    /// On the road under the car.
    pub position: [f32; 3],
    /// Rows: forward, left, up.
    pub rows: [[f32; 3]; 3],
}

impl ShadowPose {
    fn lerp(&self, next: &Self, blend: f32) -> Self {
        let mix = |from: [f32; 3], to: [f32; 3]| Vec3::from(from).lerp(Vec3::from(to), blend);
        let x = mix(self.rows[0], next.rows[0]).normalize_or_zero();
        let z = mix(self.rows[2], next.rows[2]).normalize_or_zero();
        let y = z.cross(x).normalize_or_zero();
        let x = y.cross(z);
        Self {
            position: mix(self.position, next.position).to_array(),
            rows: [x.to_array(), y.to_array(), z.to_array()],
        }
    }
}

/// A car at one moment, for drawing. Values are in POD axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarPose {
    /// Position of the chassis part.
    pub chassis: [f32; 3],
    /// Orientation rows: X forward, Y left, Z up.
    pub rows: [[f32; 3]; 3],
    /// The wheels in the order of [`CarPart::WHEELS`].
    pub wheels: [WheelPose; 4],
    /// The shadow, if a face lies below the car.
    pub shadow: Option<ShadowPose>,
}

impl CarPose {
    /// From the chassis part's frame to the world, in renderer space.
    #[must_use]
    pub fn chassis_frame(&self) -> Mat4 {
        let [x, y, z] = self.rows.map(from_pod_f32);
        // Rows are the car's axes; in renderer space they are the columns (X, Z, −Y).
        Mat4::from_translation(from_pod_f32(self.chassis))
            * Mat4::from_mat3(Mat3::from_cols(x, z, -y))
    }

    /// The pose `blend` of the way from `self` to `next`. Between two ticks the axes stay
    /// close, so blending them linearly and re-normalising is enough.
    #[must_use]
    pub fn lerp(&self, next: &Self, blend: f32) -> Self {
        let mix = |from: [f32; 3], to: [f32; 3]| Vec3::from(from).lerp(Vec3::from(to), blend);
        let x = mix(self.rows[0], next.rows[0]).normalize_or_zero();
        let z = mix(self.rows[2], next.rows[2]).normalize_or_zero();
        let y = z.cross(x).normalize_or_zero();
        let z = x.cross(y);
        Self {
            chassis: mix(self.chassis, next.chassis).to_array(),
            rows: [x.to_array(), y.to_array(), z.to_array()],
            wheels: std::array::from_fn(|i| {
                let (from, to) = (self.wheels[i], next.wheels[i]);
                let lerp = |start: f32, end: f32| start + (end - start) * blend;
                WheelPose {
                    travel: lerp(from.travel, to.travel),
                    steer: lerp(from.steer, to.steer),
                    roll: lerp(from.roll, to.roll),
                }
            }),
            // Between different faces the shadow jumps, as it does in the game.
            shadow: match (self.shadow, next.shadow) {
                (Some(from), Some(to))
                    if Vec3::from(from.rows[2]).dot(Vec3::from(to.rows[2])) > SAME_FACE =>
                {
                    Some(from.lerp(&to, blend))
                }
                (_, to) => to,
            },
        }
    }
}

/// What places a car's models on its physics.
#[derive(Clone, Copy, Debug)]
pub struct CarRig {
    /// Where the body sits in the physics frame.
    body: [f32; 3],
    /// Wheel attachment points, X and Y.
    wheels: [[f32; 2]; 4],
    /// Half the height of the car's box: the body hangs this far below the chassis part.
    lowered: f32,
    /// Height of the chassis part.
    chassis_z: f32,
}

impl CarRig {
    /// Reads the geometry of a car.
    #[must_use]
    pub fn new(car: &Car) -> Self {
        let body = body_origin(car).to_f32_array();
        let chassis_z = car.params.part(CarPart::Chassis).offset.z.to_f32();
        Self {
            body,
            wheels: CarPart::WHEELS.map(|wheel| {
                let offset = car.params.part(wheel).offset.to_f32_array();
                [offset[0], offset[1]]
            }),
            lowered: chassis_z - body[2],
            chassis_z,
        }
    }

    /// Height of the chassis part above the origin of the car.
    #[must_use]
    pub fn chassis_height(&self) -> f32 {
        self.chassis_z
    }

    /// The meshes a close car is drawn with, for lighting them: every damage state of the body, as
    /// a race swaps them.
    #[must_use]
    pub fn close_meshes(car: &Car) -> Vec<(PartKind, &Mesh)> {
        let body = DamageState::ALL.into_iter().flat_map(|damage| {
            ChassisPiece::ALL.iter().map(move |&piece| {
                (
                    PartKind::Chassis { damage, piece },
                    &car.models.chassis_piece(damage, piece).mesh,
                )
            })
        });
        let wheels = car
            .models
            .wheels
            .iter()
            .zip(CarPart::WHEELS)
            .map(|(wheel, part)| (PartKind::Wheel(part), &wheel.mesh));
        body.chain(wheels).collect()
    }

    /// The transform of a model at a pose. A shadow without a face is not drawn, see
    /// [`CarPose::shadow`].
    #[must_use]
    pub fn transform(&self, kind: PartKind, pose: &CarPose) -> Mat4 {
        if let (PartKind::Shadow { .. }, Some(shadow)) = (kind, pose.shadow) {
            return shadow_transform(&shadow);
        }
        // The body hangs below the chassis part, along the car's up axis (renderer Y).
        let body = pose.chassis_frame() * Mat4::from_translation(Vec3::NEG_Y * self.lowered);
        let PartKind::Wheel(wheel) = kind else {
            return body;
        };
        let i = CarPart::WHEELS
            .iter()
            .position(|&w| w == wheel)
            .unwrap_or_default();
        let [ox, oy] = self.wheels[i];
        let state = pose.wheels[i];
        let centre = from_pod_f32([
            ox - self.body[0],
            oy - self.body[1],
            state.travel - self.body[2],
        ]);
        // Steering turns about the car's up axis, rolling about the axle (POD Y, render −Z).
        let steer = Mat4::from_rotation_y(-state.steer);
        let roll = Mat4::from_rotation_z(-state.roll);
        body * Mat4::from_translation(centre) * steer * roll
    }
}

/// The shadow on its face, lifted just enough not to fight with it in the depth buffer.
fn shadow_transform(shadow: &ShadowPose) -> Mat4 {
    let [x, y, z] = shadow.rows.map(from_pod_f32);
    let basis = Mat3::from_cols(x, z, -y);
    let position = from_pod_f32(shadow.position) + z * SHADOW_LIFT;
    Mat4::from_translation(position) * Mat4::from_mat3(basis)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32) -> CarPose {
        CarPose {
            chassis: [x, 0.0, 0.0],
            rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            wheels: [WheelPose {
                travel: x,
                steer: x,
                roll: x,
            }; 4],
            shadow: None,
        }
    }

    #[test]
    fn lerp_lies_between_the_poses_and_stays_orthonormal() {
        let (start, mut end) = (pose(0.0), pose(1.0));
        end.rows = [[0.8, 0.6, 0.0], [-0.6, 0.8, 0.0], [0.0, 0.0, 1.0]];
        let mid = start.lerp(&end, 0.5);
        assert!((mid.chassis[0] - 0.5).abs() < 1e-6);
        assert!((mid.wheels[0].roll - 0.5).abs() < 1e-6);
        let [x, y, z] = mid.rows.map(Vec3::from);
        assert!((x.length() - 1.0).abs() < 1e-5 && (y.length() - 1.0).abs() < 1e-5);
        assert!(x.dot(y).abs() < 1e-5 && z.dot(x).abs() < 1e-5);
    }

    #[test]
    fn blend_ends_at_the_poses() {
        let (a, b) = (pose(0.0), pose(1.0));
        assert_eq!(a.lerp(&b, 0.0).chassis, a.chassis);
        assert_eq!(a.lerp(&b, 1.0).chassis, b.chassis);
    }

    #[test]
    fn rolling_forward_moves_the_top_of_the_wheel_forward() {
        // Render space: forward is +X, up is +Y.
        let top = Mat4::from_rotation_z(-1.0_f32.to_radians()).transform_point3(Vec3::Y);
        assert!(top.x > 0.0);
    }

    #[test]
    fn positive_steering_turns_the_wheel_right() {
        // Render space: right is +Z.
        let front = Mat4::from_rotation_y(-0.1).transform_point3(Vec3::X);
        assert!(front.z > 0.0);
    }
}
