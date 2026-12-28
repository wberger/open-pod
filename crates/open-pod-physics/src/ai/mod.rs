// SPDX-License-Identifier: GPL-3.0-or-later
//! Computer drivers.
//!
//! ```text
//!   every tick, per AI car:
//!     dt × rubber band
//!     controller: brain (line cursor, context, handler)
//!                 aim at the target → steering, throttle/brake
//!                 reverse out when stuck
//!     the car's step (same physics as the player's)
//!     stuck detector, section events of the crossed beacons
//! ```
//!
//! *A deviation:* the driver's place on the track graph follows the port's [`Graph::follow`], not
//! the original's progress update.

mod brain;
mod lines;

use open_pod_formats::car::Gear;
use open_pod_formats::track::Competitor;
use open_pod_math::{Fixed, FixedVec3};

pub use lines::AiTrack;

use crate::Difficulty;
use crate::car::{CHASSIS, Car};
use crate::gearbox::Driver;
use crate::graph::{Graph, GraphPosition};
use crate::script::{Action, DriverEvent, Effect};
use crate::world::CollisionWorld;
use crate::{AnalogControls, Input};
use brain::{AiContext, Choice, Handler, NearbyCar, Relations};
use lines::Advance;
use open_pod_formats::track::{Constraint, LineKind};

/// Line points the pit and start constraints last.
const HOLD_POINTS: u8 = 200;
/// The pit handler's constraint.
const PIT_CONSTRAINT: Constraint = Constraint {
    kind: LineKind::Pit,
    duration: HOLD_POINTS,
    ..Constraint::NONE
};
/// Damage levels above this send a driver to the pits in a single race.
const PIT_DAMAGE: u32 = 4;

/// The wheels: front right, rear right, front left, rear left.
const FRONT_RIGHT: usize = 0;
const REAR_RIGHT: usize = 1;
const FRONT_LEFT: usize = 2;
const REAR_LEFT: usize = 3;
/// Steering positions: 0 full left … 31 full right, 15 straight.
const FULL_LEFT: u8 = 0;
const FULL_RIGHT: u8 = 31;
const STRAIGHT: i32 = 15;
const STEER_STEPS_SHIFT: u32 = 4;
/// A target this close ahead counts as behind.
const AIM_AHEAD: i32 = 1024;
/// Throttle bonus unless at full lock.
const BONUS: i32 = 2;
/// Speeds of the throttle rules.
const COAST_ABOVE: Fixed = Fixed::from_int(30);
const BRAKE_ABOVE: Fixed = Fixed::from_int(20);
/// The constraint while the countdown runs: no attacks.
const START_CONSTRAINT: Constraint = Constraint {
    kind: LineKind::StopAttack,
    duration: HOLD_POINTS,
    ..Constraint::NONE
};
/// Stuck detection: moved less than this in a tick, or within this of the anchor.
const STUCK_STEP: i32 = 13_108;
const STUCK_RANGE: Fixed = Fixed::from_int(3);
const STUCK_TIME: Fixed = Fixed::from_int(2);
const REVERSE_TIME: Fixed = Fixed::from_int(2);
/// The rubber band.
const BAND_NEAR: Fixed = Fixed::from_int(50);
const BAND_FAR: Fixed = Fixed::from_int(100);
const BAND_STEADY: Fixed = Fixed::from_int(4);
const BAND_DRIFT: i32 = 800;
const BAND_LOWEST: i32 = 59_000;
const BAND_SPAN: i32 = 2 * 3500;
const BAND_CATCH_UP: Fixed = Fixed::from_raw(90_000);
const BAND_SPEED_FLOOR: Fixed = Fixed::from_raw(32_768);
const BAND_MIN_WEIGHT: i32 = 9;
const BAND_WEIGHTS: (i32, i32) = (2, 50);
const BAND_SETTLE: i32 = 3;

/// The unstick reverse: a car that stays put too long reverses out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stuck {
    /// Time it has stayed put.
    Watching(Fixed),
    /// Time left to reverse.
    Reversing(Fixed),
}

impl Stuck {
    const WATCHING: Self = Self::Watching(Fixed::ZERO);

    /// The original's single timer: negative while reversing.
    #[cfg(test)]
    fn from_timer(raw: i32) -> Self {
        let timer = Fixed::from_raw(raw);
        if timer < Fixed::ZERO {
            Self::Reversing(-timer)
        } else {
            Self::Watching(timer)
        }
    }

    #[cfg(test)]
    fn timer(self) -> i32 {
        match self {
            Self::Watching(time) => time.raw(),
            Self::Reversing(left) => -left.raw(),
        }
    }
}

