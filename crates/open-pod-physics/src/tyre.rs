// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{Car, PARTS};

/// Below this speed the lateral limit comes from the wheel load (`0xEA60`).
const SLOW_SPEED: Fixed = Fixed::from_raw(0xEA60);
/// Grip per terrain type: road, dirt, mud, grass, water, oil, ice, unused.
const TERRAIN_GRIP: [i32; 16] = [
    0x1_0000, 0xC350, 0x9C40, 0x61A8, 0, 0x3A98, 0x2710, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Sine of the slip angle of peak grip, per axle.
const SLIP_PEAK: Fixed = Fixed::from_raw(0x578E);
/// Slip beyond the peak counts this much less.
const SLIP_FLAT: Fixed = Fixed::from_raw(0x85FC);
/// Slope below the peak.
const SLIP_RISE: Fixed = Fixed::from_raw(0x8_8C92);
/// Slope above the peak.
const SLIP_FALL: Fixed = Fixed::from_raw(0x2_5E45);
/// Slip that makes a light skid.
const SKID_LIGHT: Fixed = Fixed::from_raw(0x4240);
/// Slip that makes a hard skid.
const SKID_HARD: Fixed = Fixed::from_raw(0x9470);
/// The friction "circle": product limit of the two forces, shifted by 8.
const FRICTION_PRODUCT: i32 = 0x1D_CD65;
/// The longitudinal limit it then gives.
const FRICTION_NUMERATOR: Fixed = Fixed::from_raw(0x1DCD_6500);

impl Car {
    /// Clips the wanted part forces to what the tyres transmit.
    pub(crate) fn tyre_forces(
        &mut self,
        wanted: &[FixedVec3; PARTS],
        loads: &[FixedVec3; PARTS],
    ) -> [FixedVec3; PARTS] {
        let mut out = [FixedVec3::ZERO; PARTS];
        if self.grounded_wheels() == 0 {
            for part in &mut self.parts {
                part.skid_hard = false;
                part.skid_light = false;
            }
            return out;
        }
        let quarter_weight = (-self.gravity).sar(2);
        // Below the speed limit the game reuses the last wheel's slip for the skid flags.
        let mut slip = Fixed::ZERO;
        for i in 0..PARTS {
            let part = &mut self.parts[i];
            let load = loads[i].dot(part.normal);
            if load <= Fixed::ZERO {
                part.skid_hard = false;
                part.skid_light = false;
                continue;
            }
            let w = part.rot[0];
            let l = part.normal.cross(w);
            let (mut fx, mut fy) = (wanted[i].dot(w), wanted[i].dot(l));
            let grip = Fixed::from_raw(TERRAIN_GRIP[part.terrain as usize]);
            let (mu_x, mu_y) = (part.grip_x * grip, part.grip_y * grip);
            let speed = part.vel.length();

            let lateral_max = if speed <= SLOW_SPEED {
                load * mu_y
            } else {
                slip = part.vel.dot(part.rot[1]).div_or_zero(speed);
                let mut s = slip;
                if s > SLIP_PEAK {
                    s = (s - SLIP_FLAT).max(SLIP_PEAK);
                }
                if s < -SLIP_PEAK {
                    s = (s + SLIP_FLAT).min(-SLIP_PEAK);
                }
                let off = s.abs() - SLIP_PEAK;
                if s.abs() < SLIP_PEAK {
                    ((Fixed::ONE - SLIP_RISE * (off * off)) * mu_y) * quarter_weight
                } else {
                    (((Fixed::ONE - SLIP_FALL * (off * off)) * mu_y) * quarter_weight)
                        .max(Fixed::ZERO)
                }
            };

            if fy.abs() > lateral_max {
                fy = if fy < Fixed::ZERO {
                    -lateral_max
                } else {
                    lateral_max
                };
                part.skid_light = slip.abs() > SKID_LIGHT;
                part.skid_hard = slip.abs() > SKID_HARD;
            } else {
                part.skid_light = false;
                part.skid_hard = false;
            }
            let mut lon_max = quarter_weight * mu_x;
            if lon_max.sar(8).raw().wrapping_mul(lateral_max.raw()) > FRICTION_PRODUCT {
                lon_max = Fixed::from_raw(FRICTION_NUMERATOR.raw() / lateral_max.raw());
            }
            if fx.abs() > lon_max {
                fx = if fx < Fixed::ZERO { -lon_max } else { lon_max };
                part.skid_hard = true;
            }
            out[i] = w.scale(fx) + l.scale(fy);
        }
        out
    }
}
