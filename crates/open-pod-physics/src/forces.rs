// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{CHASSIS, Car, PARTS, WHEELS};
use crate::input::Input;

/// Slope hold works up to this speed.
const SLOPE_HOLD_SPEED: Fixed = Fixed::from_raw(0xA_0000);
/// Axle offsets differing from each other by this much count as asymmetric.
const ASYMMETRY: i32 = 0x2710;
/// Below this upward speed the brake holds the car on a slope.
const BRAKE_HOLD_CLIMB: Fixed = Fixed::from_raw(0x1770);

impl Car {
    /// The force that would remove each grounded part's sideways speed in one tick; the tyres clip
    /// it afterwards.
    pub(crate) fn lateral_constraint(&self, dt: Fixed) -> [FixedVec3; PARTS] {
        let n = self.parts.iter().filter(|p| p.on_ground).count() as i32;
        if n == 0 {
            return [FixedVec3::ZERO; PARTS];
        }
        let denominator = Fixed::from_raw((dt.raw() << 8).wrapping_mul(n));
        let k = -self.chassis_mass.sar(8).div_or_zero(denominator);

        let mut average = FixedVec3::ZERO;
        for part in self.parts.iter().filter(|p| !p.on_ground) {
            average += (part.pos - self.pos).cross(self.omega);
        }
        let average = average.scale(Fixed::recip(Fixed::from_int(n)));

        std::array::from_fn(|i| {
            let part = &self.parts[i];
            if !part.on_ground {
                return FixedVec3::ZERO;
            }
            let v = part.vel + average;
            let v = v - part.normal.scale(v.dot(part.normal));
            let v = v - part.rot[0].scale(v.dot(part.rot[0]));
            v.scale(k)
        })
    }

    /// Adds the traction force of each grounded wheel.
    pub(crate) fn add_traction(&self, forces: &mut [FixedVec3; PARTS], torque: &[Fixed; WHEELS]) {
        for i in 0..WHEELS {
            let part = &self.parts[i];
            if part.on_ground {
                forces[i] += part.rot[0].scale(torque[i].div_recip(part.radius));
            }
        }
    }

    /// Keeps a slow car from sliding down a slope.
    pub(crate) fn slope_hold(&self, forces: &mut [FixedVec3; PARTS], input: Input) {
        if self.vel.length() >= SLOPE_HOLD_SPEED {
            return;
        }
        let quarter = self.gravity.sar(2);
        let (front_x, rear_x) = (self.parts[0].offset.x, self.parts[1].offset.x);
        for (i, (part, force)) in self.parts.iter().zip(forces.iter_mut()).enumerate() {
            if !part.on_ground {
                continue;
            }
            let mut c = -(quarter * part.normal.z);
            if (front_x + rear_x).raw().wrapping_abs() > ASYMMETRY {
                let doubled = c + c;
                let d = front_x - rear_x;
                let lever = if i & 1 == 0 { rear_x } else { -front_x };
                c = if (-0x20_0000..=0x20_0000).contains(&d.raw()) {
                    (doubled * lever) * Fixed::recip(d)
                } else {
                    Fixed::from_raw(
                        (i64::from(doubled.raw()) * i64::from(lever.raw()) / i64::from(d.raw()))
                            as i32,
                    )
                };
            }
            let mut g = part.normal.scale(c);
            g.z += quarter;
            if !(input.has(Input::BRAKE) && self.vel.z < BRAKE_HOLD_CLIMB) {
                let lateral = part.normal.cross(part.rot[0]);
                g = lateral.scale(g.dot(lateral));
            }
            *force -= g;
        }
    }

    /// Road loads from the springs.
    pub(crate) fn road_loads(&self, springs: &[FixedVec3; WHEELS]) -> [FixedVec3; PARTS] {
        let mut loads = [FixedVec3::ZERO; PARTS];
        for i in 0..WHEELS {
            let part = &self.parts[i];
            if part.on_ground {
                let push = -springs[i].dot(part.normal);
                if push > Fixed::ZERO {
                    loads[i] = part.normal.scale(push);
                }
            }
        }
        let chassis = &self.parts[CHASSIS];
        if chassis.on_ground {
            loads[CHASSIS] = chassis.normal.scale(-(chassis.normal.z * self.gravity));
        }
        loads
    }

    /// Mean ground time of the wheels that have the road under them: tyre grip builds up over 16
    /// ticks after a landing.
    pub(crate) fn grip_age(&self) -> i32 {
        let z = self.rot[2];
        let sum: i32 = self.parts[..WHEELS]
            .iter()
            .filter(|p| p.contact_age > 0 && z.dot(p.normal) > Fixed::ZERO)
            .map(|p| p.contact_age)
            .sum();
        sum >> 2
    }
}
