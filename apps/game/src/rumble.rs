// SPDX-License-Identifier: GPL-3.0-or-later
//! Rumble from a car's tick: its impacts and the repair pulse, as gamepad motor effects. The
//! strengths, thresholds and times are the original's force-feedback effects'.
//!
//! ```text
//!  tick's first run: by view, the car ──▶ effects ──▶ Motors::admit (one per motor) ──▶ pending
//!  race loop: pending ──▶ the view's player's pads
//! ```
//!
//! A resimulated tick adds nothing: its first run rumbled.

use std::time::Duration;

use open_pod_math::Fixed;
use open_pod_physics::{Car, Impact, TICK_DT};

/// A tick's length.
const TICK: Duration =
    Duration::from_nanos((TICK_DT.raw() as u64 * 1_000_000_000) >> Fixed::FRAC_BITS);

// The shapes follow the sounds of the same events, in gilrs' 50 ms steps. An attack starts at
// nothing, so a sound loud from its start gets none.

/// The original's strength scale: 0 to this.
const FULL: f32 = 10_000.0;

/// Wall hits: strength per unit of impulse, and the least that plays.
const WALL_GAIN: f32 = 5_000.0;
const WALL_THRESHOLD: f32 = 1_500.0;
/// Hits on cars and objects: likewise.
const COLLISION_GAIN: f32 = 1_500.0;
const COLLISION_THRESHOLD: f32 = 1_000.0;
/// A hit's effect, as "choc voiture" (683 ms): full for 100 ms, half by 200 ms, faint from 350.
const HIT: Shape = Shape::new(400, 0, 300);

/// From this suspension speed a landing is big, else small.
const BIG_LANDING: f32 = 32.04;
/// A landing's strength per squared suspension speed, and the least a small one plays from.
const LANDING_GAIN: f32 = 40.0;
const LANDING_THRESHOLD: f32 = 600.0;
/// A small landing's strength below this is tripled.
const WEAK_LANDING: f32 = 2_000.0;
const WEAK_LANDING_BOOST: f32 = 3.0;
/// As "scrash" (765 ms): loud from its start, loudest at 150–200 ms, faint from 300.
const BIG_LANDING_SHAPE: Shape = Shape::new(750, 0, 500);
/// As "Petit scrash" (610 ms): rising for 50 ms, loud to 300 ms, faint from 400.
const SMALL_LANDING_SHAPE: Shape = Shape::new(500, 50, 250);

/// Bumps: strength per unit a wheel is pushed out of the road, the least that plays, and a short
/// jolt.
const BUMP_GAIN: f32 = 4_200.0;
const BUMP_THRESHOLD: f32 = 1_000.0;
const BUMP: Shape = Shape::new(100, 0, 50);

/// Each top of the repair pulse, once a second: a buzz at the original's gain, as "Réparation
/// voiture" (1275 ms): rising for 100 ms, then even. A second's, so the next pulse follows on.
const REPAIR_STRENGTH: f32 = 0.7;
const REPAIR: Shape = Shape::new(1_000, 100, 150);

/// A gamepad's two motors: the strong, low-frequency one and the weak, high-frequency one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Motor {
    Strong,
    Weak,
}

/// An effect's length, with its rise and its fall within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub(crate) length: Duration,
    pub(crate) attack: Duration,
    pub(crate) fade: Duration,
}

impl Shape {
    const fn new(length_ms: u64, attack_ms: u64, fade_ms: u64) -> Self {
        Self {
            length: Duration::from_millis(length_ms),
            attack: Duration::from_millis(attack_ms),
            fade: Duration::from_millis(fade_ms),
        }
    }
}

/// A motor effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rumble {
    pub(crate) motor: Motor,
    /// 0 to 1.
    pub(crate) strength: f32,
    pub(crate) shape: Shape,
}

