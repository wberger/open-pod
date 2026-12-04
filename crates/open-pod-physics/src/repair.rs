// SPDX-License-Identifier: GPL-3.0-or-later
//! Repair zones: inside one, a damaged car mends at the track's rate, back through its mesh states,
//! and its wheels get their grip back.

use open_pod_formats::track::RepairZone;
use open_pod_math::{Fixed, FixedVec3};

use crate::car::Car;
use crate::damage::{self, Damage, PIECE_HIT_POINTS, ZONES};
use crate::world::CollisionWorld;

/// The repair time when the track gives none: 10 s.
pub const DEFAULT_REPAIR_TIME: Fixed = Fixed::from_raw(0xA_0000);
/// The rate when the track's time gives none that fits.
const FALLBACK_RATE: i32 = 1000;
/// The hit points of all 18 piece states, which a full repair restores.
const ALL_STATES: i64 = 3 * ZONES as i64 * PIECE_HIT_POINTS as i64;

/// Hit points mended per second: all states over the repair time.
#[must_use]
pub fn repair_rate(repair_time: Fixed) -> i32 {
    let time = i64::from(repair_time.raw());
    let rate = if time == 0 {
        0
    } else {
        (ALL_STATES << 16) / time
    };
    if rate <= 0 || rate > ALL_STATES {
        FALLBACK_RATE
    } else {
        rate as i32
    }
}

/// The pulse turns at this: 0.5 s.
const PULSE_TOP: Fixed = Fixed::from_raw(0x8000);
/// The pulse's level is its time in eighths of a second (`>> 13`).
const PULSE_LEVEL_SHIFT: u32 = 13;

/// A racer's repair pulse: in a repair zone, a timer swings between 0 and 0.5 s, by the frame's
/// time. At each top the repair sound plays; its level flashes the car.
///
/// ```text
/// level 4 ┤    /\      /\
///         │   /  \    /  \
/// level 0 ┼──/    \──/    \──   one swing up and down a second
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RepairPulse {
    /// Its time, 0 to 0.5 s; kept between zones.
    pub timer: Fixed,
    falling: bool,
    /// The last step turned at the top: the repair sound plays.
    pub topped: bool,
}

impl RepairPulse {
    /// A step: the timer moves; past an end it turns, and steps back.
    fn step(&mut self, dt: Fixed) {
        let signed = |falling: bool| if falling { -dt } else { dt };
        self.timer += signed(self.falling);
        self.topped = self.timer > PULSE_TOP;
        if self.timer >= Fixed::ZERO && !self.topped {
            return;
        }
        self.falling = !self.falling;
        self.timer += signed(self.falling);
    }

    /// The flash's level, 0 to 4.
    #[must_use]
    pub fn level(self) -> u8 {
        (self.timer.raw().max(0) >> PULSE_LEVEL_SHIFT) as u8
    }
}

/// Whether a point is in a zone: within its height and its Manhattan radius, and on the inner side
/// of each edge of its quad.
fn inside(zone: &RepairZone, p: FixedVec3) -> bool {
    let o = zone.origin;
    if p.z <= o.z || p.z >= o.z + zone.height {
        return false;
    }
    if (o.x - p.x).abs() + (o.y - p.y).abs() >= zone.size {
        return false;
    }
    let term = |a: Fixed, b: Fixed| ((i64::from(a.raw()) * i64::from(b.raw())) >> 16) as i32;
    (0..4).all(|k| {
        let (a, b) = (zone.corners[k], zone.corners[(k + 1) % 4]);
        let (edge, to) = (b - a, p - a);
        term(-to.x, edge.y).wrapping_add(term(to.y, edge.x)) >= 0
    })
}

