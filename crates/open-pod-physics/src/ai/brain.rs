// SPDX-License-Identifier: GPL-3.0-or-later
//! What an AI driver does about the cars around it.
//!
//! ```text
//!   relations of every other car ── OR ──▶ context
//!   context changed? ── pick an attack of the driver's list by chance, else follow the line
//!   the handler: aims somewhere (target) and may ask for throttle (+2, +1) or brakes (−2)
//! ```

use open_pod_formats::track::Attack;
use open_pod_math::{Fixed, FixedVec3};

use crate::car::Car;

/// Relation bits of another car.
pub(crate) const AHEAD: u8 = 0x01;
pub(crate) const LEFT: u8 = 0x02;
pub(crate) const RIGHT: u8 = 0x04;
pub(crate) const BEHIND: u8 = 0x08;
pub(crate) const SAME_LANE: u8 = 0x10;
pub(crate) const TOUCHING: u8 = 0x20;
/// The bits an attack's context leaves out.
const NEAR_BITS: u8 = SAME_LANE | TOUCHING;

/// Relations: the box looked in, the distances that count.
const REACH_XY: i32 = 0x19_0000;
const REACH_Z: i32 = 0x5_0000;
const SAME_PLACE: i32 = 0x400;
const TOUCH_AHEAD: i32 = 0xC_0000;
const TOUCH_SIDE: i32 = 0x7_0000;
const LANE_END: i32 = 0x14_0000;
const SIDE_REACH: i32 = 0x11_0000;
const BEHIND_REACH: i32 = 0xC_0000;
/// cos 60°, sin 20°, −cos 20° as 16.16.
const AHEAD_COS: i32 = 0x8000;
const SIDE_SIN: i32 = 0x578F;
const BEHIND_COS: i32 = -0xF090;
/// Targets more than 33° off the driving line are refused, as are headings further apart than this
/// for the tail and overtaking handlers.
const ALIGNED: Fixed = Fixed::from_raw(0xD6D8);
/// Pass a car this far ahead of it and to its side: `X << 4`, `Y << 3`.
const PASS_AHEAD_SHIFT: u32 = 4;
const PASS_SIDE_SHIFT: u32 = 3;
/// The selection's chances are percent.
const PERCENT: i32 = 100;

/// Throttle requests of a handler.
pub(crate) const MODE_ACCELERATE: i32 = 2;
pub(crate) const MODE_COAST: i32 = 1;
pub(crate) const MODE_BRAKE: i32 = -2;

/// A behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handler {
    /// Aim at the line.
    Follow,
    /// The same after an attack: forgets the attacked car.
    FollowReset,
    /// Overtake the car ahead on its free side (1).
    Detach,
    /// Aim past the car on the right (2).
    PassRight,
    /// Aim past the car on the left (3).
    PassLeft,
    /// Edge right towards the car there (5).
    TailRight,
    /// Edge left (6).
    TailLeft,
    /// Block the car behind (7).
    Zigzag,
    /// Ram the car ahead (8).
    HitFront,
    /// Throttle (10).
    Accelerate,
    /// Brake (11).
    Brake,
    /// Ram the car on the right (12).
    HitRight,
    /// Ram the car on the left (13).
    HitLeft,
    /// Nothing (15, 16).
    Idle,
    /// On the pit line: avoids and overtakes only. Its braking reads a repair-zone value nothing in
    /// PODX3DFX writes, so it never brakes.
    Pit,
}

impl Handler {
    fn of(kind: i32) -> Self {
        match kind {
            1 => Self::Detach,
            2 => Self::PassRight,
            3 => Self::PassLeft,
            5 => Self::TailRight,
            6 => Self::TailLeft,
            7 => Self::Zigzag,
            8 => Self::HitFront,
            10 => Self::Accelerate,
            11 => Self::Brake,
            12 => Self::HitRight,
            13 => Self::HitLeft,
            15 | 16 => Self::Idle,
            _ => Self::Follow,
        }
    }
}

/// An entry of the attack list: bytes, as the game keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub handler: Handler,
    pub context: u8,
    pub percent: u8,
}

impl Choice {
    pub(crate) fn of(attack: &Attack) -> Self {
        Self {
            handler: Handler::of(attack.kind),
            context: attack.context as u8,
            percent: attack.percent as u8,
        }
    }
}

/// A car near the driver and how it relates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub car: usize,
    pub bits: u8,
}

/// What another car is to the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Other {
    /// Any car near.
    Rival,
    /// The car it attacks: no touching and lane tests.
    Target,
}