/// The effects of a car's last tick: its impacts over their thresholds, the tick's largest bump,
/// and the repair pulse.
pub(crate) fn effects(car: &Car) -> Vec<Rumble> {
    let mut out: Vec<Rumble> = (car.impacts.iter())
        .filter(|impact| !matches!(impact, Impact::Bump(_)))
        .filter_map(|&impact| effect(impact))
        .collect();

    // A tick pushes every wheel; the original plays the largest.
    let largest_bump = (car.impacts.iter())
        .filter_map(|impact| match impact {
            Impact::Bump(along) => Some(*along),
            _ => None,
        })
        .max();
    out.extend(largest_bump.and_then(|along| effect(Impact::Bump(along))));

    if car.damage.pulse.topped {
        out.push(Rumble {
            motor: Motor::Weak,
            strength: REPAIR_STRENGTH,
            shape: REPAIR,
        });
    }
    out
}

/// An impact's effect, if it is over its threshold.
fn effect(impact: Impact) -> Option<Rumble> {
    let units = |value: Fixed| value.to_f32();
    let (motor, strength, shape) = match impact {
        Impact::Wall(impulse) => {
            let strength = units(impulse) * WALL_GAIN;
            (
                Motor::Strong,
                (strength > WALL_THRESHOLD).then_some(strength),
                HIT,
            )
        }
        Impact::Collision(impulse) => {
            let strength = units(impulse) * COLLISION_GAIN;
            let over = strength > COLLISION_THRESHOLD;
            (Motor::Strong, over.then_some(strength), HIT)
        }
        Impact::Landing(speed) => {
            let speed = units(speed);
            let strength = LANDING_GAIN * speed * speed;
            if speed > BIG_LANDING {
                (Motor::Strong, Some(strength), BIG_LANDING_SHAPE)
            } else {
                let boosted = if strength < WEAK_LANDING {
                    strength * WEAK_LANDING_BOOST
                } else {
                    strength
                };
                let over = strength > LANDING_THRESHOLD;
                (Motor::Strong, over.then_some(boosted), SMALL_LANDING_SHAPE)
            }
        }
        Impact::Bump(along) => {
            let strength = units(along) * BUMP_GAIN;
            (
                Motor::Weak,
                (strength > BUMP_THRESHOLD).then_some(strength),
                BUMP,
            )
        }
    };
    strength.map(|strength| Rumble {
        motor,
        strength: strength.min(FULL) / FULL,
        shape,
    })
}

/// What a motor plays, and until when.
#[derive(Clone, Copy, Debug)]
struct Playing {
    strength: f32,
    until: Duration,
}

/// A player's motors: one effect each, a stronger one cutting in.
#[derive(Clone, Debug, Default)]
pub(crate) struct Motors {
    strong: Option<Playing>,
    weak: Option<Playing>,
}

impl Motors {
    /// Of a tick's effects at `now`, those to start: per motor the strongest, unless a stronger
    /// one still plays.
    pub(crate) fn admit(&mut self, now: Duration, effects: &[Rumble]) -> Vec<Rumble> {
        let mut started = Vec::new();
        for motor in [Motor::Strong, Motor::Weak] {
            let strongest = (effects.iter())
                .filter(|effect| effect.motor == motor)
                .max_by(|a, b| a.strength.total_cmp(&b.strength));
            let Some(&effect) = strongest else {
                continue;
            };
            let playing = match motor {
                Motor::Strong => &mut self.strong,
                Motor::Weak => &mut self.weak,
            };
            let busy = playing.is_some_and(|p| now < p.until && p.strength > effect.strength);
            if !busy {
                *playing = Some(Playing {
                    strength: effect.strength,
                    until: now + effect.shape.length,
                });
                started.push(effect);
            }
        }
        started
    }

    /// Nothing plays any more.
    pub(crate) fn stop(&mut self) {
        *self = Self::default();
    }
}

/// The rumble of a race's views' players, for the race loop to play.
#[derive(Clone, Debug, Default)]
pub(crate) struct RaceRumble {
    /// By view.
    motors: Vec<Motors>,
    /// By view, the effects to start.
    pending: Vec<(usize, Rumble)>,
}

