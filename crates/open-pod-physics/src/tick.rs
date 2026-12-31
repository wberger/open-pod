// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::car::Gear;
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{CHASSIS, Car, FaceRef, PARTS, WHEELS};
use crate::gearbox::Driver;
use crate::graph::{Graph, GraphPosition};
use crate::skid::Rolling;
use crate::world::{CollisionWorld, FaceShape};
use crate::{AnalogControls, Axis, Input};

/// Whether the wrong-way detection runs for a car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WrongWayCheck {
    /// Counting checks driven the wrong way.
    #[default]
    On,
    /// Not counting: `Wrong-Way OFF` until a `Wrong-Way ON`.
    Off,
}

/// Most ticks a part stays counted on the ground or in the air.
const AGE_LIMIT: i32 = 16;
/// Age at which the tyres have their full grip.
const FULL_GRIP_AGE: i32 = 16;
/// `age << this` is the grip share as 16.16.
const GRIP_SHARE_SHIFT: u32 = 12;
/// Stuck-timer value that puts the car back, 2.5 s.
const STUCK_LIMIT: i32 = 163_840;
/// The stuck timer packs two 16-bit halves: the low one counts in 1/16 units toward
/// [`STUCK_LIMIT`], the high one carries what a tick adds.
const STUCK_HALF_BITS: u32 = 16;
const STUCK_LOW: i32 = 0xFFFF;
/// The timer's units: 16 to the 16.16 second.
const STUCK_UNIT_SHIFT: u32 = 4;
/// What a stuck tick adds to the low half before the units shift, and to the high half.
const STUCK_RISE: i32 = 39_321;
const STUCK_HIGH_RISE: i32 = 161_021_952;
/// A car this upside down counts as stuck.
const UPSIDE_DOWN: Fixed = Fixed::from_raw(-32_768);
/// Height a placed car starts above its grid position.
const PLACE_HEIGHT: Fixed = Fixed::ONE;
/// Segments the wrong-way check holds the move against.
const SEGMENTS_TESTED: usize = 4;
/// Checks between searches for the graph position after a fork, and the countdown just set.
const RELOCATION_EVERY: i16 = 6;
/// A car this far above or below its graph point, a wheel down, is searched for again.
const HEIGHT_JUMP: Fixed = Fixed::from_int(8);
/// A car this far from its graph point, flat (`|dx| + |dy|`), is tested for having overshot it.
const OVERSHOOT_REACH: Fixed = Fixed::from_int(60);
/// Overshot: this far past the segment's end, along it.
const OVERSHOOT: Fixed = Fixed::from_int(30);
/// Third of a triangle's corner sum.
const THIRD: Fixed = Fixed::from_raw(21_845);

impl Car {
    /// Puts the car at a position, heading along `forward`.
    pub fn place(&mut self, position: FixedVec3, forward: FixedVec3, world: &CollisionWorld) {
        self.rot = [
            FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
            FixedVec3::new(Fixed::ZERO, Fixed::ONE, Fixed::ZERO),
            FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE),
        ];
        self.pos = FixedVec3::ZERO;
        for part in &mut self.parts {
            part.susp_vel = Fixed::ZERO;
            part.vel = FixedVec3::ZERO;
            part.pos = part.offset;
        }
        self.reset();

