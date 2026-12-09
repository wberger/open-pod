// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::car::Transmission;
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{Car, WHEELS};
use crate::input::{Axis, Input};

/// Delay of a queued shift, 0.229 s.
const SHIFT_DELAY: Fixed = Fixed::from_raw(0x3A98);
/// A gear change waiting for its delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shift {
    /// One gear up.
    Up,
    /// Down, as far as the engine allows.
    Down,
}

/// Reverse gear.
pub(crate) const REVERSE: u8 = 8;
/// Hysteresis of the down-shift, 68000/65536.
const DOWN_HYSTERESIS: Fixed = Fixed::from_raw(0x1_09A0);
/// Neutral to first: the commanded speed above this folds back.
const NEUTRAL_FOLD: Fixed = Fixed::from_raw(0x29A_AAAA);
/// Neutral to first: factor of the fold.
const NEUTRAL_FOLD_FACTOR: Fixed = Fixed::from_raw(0xFFFD_0001_u32 as i32);
/// Neutral to first: factor below the fold.
const NEUTRAL_FACTOR: Fixed = Fixed::from_raw(0x1_2000);
/// Neutral to first: added below the fold, 250 rad/s.
const NEUTRAL_BASE: Fixed = Fixed::from_raw(0xFA_0000);
/// Share of the engine limit under which the lowest gears look the torque up there.
const CURVE_FLOOR_NUMERATOR: i32 = 3;
/// Saturation of the throttle and brake curves (`0x1CCCC`).
const CURVE_LIMIT: Fixed = Fixed::from_raw(0x1_CCCC);
/// Slope of those curves (`0x14000`).
const CURVE_SLOPE: Fixed = Fixed::from_raw(0x1_4000);
/// Torque share of human drivers.
const HUMAN_GAIN: Fixed = Fixed::from_raw(46000);

/// Who drives a car: a human's engine gives only [`HUMAN_GAIN`] of its torque. The tick reads it
/// from the driver's kind, bit 0 set for a human.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Driver {
    Human,
    Computer,
}
/// `60/2π`: rad/s to RPM (`0x98C9E`).
const RAD_TO_RPM: Fixed = Fixed::from_raw(0x9_8C9E);
/// Wheel speed at which the brake curve saturates.
const BRAKE_SPIN_LIMIT: Fixed = Fixed::from_raw(64 << 16);

fn ratio_scaled(value: Fixed, numerator: Fixed, denominator: Fixed) -> Fixed {
    if denominator == Fixed::ZERO {
        return Fixed::ZERO;
    }
    Fixed::from_raw(
        (i64::from(value.raw()) * i64::from(numerator.raw()) / i64::from(denominator.raw())) as i32,
    )
}

impl Car {
    /// The automatic gearbox's decision, as flags in the input.
    pub(crate) fn auto_shift(&mut self, input: &mut Input) {
        let gear = i32::from(self.gear);
        if gear > 1 && gear < 8 {
            input.0 &= !(Input::GEAR_UP | Input::GEAR_DOWN);
        } else if gear <= 1 {
            input.0 &= !Input::GEAR_UP;
        } else {
            input.0 &= !Input::GEAR_DOWN;
        }
        if self.shift_timer != Fixed::ZERO || self.parts[0].skid_hard {
            return;
        }

        if self.rpm > self.up_rpm && self.gear < self.gear_count && self.gear > 0 {
            input.0 |= Input::GEAR_UP;
            return;
        }
        if self.gear == 0 && (self.rpm > self.up_rpm_neutral || input.has(Input::ACCELERATE)) {
            input.0 |= Input::GEAR_UP;
            return;
        }

        let threshold = if gear == 1 || gear == 0 || self.gear == REVERSE {
            self.down_rpm
        } else {
            let g = self.gear as usize;
            ratio_scaled(
                self.up_rpm,
                self.ratio[g],
                self.ratio[g - 1] * DOWN_HYSTERESIS,
            )
        };
        let wants_down = (threshold > self.rpm && gear > 1 && gear < 8)
            || (self.rpm < self.down_rpm_neutral && gear == 1 && !input.has(Input::ACCELERATE));
        if wants_down {
            input.0 |= Input::GEAR_DOWN;
        }
    }