/// What the AI shares between its drivers.
#[derive(Clone, Copy, Debug, Default)]
pub struct AiShared {
    /// The selection's clock, summed over every driver's ticks.
    clock: i32,
    /// The rubber band's raise for the difficulty, set while the countdown runs.
    band_base: i32,
}

/// A car's place in the race, as the rubber band reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    /// 1 up.
    pub rank: u8,
    /// The lap.
    pub lap: u8,
}

/// The race around the AI this tick.
#[derive(Clone, Copy, Debug)]
pub struct RaceView<'a> {
    /// The track's collision world.
    pub world: &'a CollisionWorld,
    /// The driving lines.
    pub track: &'a AiTrack,
    /// Every car's standing, by car.
    pub standings: &'a [Standing],
    /// The car the rubber band measures against: the player's.
    pub reference: usize,
    /// The start countdown runs.
    pub countdown: bool,
    /// The race's difficulty.
    pub difficulty: Difficulty,
    /// Laps of the race.
    pub laps: u8,
    /// `Pistes cachees` run so far ([`crate::ScriptState::shortcut_reveals`]).
    pub shortcut_reveals: u32,
}

/// What [`AiDriver::drive`] leaves to [`AiDriver::follow`], once the crossings' chains ran.
#[derive(Clone, Copy, Debug)]
pub struct Driven {
    /// The chassis before the step.
    pub before: FixedVec3,
    /// The step's time, the rubber band's included.
    pub dt: Fixed,
}

/// The rubber band's record.
#[derive(Clone, Copy, Debug)]
struct RubberBand {
    k: i32,
    last: i32,
    weight: i32,
}

/// A computer driver.
#[derive(Clone, Debug)]
pub struct AiDriver {
    level: i32,
    choices: Vec<Choice>,
    /// The line point last passed.
    cursor: usize,
    /// Its place on the track graph.
    graph: Option<GraphPosition>,
    /// Where it aims.
    target: FixedVec3,
    attacked: Option<usize>,
    handler: Handler,
    handler_context: Relations,
    /// The constraint in force.
    constraint: Constraint,
    /// The unstick reverse.
    stuck: Stuck,
    anchor: FixedVec3,
    band: RubberBand,
}

impl AiDriver {
    /// A driver for a car on the grid.
    #[must_use]
    pub fn new(competitor: &Competitor, car: &Car, track: &AiTrack, graph: Option<&Graph>) -> Self {
        let place = car.graph_position;
        let cursor = track.nearest(graph, place, car.pos).unwrap_or_default();
        Self {
            level: competitor.level,
            choices: competitor.attacks.iter().map(Choice::of).collect(),
            cursor,
            graph: place,
            target: if graph.is_some() {
                track.point(cursor + 1)
            } else {
                FixedVec3::ZERO
            },
            attacked: None,
            handler: Handler::Follow,
            handler_context: Relations::NONE,
            constraint: Constraint::NONE,
            stuck: Stuck::WATCHING,
            anchor: FixedVec3::ZERO,
            band: RubberBand {
                k: Fixed::ONE.raw(),
                last: 0,
                weight: BAND_WEIGHTS.0,
            },
        }
    }

    /// Where it aims.
    #[must_use]
    pub fn target(&self) -> FixedVec3 {
        self.target
    }

    /// Its own place on the track graph: kept every tick and at section beacons.
    #[must_use]
    pub fn graph_position(&self) -> Option<GraphPosition> {
        self.graph
    }

    /// One tick of car `me`, up to its step. Then the chains of its crossings run
    /// ([`crate::Scripting::run_crossings`]), then [`Self::follow`] with what this returns.
    pub fn drive(
        &mut self,
        me: usize,
        cars: &mut [Car],
        race: &RaceView<'_>,
        shared: &mut AiShared,
        dt: Fixed,
    ) -> Driven {
        let world = race.world;
        let dt = dt * self.rubber_band(me, cars, world.graph.as_ref(), race, shared);
        let input = self.control(me, cars, race, shared, dt);
        let input = held_at_start(&cars[me], input);

        let car = &mut cars[me];
        let before = car.parts[CHASSIS].pos;
        car.step(input, AnalogControls::DIGITAL, world, dt, Driver::Computer);
        Driven { before, dt }
    }

    /// An autopilot's part of [`Self::drive`]: the controls for car `me`, its wheels steered,
    /// without the rubber band. The car ticks itself ([`Car::tick_steered`]), its crossings'
    /// chains run, then [`Self::follow`] runs. Not in the game: it drives the player's car for
    /// tests.
    pub fn steer(
        &mut self,
        me: usize,
        cars: &mut [Car],
        race: &RaceView<'_>,
        shared: &mut AiShared,
        dt: Fixed,
    ) -> Input {
        let input = self.control(me, cars, race, shared, dt);
        held_at_start(&cars[me], input)
    }