impl RaceRumble {
    /// A tick's effects, by view: its player's car, or `None` when a computer drives it.
    pub(crate) fn update<'a>(&mut self, ticks: u32, cars: impl Iterator<Item = Option<&'a Car>>) {
        let now = TICK * ticks;
        for (view, car) in cars.enumerate() {
            if self.motors.len() <= view {
                self.motors.resize_with(view + 1, Motors::default);
            }
            let Some(car) = car else {
                continue;
            };
            let started = self.motors[view].admit(now, &effects(car));
            self.pending
                .extend(started.into_iter().map(|effect| (view, effect)));
        }
    }

    /// The effects to start, by view.
    pub(crate) fn drain(&mut self) -> impl Iterator<Item = (usize, Rumble)> + '_ {
        self.pending.drain(..)
    }

    /// Nothing plays any more.
    pub(crate) fn stop(&mut self) {
        self.pending.clear();
        self.motors.iter_mut().for_each(Motors::stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rumble(impact: Impact) -> Option<Rumble> {
        effect(impact)
    }

    fn strength(impact: Impact) -> Option<f32> {
        rumble(impact).map(|effect| effect.strength)
    }

    #[test]
    fn hits_play_over_their_thresholds() {
        // Just under 0.3 × 5000 = 1500: not over; 1.0 × 5000 = 5000.
        let under = Fixed::from_raw(Fixed::ONE.raw() * 3 / 10);
        assert_eq!(strength(Impact::Wall(under)), None);
        assert_eq!(strength(Impact::Wall(Fixed::ONE)), Some(0.5));
        assert_eq!(strength(Impact::Collision(Fixed::from_f32(0.6))), None);
        assert_eq!(strength(Impact::Collision(Fixed::from_int(2))), Some(0.3));
        assert_eq!(strength(Impact::Collision(Fixed::from_int(100))), Some(1.0));
        let hit = rumble(Impact::Wall(Fixed::ONE)).map(|effect| (effect.motor, effect.shape));
        assert_eq!(hit, Some((Motor::Strong, HIT)));
    }

    #[test]
    fn landings_are_big_or_small() {
        let big = rumble(Impact::Landing(Fixed::from_int(33)));
        assert_eq!(
            big.map(|e| (e.strength, e.shape)),
            Some((1.0, BIG_LANDING_SHAPE))
        );

        // 40 × 3² = 360: under 600.
        assert_eq!(strength(Impact::Landing(Fixed::from_int(3))), None);
        // 40 × 5² = 1000, tripled.
        let small = rumble(Impact::Landing(Fixed::from_int(5)));
        assert_eq!(
            small.map(|e| (e.strength, e.shape)),
            Some((0.3, SMALL_LANDING_SHAPE))
        );
        // 40 × 10² = 4000.
        assert_eq!(strength(Impact::Landing(Fixed::from_int(10))), Some(0.4));
    }

    #[test]
    fn bumps_use_the_weak_motor() {
        assert_eq!(strength(Impact::Bump(Fixed::from_f32(0.2))), None);
        let bump = rumble(Impact::Bump(Fixed::ONE));
        assert_eq!(
            bump.map(|e| (e.motor, e.strength)),
            Some((Motor::Weak, 0.42))
        );
    }

    fn hit(strength: f32) -> Rumble {
        Rumble {
            motor: Motor::Strong,
            strength,
            shape: HIT,
        }
    }

    #[test]
    fn a_motor_takes_the_strongest_and_keeps_it() {
        let mut motors = Motors::default();
        let at = Duration::from_millis;

        assert_eq!(motors.admit(at(0), &[hit(0.3), hit(0.6)]), [hit(0.6)]);
        // Weaker while it plays: dropped; stronger: cuts in.
        assert_eq!(motors.admit(at(100), &[hit(0.4)]), []);
        assert_eq!(motors.admit(at(200), &[hit(0.8)]), [hit(0.8)]);
        // Once it ended, anything plays.
        assert_eq!(motors.admit(at(700), &[hit(0.1)]), [hit(0.1)]);
    }

    #[test]
    fn the_motors_are_apart() {
        let mut motors = Motors::default();
        let weak = Rumble {
            motor: Motor::Weak,
            strength: 0.1,
            shape: BUMP,
        };
        let started = motors.admit(Duration::ZERO, &[hit(0.9), weak]);
        assert_eq!(started, [hit(0.9), weak]);
    }
}
