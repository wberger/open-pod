// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3, exp2};

use crate::car::{Car, PARTS, WHEELS};
use crate::input::Input;

/// Share of the yaw torque removed.
const YAW_TORQUE_REMOVED: Fixed = Fixed::from_raw(0xF000);
/// Largest angular speed per axis.
const MAX_OMEGA: Fixed = Fixed::from_raw(0x2_49F0);
/// Limit of each velocity component for the kinematic yaw.
const KINEMATIC_SPEED: Fixed = Fixed::from_raw(0xA_0000);
/// Wall normals this flat count for the kinematic yaw.
const FLAT_WALL: i32 = 0x8000;
/// Air time before the air handling starts, in ticks.
const AIR_DAMPING_AFTER: i32 = 2;
/// Air time before the nose follows the flight path, in ticks.
const AIR_NOSE_AFTER: i32 = 4;
/// Angular damping in the air.
const AIR_DAMPING: Fixed = Fixed::from_raw(0xFFFC_8000_u32 as i32);
/// How fast the nose turns into the flight path.
const AIR_NOSE_RATE: Fixed = Fixed::from_raw(0xFFFE_F852_u32 as i32);
/// Speed (sum of components) for the nose to follow.
const AIR_NOSE_SPEED: i32 = 0x5_0000;
/// Speed (sum of components) for air steering.
const AIR_STEER_SPEED: i32 = 0x1E_0000;
/// Strength of air steering.
const AIR_STEER: Fixed = Fixed::from_raw(0x5A_0000);
/// Beyond this the axes are made orthogonal again.
const ORTHOGONAL_LIMIT: Fixed = Fixed::from_raw(0x64);
/// Air time when no part has been on the ground: a large start value.
const AIR_TIME_START: i32 = 0xF_4240;

fn manhattan(v: FixedVec3) -> i32 {
    v.x.raw()
        .wrapping_abs()
        .wrapping_add(v.y.raw().wrapping_abs())
        .wrapping_add(v.z.raw().wrapping_abs())
}

fn axis_step(torque: Fixed, dt8: Fixed, inertia: Fixed) -> Fixed {
    Fixed::from_raw(
        (i64::from(torque.raw()) * i64::from(dt8.raw()) / i64::from(inertia.sar(8).raw())) as i32,
    )
}