    /// After car `me`'s tick, which began at chassis position `before`, and its crossings' chains:
    /// the stuck check and the line's progress at the crossings.
    pub fn follow(
        &mut self,
        me: usize,
        cars: &[Car],
        race: &RaceView<'_>,
        before: FixedVec3,
        dt: Fixed,
    ) {
        let car = &cars[me];
        self.detect_stuck(car, before, dt);
        self.on_crossings(me, car, &car.effects, race);
    }

    /// The stuck timer starts afresh: every countdown frame and at "GO!", so the cars held on
    /// the grid never reverse.
    pub fn clear_stuck(&mut self) {
        self.stuck = Stuck::WATCHING;
    }

    /// The controller: the brain, the aim, the throttle rules, the unstick reverse.
    fn control(
        &mut self,
        me: usize,
        cars: &mut [Car],
        race: &RaceView<'_>,
        shared: &mut AiShared,
        dt: Fixed,
    ) -> Input {
        let (graph, track) = (race.world.graph.as_ref(), race.track);
        let car = &cars[me];
        let forward = car.vel.dot(car.rot[0]);
        let mode = self.think(me, cars, race, shared, dt);

        let car = &cars[me];
        let position = aim(self.target, car);
        let mut m = mode;
        if position != FULL_LEFT && position != FULL_RIGHT {
            m += BONUS;
        }
        // Unsigned, as the game compares: reversing counts as fast.
        let too_fast = self.constraint.speed() < forward.raw() as u32;
        if self.constraint.kind == LineKind::LimitSpeed && too_fast {
            m = 0;
        }
        let mut steer = Fixed::from_raw(
            (i32::from(position) - STRAIGHT).wrapping_mul(car.steer_max.raw()) >> STEER_STEPS_SHIFT,
        );
        if car.parts[FRONT_RIGHT].spin < Fixed::ZERO {
            steer = -steer;
        }
        let mut input = if m == brain::MODE_COAST {
            if forward > COAST_ABOVE {
                Input::NONE
            } else {
                Input::ACCELERATE
            }
        } else if m >= brain::MODE_COAST {
            Input::ACCELERATE
        } else if forward > BRAKE_ABOVE || (self.constraint.kind == LineKind::Pit && mode < 0) {
            Input::BRAKE
        } else {
            Input::ACCELERATE
        };

        let car = &mut cars[me];
        if let Stuck::Reversing(left) = self.stuck {
            let left = left - dt;
            if left > Fixed::ZERO {
                self.stuck = Stuck::Reversing(left);
                car.gear = Gear::Reverse;
            } else {
                // What the reverse overran counts as time stuck.
                self.stuck = Stuck::Watching(-left);
                car.gear = Gear::Neutral;
                if let (Some(graph), Some(at)) = (graph, self.graph) {
                    self.graph = Some(graph.relocate(car.parts[CHASSIS].pos, at));
                }
                let found = track
                    .nearest_recovery(car.pos)
                    .or_else(|| track.nearest(graph, self.graph, car.pos));
                if let Some(cursor) = found {
                    self.cursor = cursor;
                }
                self.target = track.point(self.cursor + 1);
                self.constraint = Constraint::NONE;
            }
            input = Input::ACCELERATE;
        }

        car.parts[FRONT_RIGHT].steer = steer;
        car.parts[FRONT_LEFT].steer = steer;
        let rear = if car.rear_steer == Fixed::ZERO {
            Fixed::ZERO
        } else {
            -(steer * car.rear_steer)
        };
        car.parts[REAR_RIGHT].steer = rear;
        car.parts[REAR_LEFT].steer = rear;
        input
    }

    /// The brain: follows the line, then runs the handler, picking a new one when the cars around
    /// change. Gives the throttle request.
    fn think(
        &mut self,
        me: usize,
        cars: &[Car],
        race: &RaceView<'_>,
        shared: &mut AiShared,
        dt: Fixed,
    ) -> i32 {
        let (graph, track, countdown) = (race.world.graph.as_ref(), race.track, race.countdown);
        let (seen, context) = brain::context(me, cars, self.attacked);
        self.follow_line(&cars[me], graph, track);

        let kind = self.constraint.kind;
        if kind == LineKind::Pit {
            // Keeps the pit handler.
        } else if countdown {
            self.handler = Handler::Follow;
            self.handler_context = Relations::NONE;
            self.constraint = START_CONSTRAINT;
        } else if kind == LineKind::StopAttack {
            if self.handler != Handler::Follow {
                self.handler = Handler::FollowReset;
                self.handler_context = Relations::NONE;
            }
        } else if brain::key(context) != self.handler_context {
            brain::select(
                &mut shared.clock,
                dt,
                context,
                &self.choices,
                &mut self.handler,
                &mut self.handler_context,
            );
        }
        self.run_handler(me, cars, &seen, context, track)
    }