        self.pos = position;
        self.pos.z += PLACE_HEIGHT;
        let mut x = forward;
        x.z = Fixed::ZERO;
        let _ = x.normalize_len();
        self.rot[0] = x;
        self.rot[2] = FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE);
        self.rot[1] = self.rot[2].cross(x);
        self.update_parts();
        self.graph_position = world.graph.as_ref().map(|graph| {
            self.graph_position.map_or_else(
                || graph.start_position(position),
                |from| graph.relocate(position, from),
            )
        });
        self.graph_checked_at = self.pos;
        // Put down, a car starts over the right way.
        self.wrong_way = 0;
        self.going_forward = true;
        self.relocation_countdown = 0;

        for part in &mut self.parts {
            part.sector = match part.sector {
                Some(current) => world
                    .local_search(part.pos, current)
                    .first()
                    .copied()
                    .or(Some(current)),
                None => world.locate(part.pos),
            };
        }
    }

    /// One physics tick for a human driver on keys.
    pub fn tick(&mut self, input: Input, world: &CollisionWorld, dt: Fixed) {
        self.tick_with(input, AnalogControls::DIGITAL, world, dt);
    }

    /// One physics tick for a human driver, with analog controls where they are.
    pub fn tick_with(
        &mut self,
        input: Input,
        analog: AnalogControls,
        world: &CollisionWorld,
        dt: Fixed,
    ) {
        // The human controller runs first.
        match analog.steer {
            Axis::Digital => self.steer_digital(input, dt),
            Axis::Analog(amount) => self.steer_analog(amount),
        }
        self.step(input, analog, world, dt, Driver::Human);
    }

    /// A human's tick with the wheels already steered: an autopilot's (`AiDriver::steer`).
    pub fn tick_steered(&mut self, input: Input, world: &CollisionWorld, dt: Fixed) {
        self.step(input, AnalogControls::DIGITAL, world, dt, Driver::Human);
    }

    /// The tick after the driver's controller has steered: what every car runs.
    pub(crate) fn step(
        &mut self,
        input: Input,
        analog: AnalogControls,
        world: &CollisionWorld,
        dt: Fixed,
        driver: Driver,
    ) {
        // The analog brake only for the driver's own: the start's hold and the gearbox's request
        // brake fully, as on keys *(port: the original's analog path would brake by the stick even
        // then)*.
        let brake_pedal = if input.has(Input::BRAKE) && !self.held_at_start {
            analog.brake
        } else {
            Axis::Digital
        };
        let chassis_before = self.parts[CHASSIS].pos;
        let axes_before = self.rot;
        self.sound_events.clear();
        self.impacts.clear();
        self.clear_crossings();

        let input = self.gear_and_brake(input, dt);
        self.update_wheel_frames();

        self.throttle(input, analog.throttle, dt);
        let drive = self.engine_torque(input, analog.throttle, driver);
        let drive_split = self.split_torque(drive);
        let brake = self.brakes(input, brake_pedal, dt);
        let rolling = self.rolling_resistance();
        let aero = self.aero();

        let mut wanted = self.lateral_constraint(dt);
        let torque: [Fixed; WHEELS] =
            std::array::from_fn(|i| drive_split[i] + brake[i] + rolling[i]);
        self.add_traction(&mut wanted, &torque);
        self.slope_hold(&mut wanted, input);

        let springs = self.spring_forces();
        let loads = self.road_loads(&springs);
        let tyres = self.tyre_forces(&wanted, &loads);

        let applied = self.grip_faded(loads, &tyres);

        let mut global = aero;
        global.z += self.gravity;
        self.integrate_rigid_body(&applied, global, input, dt);
        self.integrate_suspension(dt);
        self.update_parts();

        self.clear_pushes();

        let fell = self.contacts(world);
        if fell {
            self.respawn(world);
        }
        let rolling_before = Rolling::of_wheels(&self.parts);
        self.wheel_spin(&torque, &brake, dt);
        self.lay_skid_marks(rolling_before);
        self.emit_smoke(&axes_before);
        self.clamp_suspension();
        self.resolve_wall_penetration();

        self.age_contacts();

        self.cross_beacons(world, chassis_before);
        self.update_sounds();
        self.check_stuck(world, dt);
        self.drift_smoke();
    }

    /// The input the car acts on, and the gear shifted by it: held at the start, it brakes and
    /// stays in gear; the automatic box shifts and may ask for the brake.
    fn gear_and_brake(&mut self, input: Input, dt: Fixed) -> Input {
        let mut input = input;
        if self.held_at_start {
            input.insert(Input::BRAKE);
        }
        if self.gearbox == crate::Gearbox::Automatic {
            self.auto_shift(&mut input);
        }
        if input.has(Input::BRAKE_REQUEST) {
            input.insert(Input::BRAKE);
        }
        if !self.held_at_start {
            self.shift(input, dt);
        }
        input
    }

    /// The forces on each part: tyre grip fades in over the first ticks on the ground; the
    /// chassis takes no road load.
    fn grip_faded(
        &self,
        mut loads: [FixedVec3; PARTS],
        tyres: &[FixedVec3; PARTS],
    ) -> [FixedVec3; PARTS] {
        let age = self.grip_age();
        let share = Fixed::from_raw(age.wrapping_shl(GRIP_SHARE_SHIFT));
        loads[CHASSIS] = FixedVec3::ZERO;
        std::array::from_fn(|i| {
            if age == FULL_GRIP_AGE || i == CHASSIS {
                loads[i] + tyres[i]
            } else if age > 0 {
                loads[i] + tyres[i].scale(share)
            } else {
                loads[i]
            }
        })
    }

    /// The tick's pushes spent: impulses, wall depths and outside forces.
    fn clear_pushes(&mut self) {
        for part in &mut self.parts {
            part.impulse = FixedVec3::ZERO;
            part.col_depth = Fixed::ZERO;
        }
        self.ext_force = FixedVec3::ZERO;
        self.ext_torque = FixedVec3::ZERO;
    }

    /// Each part's ticks on the ground (positive) or in the air (negative), capped.
    fn age_contacts(&mut self) {
        for part in &mut self.parts {
            part.contact_age = if part.on_ground {
                if part.contact_age > 0 {
                    (part.contact_age + 1).min(AGE_LIMIT)
                } else {
                    1
                }
            } else if part.contact_age < 0 {
                (part.contact_age - 1).max(-AGE_LIMIT)
            } else {
                -1
            };
        }
    }

    /// `Wrong-Way ON/OFF`: the count starts over; switched on, the car is found on the graph
    /// again.
    pub(crate) fn switch_wrong_way(&mut self, check: WrongWayCheck, graph: Option<&Graph>) {
        self.wrong_way_check = check;
        self.wrong_way = 0;
        if check == WrongWayCheck::On
            && let (Some(graph), Some(from)) = (graph, self.graph_position)
        {
            self.graph_position = Some(graph.relocate(self.pos, from));
            self.graph_checked_at = self.pos;
        }
    }

    /// The lap line crossed: the graph place moved over it, as the lap distance starts again there.
    /// Else the place could not step on, as a step forward must bring the line closer.
    pub(crate) fn cross_the_line(
        &mut self,
        graph: Option<&Graph>,
        over: fn(&Graph, GraphPosition) -> GraphPosition,
    ) {
        if let (Some(graph), Some(at)) = (graph, self.graph_position) {
            self.graph_position = Some(over(graph, at));
        }
    }

    /// The wrong-way check, for a human's car once a tick after the whole step: the cars' ticks,
    /// the collisions and the crossings' chains, as the game checks after its frame. `Wrong-Way
    /// OFF` leaves the car out, its graph place too.
    pub fn check_wrong_way(&mut self, world: &CollisionWorld) {
        if self.wrong_way_check == WrongWayCheck::On {
            self.update_graph_position(world);
        }
    }

    /// Keeps up with the track graph, and counts the checks driven the wrong way. Every 10 units
    /// moved:
    /// ```text
    ///  1. place   after a fork, every 6th check (every check while not going forward) a search;
    ///             elsewhere, after a height jump with a wheel down, a search, which ends the check
    ///             when it moves the place
    ///  2. slide   along the line where it turns back towards the car, as at a hairpin; failing
    ///             that, off a fork, a car past its segment's end ends the check, with a search
    ///  3. judge   the move, flat, against the segments around the point, two behind and two
    ///             ahead, across arc ends:
    ///               B(i−1)    B(i)      F(i)    F(i+1)
    ///             ●───────►●───────►◉───────►●───────►●      ◉ the car's point i
    ///             Going forward, one that agrees keeps it so: a step forward. Else all four must
    ///             agree and the move point along B(i) + F(i): a search, then the step. Failing
    ///             that, facing along B(i) + F(i) out of reverse still counts as right: a step
    ///             back. Else one more wrong and a step back, after a search while going forward.
    /// ```
    /// A search that moves the place ends the check in steps 2 and 3 too, and is followed by six
    /// checks without one.
    fn update_graph_position(&mut self, world: &CollisionWorld) {
        let (Some(graph), Some(at)) = (&world.graph, self.graph_position) else {
            return;
        };
        if !Graph::due(self.graph_checked_at, self.pos) {
            return;
        }
        let moved = self.pos - self.graph_checked_at;
        self.graph_checked_at = self.pos;
        self.relocation_countdown = self.relocation_countdown.wrapping_sub(1);

        if let Some(at) = self.place_on_graph(graph, at) {
            self.judge_move(graph, at, moved);
        }
    }

    /// Steps 1 and 2 of the check: the place the move is judged from, `None` when the check ends.
    fn place_on_graph(&mut self, graph: &Graph, at: GraphPosition) -> Option<GraphPosition> {
        let mut at = at;
        let fork = graph.leaves_fork(at.arc);
        if fork {
            if !self.going_forward {
                self.relocation_countdown = 0;
            }
            if self.relocation_countdown <= 0 {
                at = self.search_graph(graph, at);
            }
        }

        let d = self.pos - graph.point(at);
        let flat = d.x.abs() + d.y.abs();
        let rise = d.z.abs();
        let wheel_down = self.parts[..WHEELS].iter().any(|part| part.on_ground);
        if !fork
            && rise > HEIGHT_JUMP
            && wheel_down
            && self.relocation_countdown <= 0
            && self.search_graph(graph, at) != at
        {
            return None;
        }

        if let Some(slid) = graph.slide(at, self.pos, flat + rise.shl(1)) {
            at = slid;
        } else if !fork && flat > OVERSHOOT_REACH && self.overshot(graph, at) {
            if self.relocation_countdown <= 0 {
                self.search_graph(graph, at);
            }
            return None;
        }
        self.graph_position = Some(at);
        Some(at)
    }

    /// Whether the car is past its point's segment by more than [`OVERSHOOT`] along it: ahead of
    /// the point, at an arc's end of the point before.
    fn overshot(&self, graph: &Graph, at: GraphPosition) -> bool {
        let flat_from = |from: FixedVec3| {
            let mut d = self.pos - from;
            d.z = Fixed::ZERO;
            d
        };
        let point = graph.point(at);
        let mut d = flat_from(point);
        let mut along = graph.next_point(at) - point;
        let mut ahead = d.dot(along) >= Fixed::ZERO;
        let last = graph.arc_points(at.arc).len() - 1;
        if !ahead && at.index > 0 && at.index == last {
            let before = graph.previous_point(at);
            d = flat_from(before);
            along = point - before;
            ahead = d.dot(along) >= Fixed::ZERO;
        }
        let length = along.normalize_len();
        ahead && d.dot(along).abs() > length + OVERSHOOT
    }

    /// Step 3 of the check: the move judged, the count kept and the place stepped.
    fn judge_move(&mut self, graph: &Graph, at: GraphPosition, moved: FixedVec3) {
        let flat = |a: FixedVec3, b: FixedVec3| a.x * b.x + a.y * b.y;
        let agrees = |d: FixedVec3| flat(moved, d) >= Fixed::ZERO;
        let last = graph.arc_points(at.arc).len().saturating_sub(1);

        // Each side weighs two: one segment across an arc's end stands for both, and a segment left
        // out at an arc's end, or with no arc beyond, counts as agreeing untested.
        let before = graph.segment_before(at.arc, at.index);
        let after = graph.segment_after(at.arc, at.index);
        let behind = match at.index {
            0 => [(before, 2), (None, 0)],
            1 => [(before, 1), (None, 1)],
            i => [(before, 1), (graph.segment_before(at.arc, i - 1), 1)],
        };
        let ahead = if at.index >= last {
            [(after, 2), (None, 0)]
        } else if at.index + 1 == last {
            [(after, 1), (None, 1)]
        } else {
            [(after, 1), (graph.segment_after(at.arc, at.index + 1), 1)]
        };
        let checks = behind.into_iter().chain(ahead);
        let agreeing: usize = checks
            .clone()
            .filter(|(d, _)| d.is_none_or(agrees))
            .map(|(_, weight)| weight)
            .sum();
        let any_agrees = checks.clone().any(|(d, _)| d.is_some_and(agrees));
        let along = before.unwrap_or_default() + after.unwrap_or_default();
        let searched = |countdown: i16| countdown == RELOCATION_EVERY;

        if self.going_forward && any_agrees {
            self.go_forward(graph, at);
        } else if agreeing == SEGMENTS_TESTED && flat(moved, along) > Fixed::ZERO {
            if !searched(self.relocation_countdown) && self.search_graph(graph, at) != at {
                return;
            }
            self.go_forward(graph, at);
        } else if self.gear != Gear::Reverse && flat(self.rot[0], along) >= Fixed::ZERO {
            self.wrong_way = 0;
            self.graph_position = Some(graph.step_back(at, self.pos));
        } else {
            if self.going_forward
                && !searched(self.relocation_countdown)
                && self.search_graph(graph, at) != at
            {
                return;
            }
            self.wrong_way = self.wrong_way.saturating_add(1);
            self.graph_position = Some(graph.step_back(at, self.pos));
            self.going_forward = false;
        }
    }

    /// The right way: the count reset and a step forward.
    fn go_forward(&mut self, graph: &Graph, at: GraphPosition) {
        self.wrong_way = 0;
        self.going_forward = true;
        self.graph_position = Some(graph.step_forward(at, self.pos));
    }

    /// The graph position searched for, then [`RELOCATION_EVERY`] checks without a search.
    fn search_graph(&mut self, graph: &Graph, at: GraphPosition) -> GraphPosition {
        let found = graph.relocate(self.pos, at);
        self.graph_position = Some(found);
        self.relocation_countdown = RELOCATION_EVERY;
        found
    }

    /// Counts up while the car lies on its roof and puts it back after 2.5 s.
    fn check_stuck(&mut self, world: &CollisionWorld, dt: Fixed) {
        let mut t = self.stuck_timer;
        if self.parts[CHASSIS].on_ground || self.rot[2].z < UPSIDE_DOWN {
            let high = (t >> STUCK_HALF_BITS) << STUCK_UNIT_SHIFT;
            let rise = dt.raw().wrapping_add(STUCK_RISE).wrapping_sub(high) >> STUCK_UNIT_SHIFT;
            t = (t & STUCK_LOW)
                .wrapping_add(rise)
                .wrapping_add(STUCK_HIGH_RISE);
        } else if t != 0 {
            let high = (t >> STUCK_HALF_BITS << STUCK_UNIT_SHIFT).wrapping_sub(dt.raw());
            t = if high < 0 {
                0
            } else {
                (t & STUCK_LOW).wrapping_add((high >> STUCK_UNIT_SHIFT) << STUCK_HALF_BITS)
            };
        }
        self.stuck_timer = t;
        if (t & STUCK_LOW) << STUCK_UNIT_SHIFT > STUCK_LIMIT {
            self.respawn(world);
        }
    }

    /// Puts the car back on the middle of the front right wheel's last face.
    pub fn respawn(&mut self, world: &CollisionWorld) {
        let chassis_before = self.parts[CHASSIS].pos;
        let target = self.parts[0]
            .face
            .map_or(self.pos, |face| face_centre(world, face));
        self.stuck_timer = 0;
        self.respawn_count = self.respawn_count.wrapping_add(1);
        // Along the track where it has a graph, otherwise as the car points.
        let forward = match (&world.graph, self.graph_position) {
            (Some(graph), Some(at)) => graph.direction(at),
            _ => self.rot[0],
        };
        self.place(target, forward, world);
        self.cross_beacons(world, chassis_before);
    }
}

fn face_centre(world: &CollisionWorld, at: FaceRef) -> FixedVec3 {
    let sector = &world.sectors[at.sector];
    let sum = |corners: &[usize]| {
        corners
            .iter()
            .fold(FixedVec3::ZERO, |acc, &c| acc + sector.vertices[c])
    };
    match &sector.faces[at.face].shape {
        FaceShape::Triangle(c) => sum(c).scale(THIRD),
        FaceShape::Quad(c, _) => sum(c).sar(2),
    }
}