/// Where another car is.
pub(crate) fn relation(other: FixedVec3, me: &Car, kind: Other) -> u8 {
    let d = other - me.pos;
    if d.x.raw().wrapping_abs() > REACH_XY || d.y.raw().wrapping_abs() > REACH_XY {
        return 0;
    }
    if d.z.raw() > REACH_Z || d.z.raw() < -REACH_Z {
        return 0;
    }
    let dist = d.length();
    if dist.raw() < SAME_PLACE {
        return TOUCHING;
    }
    let f = me.rot[0].dot(d);
    let l = me.rot[1].dot(d);
    let mut bits = 0;
    if kind == Other::Rival {
        let (fa, la) = (f.raw().wrapping_abs(), l.raw().wrapping_abs());
        if fa < TOUCH_AHEAD && la < TOUCH_SIDE {
            bits = TOUCHING;
        } else if f.raw() < LANE_END && la < TOUCH_SIDE && f.raw() > TOUCH_AHEAD {
            bits |= SAME_LANE;
        }
    }
    let ahead = f.div_or_zero(dist).raw();
    let side = l.div_or_zero(dist).raw();
    if ahead > AHEAD_COS {
        return bits | AHEAD;
    }
    if dist.raw() > SIDE_REACH {
        return bits;
    }
    if side > SIDE_SIN {
        return bits | LEFT;
    }
    if side < -SIDE_SIN {
        return bits | RIGHT;
    }
    if dist.raw() > BEHIND_REACH || ahead >= BEHIND_COS {
        return bits;
    }
    bits | BEHIND
}

/// The other cars that relate to the driver, in car order, and all their bits.
pub(crate) fn context(me: usize, cars: &[Car], attacked: Option<usize>) -> (Vec<Seen>, u8) {
    let mut seen = Vec::new();
    let mut all = 0;
    for (i, car) in cars.iter().enumerate() {
        if i == me {
            continue;
        }
        let kind = if attacked == Some(i) {
            Other::Target
        } else {
            Other::Rival
        };
        let bits = relation(car.pos, &cars[me], kind);
        if bits != 0 {
            seen.push(Seen { car: i, bits });
            all |= bits;
        }
    }
    (seen, all)
}

/// A car with any of `mask`: the attacked one if it has, else the last.
fn find(seen: &[Seen], mask: u8, attacked: Option<usize>) -> Option<usize> {
    let mut found = None;
    for s in seen {
        if s.bits & mask != 0 {
            found = Some(s.car);
            if found == attacked {
                break;
            }
        }
    }
    found
}

/// What a handler sees and changes.
pub(crate) struct Mind<'a> {
    pub me: usize,
    pub cars: &'a [Car],
    pub seen: &'a [Seen],
    pub context: u8,
    /// The line's next segment, for the 33° test.
    pub line: (FixedVec3, FixedVec3),
    /// The driver's state, read and written.
    pub target: &'a mut FixedVec3,
    pub attacked: &'a mut Option<usize>,
    pub handler: &'a mut Handler,
    pub handler_context: &'a mut u8,
    pub mode: i32,
}

