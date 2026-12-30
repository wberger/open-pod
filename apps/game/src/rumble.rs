// SPDX-License-Identifier: GPL-3.0-or-later
//! Rumble from a car's tick: its impacts, the repair pulse, the body scraping the road and the
//! wheels sliding, as gamepad motor effects. The impacts' strengths and thresholds are the
//! original's force-feedback effects'; scraping and sliding are the port's.
//!
//! ```text
//!  tick's first run: by view, the car ──▶ effects ──▶ Motors::admit (one per motor) ──▶ pending
//!  race loop: pending ──▶ the view's player's pads
//! ```
//!
//! A resimulated tick adds nothing: its first run rumbled.

use std::time::Duration;

use open_pod_math::Fixed;
use open_pod_physics::{CHASSIS, Car, Impact, Part, TICK_DT, WHEELS};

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

/// The body scraping the road, as "dérape sur toit" (a loop): held while it lasts, from this
/// strength at a standstill to full at this speed.
const SCRAPE_STRENGTH: f32 = 0.3;
const SCRAPE_FULL_KMH: f32 = 100.0;
const KMH: f32 = 3.6;
/// A held effect: renewed this long before its end, or on a change of strength this large; its
/// fade is heard only once its cause stops.
const HELD: Shape = Shape::new(200, 0, 100);
const RENEW_AHEAD: Duration = Duration::from_millis(100);
const RENEW_STEP: f32 = 0.1;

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

/// How an effect goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Playback {
    /// Once, from each event.
    Once,
    /// Renewed each tick while its cause lasts.
    Held,
}

/// A motor effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rumble {
    pub(crate) motor: Motor,
    /// 0 to 1.
    pub(crate) strength: f32,
    pub(crate) shape: Shape,
    pub(crate) playback: Playback,
}

/// The effects of a car's last tick: its impacts over their thresholds, the tick's largest bump,
/// the repair pulse and the body scraping.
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
            playback: Playback::Once,
        });
    }
    // On its roof the wheels' squeal stops, as their sound.
    out.extend(scrape(car).or_else(|| slide(car)));
    out
}

/// The physics' hard skid threshold on a wheel's slip (the sine of its slip angle, ~35°): smoke
/// from there. Sliding rumbles from this strength there to full at the slip of 60°. Lighter
/// slides, with marks only, would rumble all the time on winding tracks.
const SKID_HARD: f32 = 0.5798;
const SLIDE_FULL: f32 = 0.866;
const SLIDE_STRENGTH: f32 = 0.2;

/// The wheels sliding hard on the road, as for their smoke: by the largest slip. A wheel locked or
/// spinning smokes too, and slides as at the threshold at least.
fn slide(car: &Car) -> Option<Rumble> {
    let slip = (car.parts[..WHEELS].iter())
        .filter(|part| part.on_ground && part.skid_hard)
        .map(|part| sideways_slip(part).max(SKID_HARD))
        .max_by(f32::total_cmp)?;
    let share = ((slip - SKID_HARD) / (SLIDE_FULL - SKID_HARD)).clamp(0.0, 1.0);
    Some(Rumble {
        motor: Motor::Weak,
        strength: SLIDE_STRENGTH + (1.0 - SLIDE_STRENGTH) * share,
        shape: HELD,
        playback: Playback::Held,
    })
}

/// A wheel's slip: its sideways speed over its speed, as the tyres take it.
fn sideways_slip(part: &Part) -> f32 {
    let speed = part.vel.length().to_f32();
    if speed <= f32::EPSILON {
        return 0.0;
    }
    (part.vel.dot(part.rot[1]).to_f32() / speed).abs()
}

/// The body sliding on the road, as for its sound: stronger the faster the car.
fn scrape(car: &Car) -> Option<Rumble> {
    let body = &car.parts[CHASSIS];
    if !(body.skid_light || body.skid_hard) {
        return None;
    }
    let speed = car.vel.length().to_f32() * KMH / SCRAPE_FULL_KMH;
    Some(Rumble {
        motor: Motor::Strong,
        strength: SCRAPE_STRENGTH + (1.0 - SCRAPE_STRENGTH) * speed.min(1.0),
        shape: HELD,
        playback: Playback::Held,
    })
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
        playback: Playback::Once,
    })
}

/// What a motor plays, and until when.
#[derive(Clone, Copy, Debug)]
struct Playing {
    strength: f32,
    until: Duration,
    playback: Playback,
}

/// A player's motors: one effect each, a stronger one cutting in.
#[derive(Clone, Debug, Default)]
pub(crate) struct Motors {
    strong: Option<Playing>,
    weak: Option<Playing>,
}