impl Car {
    /// Integrates the chassis.
    pub(crate) fn integrate_rigid_body(
        &mut self,
        forces: &[FixedVec3; PARTS],
        global: FixedVec3,
        _input: Input,
        dt: Fixed,
    ) {
        let mut force = global + self.ext_force;
        let mut torque = self.ext_torque;
        let z = self.rot[2];
        let mut yaw = torque.dot(z);

        // Forces act at the bottom of the wheel.
        for (part, applied) in self.parts.iter().zip(forces) {
            if !part.on_ground {
                continue;
            }
            force += *applied;
            let mut r = part.pos - self.pos - part.rot[2].scale(part.radius);
            if part.offset.z > part.susp_max {
                r -= z.scale(part.offset.z - part.susp_max);
            }
            torque += r.cross(*applied);
        }

        self.wall_impulses(force, dt);

        let flat_walls = self.parts[..WHEELS]
            .iter()
            .filter(|p| {
                p.col_depth != Fixed::ZERO
                    && !p.impulse.is_zero()
                    && z.dot(p.col_normal).raw().wrapping_abs() < FLAT_WALL
            })
            .count();

        let mut impulses = FixedVec3::ZERO;
        for part in &self.parts {
            impulses += part.impulse;
        }
        force += impulses;
        for part in &self.parts {
            if part.impulse.is_zero() {
                continue;
            }
            let r = part.pos - self.pos - z.scale(part.offset.z);
            let turn = r.cross(part.impulse);
            yaw += turn.dot(z);
            torque += turn;
        }
        torque -= z.scale(yaw * YAW_TORQUE_REMOVED);

        // Velocity and position: trapezoid, with the "zoom" factor on the time step.
        let before = self.vel;
        let dt8 = dt.shl(8);
        self.vel += force.scale(dt8.div_recip(self.chassis_mass.sar(8)));
        let mean = (before + self.vel).sar(1);
        let position_dt = dt * self.time_scale;
        self.pos += mean.mul_fx(position_dt);

        // Angular velocity in the body frame.
        let omega_before = self.omega;
        let [x, y, _] = self.rot;
        let a = FixedVec3::new(
            axis_step(torque.dot(x), dt8, self.inertia.x),
            axis_step(torque.dot(y), dt8, self.inertia.y),
            axis_step(torque.dot(z), dt8, self.inertia.z),
        );
        self.omega += FixedVec3::new(
            a.x * x.x + a.y * y.x + a.z * z.x,
            a.x * x.y + a.y * y.y + a.z * z.y,
            a.x * x.z + a.y * y.z + a.z * z.z,
        );
        let largest = self
            .omega
            .x
            .abs()
            .max(self.omega.y.abs())
            .max(self.omega.z.abs());
        if largest > MAX_OMEGA {
            self.omega = self.omega.scale(MAX_OMEGA.div_or_zero(largest));
        }
        let mut turn_rate = (omega_before + self.omega).sar(1);

        // Against a wall at low speed the steering turns the car directly.
        let wheels_down = self.grounded_wheels();
        if flat_walls > 0
            && wheels_down > 2
            && self.vel.x.abs() < KINEMATIC_SPEED
            && self.vel.y.abs() < KINEMATIC_SPEED
            && self.vel.z.abs() < KINEMATIC_SPEED
        {
            let forward = self.parts[0].spin + self.parts[2].spin > Fixed::ZERO
                || self.vel.dot(x) > Fixed::ZERO;
            let steer = self.parts[0].steer.shl(2);
            turn_rate += z.scale(if forward { -steer } else { steer });
        }

        if wheels_down == 0 && !self.parts[crate::car::CHASSIS].on_ground {
            turn_rate = self.air_handling(turn_rate, dt);
        }

        self.rot[0] += turn_rate.cross(self.rot[0]).scale(dt);
        self.rot[0].normalize();
        self.rot[1] += turn_rate.cross(self.rot[1]).scale(dt);
        self.rot[1].normalize();
        self.rot[2] = self.rot[0].cross(self.rot[1]);
        let off = self.rot[0].dot(self.rot[1]);
        if off > ORTHOGONAL_LIMIT || off < -ORTHOGONAL_LIMIT {
            self.rot[2].normalize();
            self.rot[1] = self.rot[2].cross(self.rot[0]);
        }
    }

    /// Damping, the nose following the flight path and air steering.
    fn air_handling(&mut self, turn_rate: FixedVec3, dt: Fixed) -> FixedVec3 {
        let mut air_time = AIR_TIME_START;
        for part in &self.parts {
            if part.contact_age < 0 {
                air_time = air_time.min(-part.contact_age);
            }
        }
        if air_time <= AIR_DAMPING_AFTER {
            return turn_rate;
        }
        self.omega = self.omega.scale(exp2(AIR_DAMPING * dt));
        let rate = self.omega;

        if air_time > AIR_NOSE_AFTER && !self.vel.is_zero() && manhattan(self.vel) > AIR_NOSE_SPEED
        {
            let mut direction = self.vel;
            direction.normalize();
            let keep = exp2(AIR_NOSE_RATE * dt);
            let toward = direction.scale(Fixed::ONE - keep);
            self.rot[0] = self.rot[0].scale(keep) + toward;
            let _ = self.rot[0].normalize_len();
            self.rot[2] = self.rot[0].cross(self.rot[1]);
            let _ = self.rot[2].normalize_len();
            self.rot[1] = self.rot[2].cross(self.rot[0]);
            let _ = self.rot[1].normalize_len();
        }
        if manhattan(self.vel) > AIR_STEER_SPEED {
            let push = (AIR_STEER * dt) * (-self.parts[0].steer);
            self.vel += self.rot[1].scale(push);
        }
        rate
    }
}