    fn run_handler(
        &mut self,
        me: usize,
        cars: &[Car],
        seen: &[NearbyCar],
        context: Relations,
        track: &AiTrack,
    ) -> i32 {
        let mut ai = AiContext {
            me,
            cars,
            seen,
            context,
            line: (track.point(self.cursor), track.point(self.cursor + 1)),
            target: &mut self.target,
            attacked: &mut self.attacked,
            handler: &mut self.handler,
            handler_context: &mut self.handler_context,
            mode: 0,
        };
        ai.run(track.point(self.cursor + 1));
        let mode = ai.mode;
        if self.handler == Handler::Pit {
            self.constraint = PIT_CONSTRAINT;
        }
        mode
    }

    /// The line cursor: on to the next point, the constraint's duration counted down, and at a fork the
    /// graph place checked.
    fn follow_line(&mut self, car: &Car, graph: Option<&Graph>, track: &AiTrack) {
        if let (Some(graph), Some(at)) = (graph, self.graph) {
            self.graph = Some(graph.follow(car.pos, at));
        }
        let advance = lines::advance(track, &mut self.cursor, car.pos);
        if advance == Advance::Stay {
            return;
        }
        self.target = track.point(self.cursor + 1);
        if self.constraint.duration > 1 {
            self.constraint.duration -= 1;
        } else {
            self.constraint = Constraint::NONE;
        }
        if advance == Advance::Reached
            && let (Some(graph), Some(at)) = (graph, self.graph.as_mut())
        {
            lines::check_fork(graph, at, car.pos);
        }
    }

    /// After the tick: a car that stays within 3 for 2 s reverses for 2 s.
    fn detect_stuck(&mut self, car: &Car, before: FixedVec3, dt: Fixed) {
        let Stuck::Watching(stuck) = self.stuck else {
            return;
        };
        let after = car.parts[CHASSIS].pos;
        let moved = lines::flat_manhattan(after - before);
        let from_anchor = lines::flat_manhattan(after - self.anchor);
        if from_anchor >= STUCK_RANGE {
            self.anchor = after;
        }
        self.stuck = if moved.raw() < STUCK_STEP || from_anchor < STUCK_RANGE {
            let stuck = stuck + dt;
            if stuck > STUCK_TIME && car.rot[2].z > Fixed::ZERO {
                Stuck::Reversing(REVERSE_TIME)
            } else {
                Stuck::Watching(stuck)
            }
        } else {
            Stuck::WATCHING
        };
    }

    /// The section, constraint and pit events of crossed beacons, in chain order. `me` is the
    /// driver's racer.
    pub fn on_crossings(&mut self, me: usize, car: &Car, effects: &[Effect], race: &RaceView<'_>) {
        let track = race.track;
        for effect in effects {
            let Action::Driver(event, at) = effect.action else {
                continue;
            };
            match event {
                DriverEvent::Section => {
                    if let Some(&section) = track.section_events.get(&at) {
                        self.enter_section(car, section, race);
                    }
                }
                DriverEvent::Constraint => {
                    if let Some(&constraint) = track.constraint_events.get(&at)
                        && constraint != Constraint::NONE
                    {
                        self.constraint = constraint;
                    }
                }
                DriverEvent::PitDecision => {
                    if let Some(&section) = track.pit_events.get(&at) {
                        self.consider_pit(me, car, section, race);
                    }
                }
            }
        }
    }

    /// Into the pits with repair zones on the track, a pit line open to the racer, its damage
    /// levels above 4, and before the last lap has begun.
    fn consider_pit(&mut self, me: usize, car: &Car, section: usize, race: &RaceView<'_>) {
        if race.world.repair_zones.is_empty() {
            return;
        }
        let Some(line) = race.track.pit_line(section, me) else {
            return;
        };
        let damage: u32 = car.damage.marks.iter().map(|m| u32::from(m.level)).sum();
        let lap = race.standings.get(me).map_or(0, |s| s.lap);
        if damage > PIT_DAMAGE && lap < race.laps {
            self.cursor = line.start;
            self.target = race.track.point(self.cursor + 1);
            self.handler = Handler::Pit;
            self.constraint = PIT_CONSTRAINT;
        }
    }