impl Motors {
    /// Of a tick's effects at `now`, those to start: per motor the strongest, unless a stronger
    /// one still plays. A held effect still playing goes on, renewed near its end or when its
    /// strength changed.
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
            let held_on = playing.is_some_and(|p| {
                p.playback == Playback::Held
                    && effect.playback == Playback::Held
                    && now + RENEW_AHEAD < p.until
                    && (p.strength - effect.strength).abs() < RENEW_STEP
            });
            if !busy && !held_on {
                *playing = Some(Playing {
                    strength: effect.strength,
                    until: now + effect.shape.length,
                    playback: effect.playback,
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
            playback: Playback::Once,
        }
    }

    fn scraping(strength: f32) -> Rumble {
        Rumble {
            motor: Motor::Strong,
            strength,
            shape: HELD,
            playback: Playback::Held,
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
            playback: Playback::Once,
        };
        let started = motors.admit(Duration::ZERO, &[hit(0.9), weak]);
        assert_eq!(started, [hit(0.9), weak]);
    }

    /// A car with its body sliding on the road at `kmh`.
    fn on_its_roof(kmh: f32) -> Car {
        use open_pod_formats::car::{CAR_PARAMS_SIZE, CarParams};
        use open_pod_math::FixedVec3;

        let params = CarParams::from_bytes([0; CAR_PARAMS_SIZE]);
        let mut car = Car::new(&params, &[], FixedVec3::ZERO);
        car.parts[CHASSIS].skid_hard = true;
        car.vel = FixedVec3::new(Fixed::from_f32(kmh / KMH), Fixed::ZERO, Fixed::ZERO);
        car
    }

    #[test]
    fn the_scraping_body_rumbles_by_speed() {
        let strength = |kmh| scrape(&on_its_roof(kmh)).map(|effect| effect.strength);
        assert_eq!(strength(0.0), Some(SCRAPE_STRENGTH));
        let half = strength(SCRAPE_FULL_KMH / 2.0).expect("scraping");
        assert!((half - 0.65).abs() < 0.01, "{half}");
        assert_eq!(strength(2.0 * SCRAPE_FULL_KMH), Some(1.0));

        let mut rolling = on_its_roof(50.0);
        rolling.parts[CHASSIS].skid_hard = false;
        assert_eq!(scrape(&rolling), None);
    }

    #[test]
    fn a_held_effect_goes_on_until_renewed() {
        let mut motors = Motors::default();
        let at = Duration::from_millis;

        assert_eq!(motors.admit(at(0), &[scraping(0.5)]), [scraping(0.5)]);
        // The next ticks: still playing, at about the same strength.
        assert_eq!(motors.admit(at(17), &[scraping(0.55)]), []);
        // Near its end, or stronger by a step: renewed.
        assert_eq!(motors.admit(at(110), &[scraping(0.55)]), [scraping(0.55)]);
        assert_eq!(motors.admit(at(130), &[scraping(0.7)]), [scraping(0.7)]);

        // A stronger hit cuts in; the scraping comes back once it ended.
        assert_eq!(
            motors.admit(at(150), &[hit(0.9), scraping(0.7)]),
            [hit(0.9)]
        );
        assert_eq!(motors.admit(at(300), &[scraping(0.7)]), []);
        assert_eq!(motors.admit(at(550), &[scraping(0.7)]), [scraping(0.7)]);
    }

    /// A car whose front left wheel slides at `angle` degrees off its heading.
    fn sliding(angle: f32, skid: (bool, bool)) -> Car {
        use open_pod_formats::car::{CAR_PARAMS_SIZE, CarParams};
        use open_pod_math::FixedVec3;

        let params = CarParams::from_bytes([0; CAR_PARAMS_SIZE]);
        let mut car = Car::new(&params, &[], FixedVec3::ZERO);
        let wheel = &mut car.parts[0];
        let (sin, cos) = angle.to_radians().sin_cos();
        wheel.rot[0] = FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO);
        wheel.rot[1] = FixedVec3::new(Fixed::ZERO, Fixed::ONE, Fixed::ZERO);
        wheel.vel = FixedVec3::new(
            Fixed::from_f32(20.0 * cos),
            Fixed::from_f32(20.0 * sin),
            Fixed::ZERO,
        );
        wheel.on_ground = true;
        (wheel.skid_light, wheel.skid_hard) = skid;
        car
    }

    #[test]
    fn sliding_wheels_rumble_by_their_slip() {
        let strength = |angle, skid| slide(&sliding(angle, skid)).map(|effect| effect.strength);
        let near =
            |value: Option<f32>, wanted: f32| value.is_some_and(|v| (v - wanted).abs() < 0.02);

        // Marks only: none.
        assert_eq!(strength(10.0, (false, false)), None);
        assert_eq!(strength(25.0, (true, false)), None);
        // Smoke: from the hard threshold (~35°) up to 60°.
        assert!(near(strength(35.5, (true, true)), SLIDE_STRENGTH));
        let middle = strength(48.0, (true, true));
        assert!(near(middle, 0.66), "{middle:?}");
        assert!(near(strength(70.0, (true, true)), 1.0));
        // Locked: straight on, yet smoking.
        assert!(near(strength(0.0, (false, true)), SLIDE_STRENGTH));
        assert_eq!(
            slide(&sliding(50.0, (true, true))).map(|e| e.motor),
            Some(Motor::Weak)
        );
    }

    #[test]
    fn the_roof_stops_the_wheels_rumble() {
        let mut car = sliding(50.0, (true, true));
        car.parts[CHASSIS].skid_hard = true;
        let motors: Vec<Motor> = effects(&car).iter().map(|effect| effect.motor).collect();
        assert_eq!(motors, [Motor::Strong]);
    }
}