    /// Runs a due shift and queues a requested one.
    pub(crate) fn shift(&mut self, mut input: Input, dt: Fixed) {
        if self.shift_timer > Fixed::ZERO {
            self.shift_timer -= dt;
            if self.shift_timer > Fixed::ZERO {
                return;
            }
            input.0 &= !(Input::GEAR_UP | Input::GEAR_DOWN);
        }
        self.shift_timer = Fixed::ZERO;

        match self.shift {
            Some(Shift::Up) => self.shift_up(input),
            Some(Shift::Down) => self.shift_down(),
            None => {}
        }
        if input.has(Input::GEAR_UP) {
            self.shift = Some(Shift::Up);
            self.shift_timer = SHIFT_DELAY;
        } else if input.has(Input::GEAR_DOWN) {
            self.shift = Some(Shift::Down);
            self.shift_timer = SHIFT_DELAY;
        }
    }

    fn shift_up(&mut self, input: Input) {
        if self.gear < self.gear_count {
            if self.gear == 0 {
                self.rpm_cmd = if self.rpm_cmd > NEUTRAL_FOLD {
                    (self.rpm_cmd - NEUTRAL_FOLD) * NEUTRAL_FOLD_FACTOR + self.max_rpm
                } else {
                    self.rpm_cmd * NEUTRAL_FACTOR + NEUTRAL_BASE
                };
            } else {
                let g = self.gear as usize;
                self.rpm_cmd = ratio_scaled(self.rpm_cmd, self.ratio[g + 1], self.ratio[g]);
                if input.has(Input::ACCELERATE) {
                    self.rpm_cmd += self.rpm_up_rate * SHIFT_DELAY;
                }
            }
            self.gear += 1;
        } else if self.gear == REVERSE {
            self.gear = 0;
        }
        self.shift = None;
    }

    /// One press can drop several gears, as long as the engine stays under the limit.
    fn shift_down(&mut self) {
        if self.gear == 0 {
            self.gear = REVERSE;
            self.shift = None;
            return;
        }
        let mut rpm = self.rpm;
        let mut first = true;
        while self.gear > 0 && self.gear <= self.gear_count {
            let g = self.gear as usize;
            if !first {
                if g <= 1 {
                    break;
                }
                let limit = ratio_scaled(
                    self.up_rpm,
                    self.ratio[g],
                    self.ratio[g - 1] * DOWN_HYSTERESIS,
                );
                if rpm >= limit {
                    break;
                }
            }
            self.rpm_cmd = ratio_scaled(self.rpm_cmd, self.ratio[g - 1], self.ratio[g]);
            rpm = ratio_scaled(rpm, self.ratio[g - 1], self.ratio[g]);
            first = false;
            self.gear -= 1;
        }
        self.shift = None;
    }

    /// Commanded engine speed from the throttle: a digital pedal ramps it; an analog one in neutral
    /// sets it, `max · amount`, held below the top as the original's, so the revs hold for the
    /// start.
    ///
    /// *Port:* the original sets it so in gear too, and a partial throttle never reaches the
    /// automatic gearbox's shift speed, while easing off brakes hard on the engine. In gear an
    /// analog pedal ramps it as keys do and its amount scales the torque ([`Car::engine_torque`]);
    /// in neutral, eased off, the revs fall as with a key released.
    ///
    /// The sounds follow the pedal as on keys, analog or not.
    pub(crate) fn throttle(&mut self, input: Input, pedal: Axis, dt: Fixed) {
        if input.has(Input::ACCELERATE) {
            self.sound_throttle_pressed();
        } else if self.rpm_cmd > Fixed::ZERO {
            self.sound_throttle_released();
        }

        if self.gear == 0
            && input.has(Input::ACCELERATE)
            && let Axis::Analog(amount) = pedal
        {
            let mut rpm_cmd = self.max_rpm * amount;
            if rpm_cmd > self.max_rpm {
                rpm_cmd = self.max_rpm - Fixed::ONE;
            }
            self.rpm_cmd = rpm_cmd.max(self.released_rpm_cmd(dt));
            return;
        }
        if input.has(Input::ACCELERATE) {
            self.rpm_cmd += self.rpm_up_rate * dt;
            if self.rpm_cmd > self.max_rpm {
                self.rpm_cmd = self.max_rpm - Fixed::from_raw(1);
            }
        } else if self.rpm_cmd > Fixed::ZERO {
            self.rpm_cmd = self.released_rpm_cmd(dt);
        }
    }