    /// Takes a line of the section: the chosen one, else the first of the section's first arc.
    fn enter_section(&mut self, car: &Car, section: usize, race: &RaceView<'_>) {
        let (track, graph) = (race.track, race.world.graph.as_ref());
        if track.sections.get(section).is_none_or(Vec::is_empty) {
            return;
        }
        let speed = car.vel.length_by_squares();
        let chosen = track
            .choose(section, self.level, speed, race.shortcut_reveals)
            .or_else(|| {
                let arc = *graph?.outgoing(section).first()?;
                let line = usize::try_from(*graph?.arc_trails(arc).first()?).ok()?;
                Some((line, *track.sections[section].get(line)?))
            });
        let Some((index, line)) = chosen else {
            return;
        };
        self.cursor = line.start;
        self.constraint = line.constraint;
        self.target = track.point(self.cursor + 1);
        if let Some(graph) = graph
            && let Some(arc) = AiTrack::arc_of(graph, section, index)
        {
            self.graph = Some(graph.follow(car.pos, GraphPosition { arc, index: 0 }));
        }
    }

    /// The time scale of this car's tick: slower ahead of the player, faster behind, pulled towards
    /// the speed that closes the gap when near.
    fn rubber_band(
        &mut self,
        me: usize,
        cars: &[Car],
        graph: Option<&Graph>,
        race: &RaceView<'_>,
        shared: &mut AiShared,
    ) -> Fixed {
        let (Some(graph), Some(mine)) = (graph, self.graph) else {
            return Fixed::ONE;
        };
        let reference = race.reference;
        let Some(theirs) = cars.get(reference).and_then(|c| c.graph_position) else {
            return Fixed::ONE;
        };
        if reference == me {
            return Fixed::ONE;
        }
        let standing = |i: usize| race.standings.get(i).copied().unwrap_or_default();
        let gap = Gap::measure(
            &cars[me],
            &cars[reference],
            (graph.distance(mine), graph.distance(theirs)),
            graph.length(),
            (standing(me), standing(reference)),
        );
        if race.countdown {
            shared.band_base = match race.difficulty {
                Difficulty::Hard => 6000,
                Difficulty::Normal => 3000,
                Difficulty::Easy => 0,
            };
            self.band = RubberBand {
                k: Fixed::ONE.raw(),
                last: gap.dist.raw(),
                weight: BAND_WEIGHTS.0,
            };
            return Fixed::ONE;
        }
        self.band.update(&gap, shared.band_base)
    }
}

/// What the rubber band measures between a car and its reference.
#[derive(Clone, Copy, Debug)]
struct Gap {
    /// Along the lap, or straight across when near.
    dist: Fixed,
    /// +1 when the car ranks behind its reference, −1 ahead.
    sign: i32,
    rank: u8,
    /// The reference ahead along the car's heading.
    ahead: Fixed,
    their_speed: Fixed,
    my_speed: Fixed,
}

impl Gap {
    fn measure(
        car: &Car,
        other: &Car,
        (mine, theirs): (Fixed, Fixed),
        length: Fixed,
        (own, their): (Standing, Standing),
    ) -> Self {
        let mut dist = (mine - theirs).abs();
        if own.lap != their.lap {
            dist = length - dist;
        }
        if dist < BAND_NEAR {
            let near = lines::flat_manhattan(car.pos - other.pos);
            if near < BAND_NEAR {
                dist = near;
            }
        }
        Self {
            dist,
            sign: match their.rank.cmp(&own.rank) {
                std::cmp::Ordering::Less => 1,
                std::cmp::Ordering::Greater => -1,
                std::cmp::Ordering::Equal => 0,
            },
            rank: own.rank,
            ahead: (other.pos - car.pos).dot(car.rot[0]),
            their_speed: other.vel.length(),
            my_speed: car.vel.length(),
        }
    }
}

impl RubberBand {
    /// One race tick of the band.
    fn update(&mut self, gap: &Gap, base: i32) -> Fixed {
        let dist = gap.dist;
        let drift = gap.sign * BAND_DRIFT;
        if (dist.raw().wrapping_sub(self.last)).wrapping_abs() < BAND_STEADY.raw()
            && dist < BAND_FAR
        {
            self.weight += 1;
        } else {
            if dist.raw() > self.last || dist > BAND_FAR {
                self.k = self.k.wrapping_add(drift / self.weight);
            } else {
                self.k = self.k.wrapping_sub(drift / (2 * self.weight));
            }
            self.last = dist.raw();
            self.weight -= BAND_SETTLE;
        }
        let upper = BAND_SPAN + BAND_LOWEST + base;
        if dist < BAND_NEAR {
            self.weight = self.weight.max(BAND_MIN_WEIGHT);
            let closing = if gap.sign > 0 {
                gap.their_speed + BAND_CATCH_UP * gap.ahead
            } else {
                gap.ahead + gap.their_speed
            };
            let ratio = closing.div_or_zero(gap.my_speed + BAND_SPEED_FLOOR).raw();
            let ratio = ratio.min(upper).max(BAND_LOWEST + base);
            self.k = self.k.wrapping_mul(self.weight).wrapping_add(ratio) / (self.weight + 1);
        }
        if self.k > upper {
            self.k = upper;
        } else {
            // 400 per rank behind the first, halved as the game does it.
            let rank = i32::from(gap.rank) - 1;
            let lower = BAND_LOWEST + base - (rank * BAND_DRIFT) / 2;
            self.k = self.k.max(lower);
        }
        self.weight = self.weight.clamp(BAND_WEIGHTS.0, BAND_WEIGHTS.1);
        Fixed::from_raw(self.k)
    }
}

