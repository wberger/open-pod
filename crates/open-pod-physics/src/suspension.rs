// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{CHASSIS, Car, WHEELS};

/// Force limit of a spring.
const SPRING_LIMIT: Fixed = Fixed::from_raw(0x7_A120);
/// Longest suspension integration step, 1/60 s.
const MAX_STEP: i32 = 0x444;

impl Car {
    /// Spring and damper force per wheel.
    pub(crate) fn spring_forces(&self) -> [FixedVec3; WHEELS] {
        let z = self.rot[2];
        std::array::from_fn(|i| {
            let part = &self.parts[i];
            let force =
                -((part.offset.z - part.susp_rest) * part.stiffness) - part.susp_vel * part.damping;
            z.scale(force.max(-SPRING_LIMIT).min(SPRING_LIMIT))
        })
    }

    /// Integrates the travel in steps of at most [`MAX_STEP`].
    pub(crate) fn integrate_suspension(&mut self, dt: Fixed) {
        let steps = (dt.raw() + MAX_STEP - 1) / MAX_STEP;
        let step = Fixed::from_raw(dt.raw() / steps);
        let z = self.rot[2];
        for _ in 0..steps {
            let forces = self.spring_forces();
            for (i, force) in forces.iter().enumerate() {
                let part = &mut self.parts[i];
                let mut force = *force;
                force.z += part.weight.sar(16);
                let along = force.dot(z);
                let accel = i64::from(along.raw()) * i64::from(step.shl(8).raw())
                    / i64::from(part.mass.sar(8).raw());
                part.susp_vel += Fixed::from_raw(accel as i32);
                part.offset.z += part.susp_vel * step;
            }
        }
    }

    /// Positions and velocities of the parts from the chassis.
    pub(crate) fn update_parts(&mut self) {
        let [x, y, z] = self.rot;
        for i in 0..self.parts.len() {
            let at = self.parts[i].offset;
            let arm = FixedVec3::new(
                x.x * at.x + y.x * at.y + z.x * at.z,
                x.y * at.x + y.y * at.y + z.y * at.z,
                x.z * at.x + y.z * at.y + z.z * at.z,
            );
            let spin = self.omega.cross(arm);
            let part = &mut self.parts[i];
            part.pos = self.pos + arm;
            part.vel = self.vel + spin;
            if i != CHASSIS {
                part.vel += z.scale(part.susp_vel);
            }
        }
    }

    /// Limits the travel; a wheel bottoming out on the road lifts and tilts the chassis. Any change
    /// rebuilds the parts.
    pub(crate) fn clamp_suspension(&mut self) {
        let mut excess = [Fixed::ZERO; WHEELS];
        let (mut bottomed, mut changed) = (false, false);
        for (i, e) in excess.iter_mut().enumerate() {
            let part = &mut self.parts[i];
            if part.offset.z > part.susp_max {
                if part.on_ground {
                    *e = part.offset.z - part.susp_max;
                    bottomed = true;
                } else {
                    part.susp_vel = Fixed::ZERO;
                }
                part.offset.z = part.susp_max;
                changed = true;
            } else if part.offset.z < part.susp_min {
                part.susp_vel = Fixed::ZERO;
                part.offset.z = part.susp_min;
                changed = true;
            }
        }
        if bottomed {
            let [fr, rr, fl, rl] = excess;
            self.pos += self.rot[2].scale((fr + rr + fl + rl).sar(2));

            let pitch = ((fr + fl - rr - rl) * Fixed::recip(self.parts[0].offset.x)).sar(3);
            let roll = ((fl + rl - fr - rr) * Fixed::recip(-self.parts[0].offset.y)).sar(3);
            self.rot[0] += self.rot[2].scale(pitch);
            self.rot[0].normalize();
            self.rot[1] += self.rot[2].scale(roll);
            let _ = self.rot[1].normalize_len();

            self.rot[2] = self.rot[0].cross(self.rot[1]);
            self.rot[2].normalize();
            self.rot[1] = self.rot[2].cross(self.rot[0]);
            self.rot[1].normalize();
        }
        if changed {
            self.update_parts();
        }
    }
}