    /// The commanded engine speed a tick after the throttle is released.
    fn released_rpm_cmd(&self, dt: Fixed) -> Fixed {
        (self.rpm_cmd - (self.rpm_down_rate * dt).sar(1)).max(Fixed::ZERO)
    }

    /// Drive torque and the engine speed; an analog throttle pressed scales the torque.
    pub(crate) fn engine_torque(&mut self, input: Input, pedal: Axis, driver: Driver) -> Fixed {
        if self.gear == 0 {
            self.rpm = self.rpm_cmd;
            self.end_deceleration();
            return Fixed::ZERO;
        }
        let accelerate = input.has(Input::ACCELERATE);
        let w = match self.transmission {
            Transmission::FourWheel | Transmission::Front | Transmission::Rear => {
                (self.parts[0].spin + self.parts[2].spin).sar(1)
            }
            Transmission::Unknown(_) => Fixed::ZERO,
        };
        let fights = accelerate
            && ((self.gear < REVERSE && w < Fixed::ZERO)
                || (self.gear == REVERSE && w > Fixed::ZERO));
        let ratio = self.ratio[self.gear as usize];
        let unclamped = w * ratio;
        self.rpm = unclamped
            .max(Fixed::ZERO)
            .min(self.max_rpm - Fixed::from_raw(1));
        if unclamped <= Fixed::ZERO {
            self.end_deceleration();
        }

        let floor = Fixed::from_raw(self.max_rpm.raw() / 4 * CURVE_FLOOR_NUMERATOR);
        let lookup = if (accelerate && self.gear != 1 && self.gear != REVERSE) || self.rpm > floor {
            self.rpm
        } else {
            floor
        };
        let error = (self.rpm_cmd - unclamped)
            .div_recip(self.max_rpm.sar(5))
            .sar(5);
        let curve = if error >= Fixed::ZERO {
            CURVE_LIMIT - CURVE_LIMIT.div_recip(Fixed::ONE + CURVE_SLOPE * error)
        } else {
            CURVE_LIMIT.div_recip(Fixed::ONE - CURVE_SLOPE * error) - CURVE_LIMIT
        };
        let gain = match driver {
            Driver::Human => HUMAN_GAIN,
            Driver::Computer => Fixed::ONE,
        };
        let index = ((lookup * RAD_TO_RPM).raw() >> 24) as usize;
        let torque = self.motor_curve.get(index).copied().unwrap_or_default();
        let mut drive = ratio * (torque * (curve * gain));
        if fights {
            drive = drive.shl(2);
        }
        if accelerate && let Axis::Analog(amount) = pedal {
            drive = drive * amount;
        }
        self.rpm_cmd = if accelerate {
            self.rpm_cmd.max(self.rpm)
        } else {
            self.rpm_cmd.min(self.rpm)
        };
        drive
    }

    /// Splits the drive torque to the wheels.
    pub(crate) fn split_torque(&self, drive: Fixed) -> [Fixed; WHEELS] {
        match self.transmission {
            Transmission::FourWheel => {
                let (front, rear) = (self.parts[0].radius, self.parts[1].radius);
                if front == rear {
                    let half = drive.sar(1);
                    [half; WHEELS]
                } else {
                    let share = Fixed::ONE.div_or_zero(front + rear);
                    let f = drive * (front * share);
                    let r = drive * (rear * share);
                    [f, r, f, r]
                }
            }
            Transmission::Front => [drive, Fixed::ZERO, drive, Fixed::ZERO],
            _ => [Fixed::ZERO, drive, Fixed::ZERO, drive],
        }
    }