/// Steering position for a target: full lock when it is behind, else the bearing's tangent in steps
/// of `steerMax / 16`.
fn aim(target: FixedVec3, car: &Car) -> u8 {
    let steer_max = car.steer_max;
    let to = target - car.pos;
    let (ahead, left) = (to.dot(car.rot[0]), to.dot(car.rot[1]));
    if ahead.raw() <= AIM_AHEAD {
        return if left >= Fixed::ZERO {
            FULL_LEFT
        } else {
            FULL_RIGHT
        };
    }
    let mut r = left.div_or_zero(ahead);
    if r > steer_max {
        return FULL_LEFT;
    }
    if r < -steer_max {
        return FULL_RIGHT;
    }
    let step = steer_max.sar(STEER_STEPS_SHIFT);
    for c in FULL_LEFT..FULL_RIGHT {
        r += step;
        if r > steer_max {
            return c;
        }
    }
    FULL_RIGHT
}

/// The countdown holds a computer-driven car's throttle: it waits for "GO!".
fn held_at_start(car: &Car, mut input: Input) -> Input {
    if car.held_at_start {
        input.remove(Input::ACCELERATE);
    }
    input
}

#[cfg(test)]
mod tests {
    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::AssetVariant;
    use open_pod_formats::track::Attack;

    use super::*;
    use crate::box_extents;
    use crate::clock::TICK_DT;
    use lines::Line;

    /// The recording: the original controller's decisions in random situations.
    /// Words per car in a case: position, three axes, velocity, front right wheel spin.
    const CAR_WORDS: usize = 16;

    fn handler(name: &str) -> Handler {
        match name {
            "follow" => Handler::Follow,
            "reset" => Handler::FollowReset,
            "detach" => Handler::Detach,
            "passright" => Handler::PassRight,
            "passleft" => Handler::PassLeft,
            "tailright" => Handler::TailRight,
            "tailleft" => Handler::TailLeft,
            "zigzag" => Handler::Zigzag,
            "hitfront" => Handler::HitFront,
            "accel" => Handler::Accelerate,
            "brake" => Handler::Brake,
            "hitright" => Handler::HitRight,
            "hitleft" => Handler::HitLeft,
            _ => Handler::Idle,
        }
    }

    fn vec3(w: &[i64]) -> FixedVec3 {
        FixedVec3::from_raw(w[0] as i32, w[1] as i32, w[2] as i32)
    }

    fn index(raw: i64) -> Option<usize> {
        usize::try_from(raw).ok()
    }

    /// AV1 with its hull, and BELTANE's world without a graph, as the runs have no lines.
    fn template() -> Option<(Car, CollisionWorld)> {
        let data = GameData::new(DirSource::new(locate_data_dir(None)?));
        let cars = data.cars(AssetVariant::Voodoo).ok()?;
        let loaded = data.load_car(cars.iter().find(|c| c.id == "AV1")?).ok()?;
        let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
        let track = data
            .load_track(tracks.iter().find(|t| t.id == "BELTANE")?)
            .ok()?;
        let mut world = CollisionWorld::from_track(&track, Difficulty::Normal);
        world.graph = None;
        let mut car = Car::new(
            &loaded.params,
            &loaded.motor_curve,
            box_extents(&loaded.models),
        );
        car.hull = crate::Hull::of(&loaded.models);
        let extent = car.hull.prism.extent;
        car.hull.prism.extent = FixedVec3::new(extent.x, extent.y, extent.x);
        Some((car, world))
    }