impl Car {
    /// One frame in the repair zones: `true` while the car is in one and has damage, which plays
    /// the repair sound.
    pub fn repair(&mut self, world: &CollisionWorld, dt: Fixed) -> bool {
        self.damage.repairing =
            !self.damage.marks.is_empty() && world.repair_zones.iter().any(|z| inside(z, self.pos));
        if !self.damage.repairing {
            self.damage.pulse.topped = false;
            return false;
        }
        self.damage.pulse.step(dt);
        let rate = repair_rate(world.repair_time);
        let count = self.damage.marks.len() as i32;
        let gain = ((i64::from(rate) * i64::from(dt.raw())) >> 16) as i32 / count;

        let mut changed = false;
        let mut k = 0;
        while k < self.damage.marks.len() {
            let mark = self.damage.marks[k];
            let piece = &mut self.damage.pieces[mark.zone.trailing_zeros() as usize];
            piece.hit_points = piece.hit_points.wrapping_add(gain);
            if piece.hit_points <= PIECE_HIT_POINTS {
                k += 1;
                continue;
            }
            changed = true;
            if mark.level == 0 {
                // Mended: the mark goes.
                piece.hit_points = PIECE_HIT_POINTS;
                self.damage.marks.remove(k);
            } else {
                // One deformation undone, its hit points from nothing.
                piece.state -= 1;
                piece.hit_points = 0;
                self.damage.marks[k].level -= 1;
                k += 1;
            }
        }
        if changed {
            self.restore_wheels();
        }
        self.stuck_timer = 0;
        true
    }

    /// A championship's damage carried into the next race: the pieces and marks as they were, the
    /// wheels worn again for every level marked.
    pub fn carry_damage(&mut self, carried: &Damage) {
        self.damage.pieces = carried.pieces;
        self.damage.marks.clone_from(&carried.marks);
        self.restore_wheels();
    }

    /// `HOLIGAN`: the car wrecked, its wheels worn for every level.
    pub fn wreck(&mut self) {
        self.damage.wreck();
        self.restore_wheels();
    }

    /// `GARAG`: the car as new, its wheels as set up.
    pub fn mend(&mut self) {
        self.damage.mend();
        self.restore_wheels();
    }

    /// The wheels as set up, then the wear of every level still marked.
    fn restore_wheels(&mut self) {
        for (part, base) in self.parts.iter_mut().zip(self.damage.base) {
            part.grip_x = base.grip_x;
            part.grip_y = base.grip_y;
            part.wheel_friction = base.friction;
        }
        let marks = self.damage.marks.clone();
        for mark in marks {
            for _ in 0..mark.level {
                self.wear(mark.zone);
            }
        }
    }

    /// What a broken zone does to its wheels.
    pub(crate) fn wear(&mut self, zones: u8) {
        for (wheel, grip, drag) in damage::wear(zones) {
            let part = &mut self.parts[wheel];
            let scaled = FixedVec3::new(part.grip_x, part.grip_y, Fixed::ZERO).scale(grip);
            (part.grip_x, part.grip_y) = (scaled.x, scaled.y);
            part.wheel_friction += (part.radius * part.radius) * drag;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps of 1/16 s: up to 0.5 s in 8, the 9th turns at the top, down to 0 in 8 more.
    #[test]
    fn the_pulse_swings_and_tops_once_a_second() {
        let sixteenth = Fixed::from_raw(0x1000);
        let mut pulse = RepairPulse::default();
        let mut levels = Vec::new();
        let mut tops = Vec::new();
        for _ in 0..18 {
            pulse.step(sixteenth);
            levels.push(pulse.level());
            tops.push(pulse.topped);
        }
        assert_eq!(
            levels,
            [0, 1, 1, 2, 2, 3, 3, 4, 4, 3, 3, 2, 2, 1, 1, 0, 0, 0]
        );
        assert_eq!(tops.iter().filter(|&&t| t).count(), 1);
        assert!(tops[8]);
    }

    #[test]
    fn the_rate_mends_everything_in_the_repair_time() {
        // 36,000,000 hit points over 10 s.
        assert_eq!(repair_rate(DEFAULT_REPAIR_TIME), 3_600_000);
        assert_eq!(repair_rate(Fixed::ZERO), FALLBACK_RATE);
    }

    #[test]
    fn a_point_is_inside_a_square_zone() {
        let c = |x, y| FixedVec3::new(Fixed::from_int(x), Fixed::from_int(y), Fixed::ZERO);
        let zone = RepairZone {
            corners: [c(0, 0), c(10, 0), c(10, 10), c(0, 10)],
            origin: c(5, 5),
            height: Fixed::from_int(5),
            size: Fixed::from_int(20),
        };
        let at =
            |x, y, z| FixedVec3::new(Fixed::from_int(x), Fixed::from_int(y), Fixed::from_int(z));
        assert!(inside(&zone, at(5, 5, 1)));
        assert!(!inside(&zone, at(15, 5, 1)));
        assert!(!inside(&zone, at(5, 5, 6)));
    }
}