    /// Brake torque per wheel, while the brake flag is set: a digital pedal builds up with the time
    /// held, an analog one is `max · amount`.
    pub(crate) fn brakes(&mut self, input: Input, pedal: Axis, dt: Fixed) -> [Fixed; WHEELS] {
        if !input.has(Input::BRAKE) {
            self.brake_timer = Fixed::ZERO;
            return [Fixed::ZERO; WHEELS];
        }
        let brake = match pedal {
            Axis::Analog(amount) => self.brake_max * amount,
            Axis::Digital => {
                self.brake_timer += dt;
                let mut brake = self.brake_rate * self.brake_timer;
                if brake >= self.brake_max {
                    brake = self.brake_max - Fixed::from_raw(1);
                    self.brake_timer -= dt;
                }
                brake
            }
        };
        std::array::from_fn(|i| {
            let spin = self.parts[i].spin;
            let s = spin.max(-BRAKE_SPIN_LIMIT).min(BRAKE_SPIN_LIMIT).sar(6);
            let g = if spin >= Fixed::ZERO {
                CURVE_LIMIT.div_or_zero(Fixed::ONE + CURVE_SLOPE * s) - CURVE_LIMIT
            } else {
                CURVE_LIMIT - CURVE_LIMIT.div_or_zero(Fixed::ONE - CURVE_SLOPE * s)
            };
            let share = if i % 2 == 0 {
                self.brake_balance
            } else {
                Fixed::ONE - self.brake_balance
            };
            (g * share) * brake
        })
    }

    /// Wheel speeds: free wheels integrate torque, grounded ones roll.
    pub(crate) fn wheel_spin(
        &mut self,
        torque: &[Fixed; WHEELS],
        brake: &[Fixed; WHEELS],
        dt: Fixed,
    ) {
        let dt8 = dt.shl(8);
        let ratio = self.ratio[self.gear as usize];
        let upper = self
            .max_rpm
            .div_or_zero(self.ratio[self.gear_count as usize]);
        let lower = self.max_rpm.div_or_zero(self.ratio[REVERSE as usize]);
        let z = self.rot[2];
        let rpm_cmd = self.rpm_cmd;

        for i in 0..WHEELS {
            let part = &mut self.parts[i];
            if part.on_ground {
                let along = part.vel.dot(part.rot[0]);
                let rolling = along.div_or_zero(part.radius);
                part.spin = if z.dot(part.normal) > Fixed::ZERO {
                    rolling
                } else {
                    -rolling
                };
                continue;
            }

            let before = part.spin;
            let engine_before = before * ratio;
            let step = Fixed::from_raw(
                (i64::from(torque[i].raw()) * i64::from(dt8.raw())
                    / i64::from(part.inertia.sar(8).raw())) as i32,
            );
            part.spin += step;
            if before >= Fixed::ZERO {
                if torque[i] < Fixed::ZERO && part.spin < Fixed::ZERO {
                    part.spin = Fixed::ZERO;
                }
            } else if torque[i] > Fixed::ZERO && part.spin > Fixed::ZERO {
                part.spin = Fixed::ZERO;
            }
            part.spin = part.spin.min(upper).max(lower);

            let crossed = (before > Fixed::ZERO && part.spin < Fixed::ZERO)
                || (before < Fixed::ZERO && part.spin > Fixed::ZERO);
            if crossed && brake[i] != Fixed::ZERO {
                part.spin = Fixed::ZERO;
                continue;
            }
            if part.spin == Fixed::ZERO || ratio == Fixed::ZERO {
                continue;
            }
            let engine = part.spin * ratio;
            let passed = (engine_before < rpm_cmd && engine > rpm_cmd)
                || (engine_before > rpm_cmd && engine < rpm_cmd);
            if passed {
                part.spin = rpm_cmd.div_or_zero(ratio);
            }
        }
        self.parts[crate::car::CHASSIS].spin = Fixed::ZERO;
    }

    /// Rolling resistance per wheel: negated, then shifted, which rounds down. Non-zero only on
    /// damaged wheels.
    pub(crate) fn rolling_resistance(&self) -> [Fixed; WHEELS] {
        std::array::from_fn(|i| {
            let part = &self.parts[i];
            (-(part.wheel_friction * part.spin)).sar(16)
        })
    }

    /// Aero force.
    pub(crate) fn aero(&self) -> FixedVec3 {
        if self.aero_x == Fixed::ZERO && self.aero_z == Fixed::ZERO {
            return FixedVec3::ZERO;
        }
        let vx = self.vel.dot(self.rot[0]).sar(8);
        let q = vx * vx;
        self.rot[0].scale(-(q * self.aero_x)) + self.rot[2].scale(-(q * self.aero_z))
    }
}