impl Mind<'_> {
    fn car(&self) -> &Car {
        &self.cars[self.me]
    }

    /// Takes a target unless it is more than 33° off the line.
    fn accept(&mut self, target: FixedVec3) {
        let mut along = self.line.1 - self.line.0;
        let _ = along.normalize_len_by_squares();
        let mut to = target - self.car().pos;
        let _ = to.normalize_len_by_squares();
        if along.dot(to) > ALIGNED {
            *self.target = target;
        }
    }

    /// Runs the current handler.
    pub(crate) fn run(&mut self, next_point: FixedVec3) {
        match *self.handler {
            Handler::Follow | Handler::FollowReset => self.follow(next_point),
            Handler::Detach => self.detach(),
            Handler::PassRight => self.pass(RIGHT),
            Handler::PassLeft => self.pass(LEFT),
            Handler::TailRight => self.tail(RIGHT),
            Handler::TailLeft => self.tail(LEFT),
            Handler::Zigzag => self.zigzag(),
            Handler::HitFront => self.hit(AHEAD),
            Handler::HitRight => self.hit(RIGHT),
            Handler::HitLeft => self.hit(LEFT),
            Handler::Accelerate => self.mode = MODE_ACCELERATE,
            Handler::Brake => self.mode = MODE_BRAKE,
            Handler::Idle => {}
            Handler::Pit => {
                if self.context & TOUCHING != 0 {
                    self.avoid();
                } else if self.context & SAME_LANE != 0 {
                    self.overtake();
                }
            }
        }
    }

    /// `FOLLOW` and `FOLLOW_RESET`: avoid a touching car, overtake one in the lane, else aim at
    /// the line.
    fn follow(&mut self, next_point: FixedVec3) {
        if self.context & TOUCHING != 0 {
            self.avoid();
        } else if self.context & SAME_LANE != 0 {
            self.overtake();
        } else {
            if *self.handler == Handler::FollowReset {
                *self.attacked = None;
                *self.handler = Handler::Follow;
                *self.handler_context = self.context;
            }
            *self.target = next_point;
        }
    }

    /// The touching cars' bits together.
    fn avoid(&mut self) {
        let bits = self
            .seen
            .iter()
            .filter(|s| s.bits & TOUCHING != 0)
            .fold(0, |all, s| all | s.bits);
        if bits & RIGHT != 0 && bits & LEFT != 0 {
            return;
        }
        if bits & AHEAD != 0 {
            self.mode = MODE_BRAKE;
        } else if bits & RIGHT != 0 {
            self.pass(RIGHT);
        } else if bits & LEFT != 0 {
            self.pass(LEFT);
        } else if bits & BEHIND != 0 {
            self.mode = MODE_COAST;
        }
    }

    /// Beside the car ahead: `3·half width` if it heads as we do, else `4·half length`, along our
    /// Y, by the driver's own box.
    fn beside(&self, other: usize) -> (FixedVec3, Fixed) {
        let (me, them) = (self.car(), &self.cars[other]);
        let side = (them.pos - me.pos).dot(me.rot[1]);
        let extent = me.hull.prism.extent;
        let span = if me.rot[0].dot(them.rot[0]) > ALIGNED {
            Fixed::from_raw(extent.y.raw().wrapping_mul(3))
        } else {
            extent.x.shl(2)
        };
        (me.rot[1].scale(span), side)
    }

    fn overtake(&mut self) {
        let Some(other) = find(self.seen, SAME_LANE, *self.attacked) else {
            return;
        };
        let (offset, side) = self.beside(other);
        let them = self.cars[other].pos;
        *self.target = if side > Fixed::ZERO {
            them - offset
        } else {
            them + offset
        };
    }

    fn detach(&mut self) {
        let Some(other) = find(self.seen, AHEAD, *self.attacked) else {
            return;
        };
        let (offset, side) = self.beside(other);
        let them = self.cars[other].pos;
        let target = if side > Fixed::ZERO && self.context & RIGHT == 0 {
            them - offset
        } else if self.context & LEFT != 0 {
            return;
        } else {
            them + offset
        };
        self.accept(target);
        *self.attacked = Some(other);
    }

    /// Past the car on that side: 16 ahead of it, 8 out to its side.
    fn pass(&mut self, side: u8) {
        let Some(other) = find(self.seen, side, *self.attacked) else {
            return;
        };
        let them = &self.cars[other];
        let ahead = FixedVec3::new(
            them.rot[0].x.shl(PASS_AHEAD_SHIFT),
            them.rot[0].y.shl(PASS_AHEAD_SHIFT),
            them.rot[0].z.shl(PASS_AHEAD_SHIFT),
        );
        let out = FixedVec3::new(
            them.rot[1].x.shl(PASS_SIDE_SHIFT),
            them.rot[1].y.shl(PASS_SIDE_SHIFT),
            them.rot[1].z.shl(PASS_SIDE_SHIFT),
        );
        let target = if side == RIGHT {
            ahead + them.pos + out
        } else {
            ahead + them.pos - out
        };
        self.accept(target);
        *self.attacked = Some(other);
    }

    /// Edges one unit towards a car on that side heading as we do.
    fn tail(&mut self, side: u8) {
        let Some(other) = find(self.seen, side, *self.attacked) else {
            return;
        };
        let me = self.car();
        if me.rot[0].dot(self.cars[other].rot[0]) <= ALIGNED {
            return;
        }
        let target = if side == RIGHT {
            *self.target - me.rot[1]
        } else {
            *self.target + me.rot[1]
        };
        self.accept(target);
        *self.attacked = Some(other);
    }

    /// Edges one unit towards the side of the car behind.
    fn zigzag(&mut self) {
        let Some(other) = find(self.seen, BEHIND, *self.attacked) else {
            return;
        };
        let me = self.car();
        if me.rot[0].dot(self.cars[other].rot[0]) <= ALIGNED {
            return;
        }
        let side = (self.cars[other].pos - me.pos).dot(me.rot[1]);
        let target = if side > Fixed::ZERO {
            *self.target + me.rot[1]
        } else {
            *self.target - me.rot[1]
        };
        self.accept(target);
        *self.attacked = Some(other);
    }

    /// Full throttle at the car.
    fn hit(&mut self, side: u8) {
        let Some(other) = find(self.seen, side, *self.attacked) else {
            return;
        };
        self.mode = MODE_ACCELERATE;
        self.accept(self.cars[other].pos);
        *self.attacked = Some(other);
    }
}

/// Picks a handler for a new context: the clock, shared by all drivers, gives a number below 100;
/// each entry for the context takes it below its percent, else lowers it.
pub(crate) fn select(
    clock: &mut i32,
    dt: Fixed,
    context: u8,
    choices: &[Choice],
    handler: &mut Handler,
    handler_context: &mut u8,
) {
    *clock = clock.wrapping_add(dt.raw());
    let mut roll = (*clock % PERCENT) as u8;
    let key = context & !NEAR_BITS;
    let mut hit = false;
    for choice in choices {
        if choice.context != key {
            continue;
        }
        if roll < choice.percent {
            *handler = choice.handler;
            *handler_context = choice.context;
            hit = true;
        } else {
            roll = roll.wrapping_sub(choice.percent);
        }
    }
    if !hit {
        *handler = Handler::FollowReset;
        *handler_context = key;
    }
}

/// The context a handler was picked for, as compared.
pub(crate) fn key(context: u8) -> u8 {
    context & !NEAR_BITS
}