    /// A case of `ai_controller.txt`: the driver, the cars and the shared clock.
    fn situation(w: &[i64], start: Handler, template: &Car) -> (AiDriver, Vec<Car>, AiShared) {
        let (n, cursor) = (w[0] as usize, w[1] as usize);
        let entries = w[11] as usize;
        let choices: Vec<Choice> = w[12..12 + 3 * entries]
            .chunks(3)
            .map(|e| {
                Choice::of(&Attack {
                    kind: e[0] as i32,
                    context: e[1] as i32,
                    percent: e[2] as i32,
                })
            })
            .collect();
        let first_car = 12 + 3 * entries;
        let cars: Vec<Car> = (0..n)
            .map(|i| {
                let c = &w[first_car + i * CAR_WORDS..];
                let mut car = template.clone();
                car.pos = vec3(&c[0..]);
                car.rot = [vec3(&c[3..]), vec3(&c[6..]), vec3(&c[9..])];
                car.vel = vec3(&c[12..]);
                car.parts[FRONT_RIGHT].spin = Fixed::from_raw(c[15] as i32);
                car.rear_steer = Fixed::ZERO;
                car.gear = Gear::Neutral;
                car
            })
            .collect();
        let driver = AiDriver {
            level: 0,
            choices,
            cursor,
            graph: None,
            target: vec3(&w[2..]),
            attacked: index(w[5]),
            handler: start,
            handler_context: Relations::from_bits(w[6] as u8),
            constraint: Constraint::from_word(w[7] as u32),
            stuck: Stuck::from_timer(w[8] as i32),
            anchor: FixedVec3::ZERO,
            band: RubberBand {
                k: Fixed::ONE.raw(),
                last: 0,
                weight: BAND_WEIGHTS.0,
            },
        };
        let shared = AiShared {
            clock: w[9] as i32,
            band_base: 0,
        };
        (driver, cars, shared)
    }

