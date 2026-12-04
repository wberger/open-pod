// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;

use crate::car::{CHASSIS, Car};
use crate::input::Input;

/// Rear-left wheel, whose slide the assist watches.
const REAR_LEFT: usize = 3;
/// Lateral speed from which the assist looks at the slide.
const SLIDE_SPEED: Fixed = Fixed::from_raw(0xBB80);
/// Total speed from which the assist acts.
const ASSIST_SPEED: Fixed = Fixed::from_raw(0x8_0000);
/// Slide (sine of its angle) from which the assist acts.
const ASSIST_SLIDE: Fixed = Fixed::from_raw(0x1770);

/// The counter-steer assist's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Assist {
    /// Not steering.
    #[default]
    Idle,
    /// Steering against a slide.
    Acting,
}

impl Car {
    /// Digital steering with counter-steer assist.
    pub(crate) fn steer_digital(&mut self, input: Input, dt: Fixed) {
        let speed = self.steer_speed;
        let assist = self.counter_steer();

        let (left, right) = (input.has(Input::LEFT), input.has(Input::RIGHT));
        let front = &mut self.parts[0];
        match (left, right) {
            (false, true) => {
                if front.steer < Fixed::ZERO {
                    self.steer_hold = Fixed::ZERO;
                    front.steer = Fixed::ZERO;
                }
                self.steer_hold += dt;
                front.steer += speed * dt;
            }
            (true, false) => {
                if front.steer > Fixed::ZERO {
                    self.steer_hold = Fixed::ZERO;
                    front.steer = Fixed::ZERO;
                }
                self.steer_hold -= dt;
                front.steer -= speed * dt;
            }
            (false, false) => {
                let step = dt * self.steer_recall;
                if front.steer < Fixed::ZERO {
                    self.steer_hold += step;
                    front.steer += speed * step;
                    if front.steer > Fixed::ZERO {
                        front.steer = Fixed::ZERO;
                    }
                } else if front.steer > Fixed::ZERO {
                    self.steer_hold -= step;
                    front.steer -= speed * step;
                    if front.steer < Fixed::ZERO {
                        front.steer = Fixed::ZERO;
                    }
                }
            }
            (true, true) => {}
        }
        front.steer = front.steer.max(-self.steer_max).min(self.steer_max);

        let steer = with_assist(front.steer, assist);
        self.set_steer(steer);
    }

    /// Analog steering: the wheels follow the amount at once, −1 full left to 1 full right; no
    /// recall. The response curves are the input's (`open-pod-input`), so the amount comes already
    /// shaped. *Port:* with the keys' counter-steer assist; the original's analog paths have none,
    /// and on a pad the car over-reacts to small corrections.
    pub(crate) fn steer_analog(&mut self, amount: Fixed) {
        let assist = self.counter_steer();
        self.set_steer(with_assist(amount * self.steer_max, assist));
    }

    /// The counter-steer assist: a slide against the steering, while yawing with it, takes the
    /// steering over. The angle it steers at, if it does.
    fn counter_steer(&mut self) -> Option<Fixed> {
        let [_, y, z] = self.rot;
        let lateral = self.parts[REAR_LEFT].vel.dot(y);

        let mut assist = None;
        if lateral.abs() > SLIDE_SPEED {
            let total = self.parts[REAR_LEFT].vel.length();
            if total > ASSIST_SPEED {
                let slide = lateral.div_or_zero(total);
                let yaw = self.omega.dot(z);
                let on = self.assist == Assist::Acting;
                let steer = self.parts[0].steer;
                let against = (slide > ASSIST_SLIDE
                    && steer < Fixed::ZERO
                    && (yaw < Fixed::ZERO || on))
                    || (slide < -ASSIST_SLIDE && steer > Fixed::ZERO && (yaw > Fixed::ZERO || on));
                if against {
                    assist = Some(slide.abs().sar(1).min(self.steer_max));
                }
            }
        }
        self.assist = if assist.is_some() {
            Assist::Acting
        } else {
            Assist::Idle
        };
        assist
    }

    /// Front wheels at `steer`, rear wheels against it by the car's rear steering.
    fn set_steer(&mut self, steer: Fixed) {
        let rear = if self.rear_steer == Fixed::ZERO {
            Fixed::ZERO
        } else {
            -(steer * self.rear_steer)
        };
        self.parts[0].steer = steer;
        self.parts[2].steer = steer;
        self.parts[1].steer = rear;
        self.parts[REAR_LEFT].steer = rear;
    }

    /// Wheel frames from the chassis, the steering and the road.
    pub(crate) fn update_wheel_frames(&mut self) {
        let chassis = self.rot;
        for i in 0..2 {
            let steer = self.parts[i].steer;
            let frame = if steer == Fixed::ZERO {
                chassis
            } else {
                let (sine, cosine) = (open_pod_math::sin(steer), open_pod_math::cos(steer));
                let [x, y, z] = chassis;
                let row_x = open_pod_math::FixedVec3::new(
                    cosine * x.x - sine * y.x,
                    cosine * x.y - sine * y.y,
                    cosine * x.z - sine * y.z,
                );
                let row_y = open_pod_math::FixedVec3::new(
                    sine * x.x + cosine * y.x,
                    sine * x.y + cosine * y.y,
                    sine * x.z + cosine * y.z,
                );
                [row_x, row_y, z]
            };
            self.parts[i].rot = frame;
            self.parts[i + 2].rot = frame;
        }
        self.parts[CHASSIS].rot = chassis;

        for part in &mut self.parts {
            if !part.on_ground {
                continue;
            }
            let [_, y, _] = part.rot;
            let mut up = part.normal - y.scale(part.normal.dot(y));
            if up.is_zero() {
                continue;
            }
            up.normalize();
            part.rot[2] = up;
            part.rot[0] = y.cross(up);
        }
    }
}

/// The steering, or the assist's angle on its side.
fn with_assist(steer: Fixed, assist: Option<Fixed>) -> Fixed {
    match assist {
        Some(angle) if steer > Fixed::ZERO => angle,
        Some(angle) => -angle,
        None => steer,
    }
}