    #[test]
    fn the_controller_decides_as_the_original() {
        let path = open_pod_data::recorded_text!("ai_path.txt");
        let vectors = open_pod_data::recorded_text!("ai_controller.txt");
        let Some((template, world)) = template() else {
            eprintln!("no game data: skipped");
            return;
        };
        let lines = AiTrack {
            positions: path
                .lines()
                .map(|l| {
                    vec3(
                        &l.split(' ')
                            .map(|w| w.parse().expect("word"))
                            .collect::<Vec<_>>(),
                    )
                })
                .collect(),
            ..AiTrack::default()
        };

        let mut wrong = Vec::new();
        for line in vectors.lines() {
            let (setup, result) = line.split_once(" | ").expect("two halves");
            let mut setup = setup.split(' ');
            let start = handler(setup.next().expect("handler"));
            let w: Vec<i64> = setup.map(|v| v.parse().expect("word")).collect();
            let (mut driver, mut cars, mut shared) = situation(&w, start, &template);
            let race = RaceView {
                world: &world,
                track: &lines,
                standings: &[],
                reference: 0,
                countdown: w[10] != 0,
                difficulty: Difficulty::Normal,
                laps: 3,
                shortcut_reveals: 0,
            };
            let input = driver.control(0, &mut cars, &race, &mut shared, TICK_DT);

            let car = &cars[0];
            let mine = format!(
                "{:?} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
                driver.handler,
                (input.bits() + 8) & 0xFFFF,
                car.parts[0].steer.raw(),
                car.parts[1].steer.raw(),
                car.parts[2].steer.raw(),
                car.parts[3].steer.raw(),
                car.gear.slot(),
                driver.target.x.raw(),
                driver.target.y.raw(),
                driver.target.z.raw(),
                driver.attacked.map_or(-1, |a| a as i64),
                driver.handler_context.bits(),
                driver.constraint.word() as i32,
                driver.cursor,
                shared.clock,
                driver.stuck.timer(),
            );
            let (name, rest) = result.split_once(' ').expect("result");
            let theirs = format!("{:?} {rest}", handler(name));
            if mine != theirs {
                wrong.push(format!("{line}\n  port {mine}\n  game {theirs}"));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {} cases differ, first:\n{}",
            wrong.len(),
            vectors.lines().count(),
            wrong[..wrong.len().min(3)].join("\n")
        );
    }

    /// Words of a list of lines: count, then per line level, flags, points and the points.
    /// Appends the points to `positions`.
    fn read_lines(w: &mut impl Iterator<Item = i64>, positions: &mut Vec<FixedVec3>) -> Vec<Line> {
        let mut next = || w.next().expect("word");
        let n = next() as usize;
        (0..n)
            .map(|_| {
                let (level, flags, count) = (next() as i32, next() as u32, next() as usize);
                let start = positions.len();
                for _ in 0..count {
                    let p = [next(), next(), next()];
                    positions.push(vec3(&p));
                }
                Line {
                    level,
                    start,
                    count,
                    constraint: Constraint::from_word(flags),
                }
            })
            .collect()
    }

    fn driver_at_rest() -> AiDriver {
        AiDriver {
            level: 0,
            choices: Vec::new(),
            cursor: 0,
            graph: None,
            target: FixedVec3::ZERO,
            attacked: None,
            handler: Handler::Follow,
            handler_context: Relations::NONE,
            constraint: Constraint::NONE,
            stuck: Stuck::WATCHING,
            anchor: FixedVec3::ZERO,
            band: RubberBand {
                k: 0,
                last: 0,
                weight: 0,
            },
        }
    }

    /// One case of `ai_parts.txt`: the port's result as words.
    fn part(kind: &str, w: &mut impl Iterator<Item = i64>, template: &Car) -> Vec<i64> {
        let vector = |w: &mut dyn Iterator<Item = i64>| {
            let p: Vec<i64> = w.take(3).collect();
            vec3(&p)
        };
        match kind {
            "choose" => {
                let level = w.next().expect("level") as i32;
                let vel = vector(w);
                let mut track = AiTrack::default();
                let lines = read_lines(w, &mut track.positions);
                track.sections.push(lines);
                let chosen = track.choose(0, level, vel.length_by_squares(), 0);
                vec![chosen.map_or(-1, |(i, _)| i as i64)]
            }
            "recovery" => {
                let pos = vector(w);
                let mut track = AiTrack::default();
                track.recovery = read_lines(w, &mut track.positions);
                let found = track.nearest_recovery(pos).map(|k| {
                    let line = track
                        .recovery
                        .iter()
                        .position(|l| (l.start..l.start + l.count).contains(&k));
                    let line = line.expect("a line's point");
                    vec![line as i64, (k - track.recovery[line].start) as i64]
                });
                found.unwrap_or(vec![-1, -1])
            }
            "stuck" => {
                let mut driver = driver_at_rest();
                driver.stuck = Stuck::from_timer(w.next().expect("timer") as i32);
                driver.anchor = vector(w);
                let before = vector(w);
                let mut car = template.clone();
                car.parts[CHASSIS].pos = vector(w);
                car.rot[2].z = Fixed::from_raw(w.next().expect("up") as i32);
                driver.detect_stuck(&car, before, TICK_DT);
                let a = driver.anchor;
                vec![
                    driver.stuck.timer().into(),
                    a.x.raw().into(),
                    a.y.raw().into(),
                    a.z.raw().into(),
                ]
            }
            _ => {
                let mut next = || w.next().expect("word");
                let mut band = RubberBand {
                    k: next() as i32,
                    last: next() as i32,
                    weight: next() as i32,
                };
                let length = Fixed::from_raw(next() as i32);
                let read = |w: &mut dyn Iterator<Item = i64>| {
                    let mut next = || w.next().expect("word");
                    let distance = Fixed::from_raw(next() as i32);
                    let standing = Standing {
                        rank: next() as u8,
                        lap: next() as u8,
                    };
                    let mut car = template.clone();
                    let words: Vec<i64> = w.take(9).collect();
                    car.pos = vec3(&words[0..]);
                    car.rot[0] = vec3(&words[3..]);
                    car.vel = vec3(&words[6..]);
                    (distance, standing, car)
                };
                let (mine, own, me) = read(w);
                let (theirs, their, other) = read(w);
                let mut next = || w.next().expect("word");
                let (mut base, countdown, difficulty) = (next() as i32, next() != 0, next());
                let gap = Gap::measure(&me, &other, (mine, theirs), length, (own, their));
                let k = if countdown {
                    base = match difficulty {
                        4 => 6000,
                        2 => 3000,
                        _ => 0,
                    };
                    band = RubberBand {
                        k: Fixed::ONE.raw(),
                        last: gap.dist.raw(),
                        weight: BAND_WEIGHTS.0,
                    };
                    Fixed::ONE
                } else {
                    band.update(&gap, base)
                };
                vec![
                    k.raw().into(),
                    band.k.into(),
                    band.last.into(),
                    band.weight.into(),
                    base.into(),
                ]
            }
        }
    }

    /// Line choice, recovery search, stuck detector and rubber band against the original's.
    #[test]
    fn the_ai_parts_work_as_the_original() {
        let parts = open_pod_data::recorded_text!("ai_parts.txt");
        let Some((template, _)) = template() else {
            eprintln!("no game data: skipped");
            return;
        };
        let mut wrong = Vec::new();
        for line in parts.lines() {
            let (setup, result) = line.split_once(" | ").expect("two halves");
            let (kind, words) = setup.split_once(' ').expect("kind");
            let mut w = words.split(' ').map(|v| v.parse::<i64>().expect("word"));
            let mine = part(kind, &mut w, &template);
            let theirs: Vec<i64> = result
                .split(' ')
                .map(|v| v.parse().expect("word"))
                .collect();
            if mine != theirs {
                wrong.push(format!("{kind}: port {mine:?}, game {theirs:?}"));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {} cases differ:\n{}",
            wrong.len(),
            parts.lines().count(),
            wrong[..wrong.len().min(8)].join("\n")
        );
    }
}
