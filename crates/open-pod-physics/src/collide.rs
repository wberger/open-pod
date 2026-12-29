// SPDX-License-Identifier: GPL-3.0-or-later
//! Car against car.
//!
//! ```text
//!   after every car's tick, each pair once, in driver order:
//!   boxes overlap? ── no ──▶ nothing
//!        │ depth, contact point and size, normal A → B
//!   zones of each car near the point, both ≠ 0
//!        │
//!   j = closing speed · reduced mass / dt        (0 when moving apart)
//!   B: force j along its axis nearest the normal, torque about its centre, damage, pushed
//!      half the depth along the normal; A: the same, mirrored
//! ```

use open_pod_formats::car::{CarModels, ChassisPiece, DamageState};
use open_pod_formats::common::Prism;
use open_pod_math::{Fixed, FixedVec3, hypot};

use crate::car::{CHASSIS, Car, WHEELS};
use crate::damage::{ZONES, Zone, Zones};
use crate::impact::Impact;
use crate::sound::CarSoundEvent;
use crate::world::CollisionWorld;

/// Pieces of the collision model: the six body pieces, then the four wheels.
pub const PIECES: usize = ZONES + WHEELS;
/// Impulses above this play the hit.
const LOUD_HIT: Fixed = Fixed::from_raw(8192);
/// Bounds start here.
const LOWEST: i32 = -i32::MAX;
const HIGHEST: i32 = i32::MAX;

/// A car's collision model, from its intact meshes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Hull {
    /// The box of all pieces.
    pub prism: Prism,
    /// Each piece's box, body pieces as [`ChassisPiece`], then wheels as the parts. Wheel boxes
    /// are about the wheel centre.
    pub pieces: [Prism; PIECES],
}

impl Hull {
    /// The boxes of a car's models. Damage keeps them: the game measures the intact meshes once.
    #[must_use]
    pub fn of(models: &CarModels) -> Self {
        let body = ChassisPiece::ALL.map(|piece| {
            &models
                .chassis_piece(DamageState::Intact, piece)
                .mesh
                .vertices
        });
        let wheels = models.wheels.each_ref().map(|wheel| &wheel.mesh.vertices);
        let meshes: Vec<&Vec<FixedVec3>> = body.into_iter().chain(wheels).collect();
        Self {
            prism: bounds(meshes.iter().flat_map(|m| m.iter())),
            pieces: std::array::from_fn(|i| bounds(meshes[i].iter())),
        }
    }
}

/// The box around points: centre and half extents from the bounds, `hypot` of the extents in X and
/// Y.
fn bounds<'a>(points: impl Iterator<Item = &'a FixedVec3>) -> Prism {
    let (mut lo, mut hi) = ([HIGHEST; 3], [LOWEST; 3]);
    for p in points {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v.raw());
            hi[k] = hi[k].max(v.raw());
        }
    }
    let centre = |k: usize| Fixed::from_raw(hi[k].wrapping_add(lo[k]) >> 1);
    let half = |k: usize| Fixed::from_raw(hi[k].wrapping_sub(lo[k]) >> 1);
    let extent = FixedVec3::new(half(0), half(1), half(2));
    Prism {
        extent,
        length: hypot(extent.x, extent.y),
        center: FixedVec3::new(centre(0), centre(1), centre(2)),
    }
}

/// Where the collision model is: the car's axes, its origin half the box's height below the chassis
/// point, and the wheels' places in car space.
pub(crate) struct Pose {
    pub(crate) rot: [FixedVec3; 3],
    pub(crate) pos: FixedVec3,
    /// Each piece's place; the body's are 0.
    pub(crate) offsets: [FixedVec3; PIECES],
}

/// Where two boxes touch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Contact {
    /// How far they overlap along the normal.
    pub(crate) depth: Fixed,
    /// Between the two boxes' nearest corners: the middle, and half their Manhattan distance.
    pub(crate) point: FixedVec3,
    pub(crate) size: Fixed,
    /// From A's centre towards B's.
    pub(crate) normal: FixedVec3,
}

fn get(v: FixedVec3, k: usize) -> Fixed {
    [v.x, v.y, v.z][k]
}

fn add(v: &mut FixedVec3, k: usize, d: Fixed) {
    match k {
        0 => v.x += d,
        1 => v.y += d,
        _ => v.z += d,
    }
}

/// `rot[0]·v.x + rot[1]·v.y + rot[2]·v.z + pos`, each product truncated.
pub(crate) fn to_world(rot: &[FixedVec3; 3], v: FixedVec3, pos: FixedVec3) -> FixedVec3 {
    let [x, y, z] = rot;
    FixedVec3::new(
        x.x * v.x + y.x * v.y + z.x * v.z,
        x.y * v.x + y.y * v.y + z.y * v.z,
        x.z * v.x + y.z * v.y + z.z * v.z,
    ) + pos
}

/// The point on each axis, products truncated.
fn to_local(rot: &[FixedVec3; 3], p: FixedVec3) -> FixedVec3 {
    let along = |a: FixedVec3| a.x * p.x + a.y * p.y + a.z * p.z;
    FixedVec3::new(along(rot[0]), along(rot[1]), along(rot[2]))
}

/// How the boxes of A and B overlap along the line between their centres, or `None`.
///
/// Each box's reach along the line is the sum of its extents projected on it; the corner
/// towards the other box is its centre plus or minus each extent.
pub(crate) fn overlap(a: &Prism, pa: &Pose, b: &Prism, pb: &Pose) -> Option<Contact> {
    let reach = a.length + b.length;
    let quick = Fixed::from_raw(reach.raw().wrapping_mul(2) >> 1);
    if (0..3).any(|k| (get(pa.pos, k) - get(pb.pos, k)).raw().wrapping_abs() > quick.raw()) {
        return None;
    }
    let ca = to_world(&pa.rot, a.center, pa.pos);
    let cb = to_world(&pb.rot, b.center, pb.pos);
    let mut normal = cb - ca;
    let distance = normal.normalize_len_by_squares();
    if distance > reach {
        return None;
    }

    // A's corner faces B: its extent along each axis by the side the normal leaves.
    let (mut corner_a, mut reach_a) = (a.center, Fixed::ZERO);
    for k in 0..3 {
        let (t, e) = (normal.dot(pa.rot[k]), get(a.extent, k));
        if t > Fixed::ZERO {
            add(&mut corner_a, k, e);
            reach_a += t * e;
        } else {
            add(&mut corner_a, k, -e);
            // The first axis rounds `−t`, the others `t`.
            reach_a = if k == 0 {
                reach_a + -t * e
            } else {
                reach_a - t * e
            };
        }
    }
    // B's faces A: the other way, and a zero projection counts as positive.
    let (mut corner_b, mut reach_b) = (b.center, Fixed::ZERO);
    for k in 0..3 {
        let (t, e) = (normal.dot(pb.rot[k]), get(b.extent, k));
        if t >= Fixed::ZERO {
            add(&mut corner_b, k, -e);
            reach_b += t * e;
        } else {
            add(&mut corner_b, k, e);
            reach_b = if k == 0 {
                reach_b + -t * e
            } else {
                reach_b - t * e
            };
        }
    }
    let depth = reach_b + reach_a - distance;
    if depth <= Fixed::ZERO {
        return None;
    }

    let sa = to_world(&pa.rot, corner_a, pa.pos);
    let sb = to_world(&pb.rot, corner_b, pb.pos);
    let middle = |u: Fixed, v: Fixed| Fixed::from_raw((u + v).raw() >> 1);
    let gap = (0..3).fold(0i32, |sum, k| {
        sum.wrapping_add((get(sa, k) - get(sb, k)).raw().wrapping_abs())
    });
    Some(Contact {
        depth,
        point: FixedVec3::new(middle(sa.x, sb.x), middle(sa.y, sb.y), middle(sa.z, sb.z)),
        size: Fixed::from_raw(gap >> 1),
        normal,
    })
}

/// The body zones near the contact; `None` when no piece is near, wheels included, which take no
/// damage. A piece is near when its centre is closer to the point than the contact's size and the
/// piece's `hypot` together. The body pieces come first, in [`Zone::ALL`]'s order.
pub(crate) fn zones(hull: &Hull, pose: &Pose, contact: &Contact) -> Option<Zones> {
    let p = to_local(&pose.rot, contact.point - pose.pos);
    let near = |i: usize| {
        let piece = &hull.pieces[i];
        let d = p - pose.offsets[i] - piece.center;
        d.length() < contact.size + piece.length
    };
    let body = Zone::ALL
        .into_iter()
        .filter(|zone| near(zone.index()))
        .fold(Zones::NONE, |zones, zone| zones | zone);
    let wheel = (ZONES..PIECES).any(near);
    (!body.is_empty() || wheel).then_some(body)
}

/// The impulse of two masses meeting along `n`: their closing speed times the reduced mass, over
/// the tick; 0 when they move apart.
pub(crate) fn impulse(
    va: FixedVec3,
    ma: Fixed,
    vb: FixedVec3,
    mb: Fixed,
    n: FixedVec3,
    dt: Fixed,
) -> Fixed {
    let closing = (va - vb).dot(n);
    if closing <= Fixed::ZERO {
        return Fixed::ZERO;
    }
    let (ma, mb) = (ma.raw(), mb.raw());
    let reduced = i64::from(ma.wrapping_mul(2)) * i64::from(mb) / i64::from(ma.wrapping_add(mb));
    let reduced = (reduced as i32) >> 8;
    let scaled_dt = i64::from(dt.raw().wrapping_shl(8));
    Fixed::from_raw((i64::from(closing.raw()) * i64::from(reduced) / scaled_dt) as i32)
}

impl Car {
    pub(crate) fn pose(&self) -> Pose {
        let drop = self.hull.prism.extent.z;
        let chassis = &self.parts[CHASSIS];
        let mut base = chassis.offset;
        base.z -= drop;
        let mut offsets = [FixedVec3::ZERO; PIECES];
        for (offset, wheel) in offsets[ZONES..].iter_mut().zip(&self.parts[..WHEELS]) {
            *offset = wheel.offset - base;
        }
        Pose {
            rot: self.rot,
            pos: chassis.pos + self.rot[2].scale(-drop),
            offsets,
        }
    }

    /// The impulse as a force along the car's axis nearest `n`, and its torque about the car.
    pub(crate) fn push(&mut self, contact: &Contact, n: FixedVec3, j: Fixed) {
        let [dx, dy, dz] = self.rot.map(|axis| n.dot(axis));
        let size = |d: Fixed| d.raw().wrapping_abs();
        let (axis, d) = if size(dx) > size(dy) {
            if size(dx) > size(dz) {
                (self.rot[0], dx)
            } else {
                (self.rot[2], dz)
            }
        } else if size(dy) > size(dz) {
            (self.rot[1], dy)
        } else {
            (self.rot[2], dz)
        };
        let axis = if d > Fixed::ZERO { axis } else { -axis };
        let force = axis.scale(j);
        self.ext_force += force;
        self.ext_torque += (contact.point - self.pos).cross(force);
    }

    /// Moves the car, its parts with it, and notes the beacons the chassis crossed.
    pub(crate) fn move_by(&mut self, by: FixedVec3, world: &CollisionWorld) {
        let from = self.parts[CHASSIS].pos;
        self.pos += by;
        self.update_parts();
        self.cross_beacons(world, from);
    }
}

/// Two cars against each other; `a` comes first in the driver order. Gives the impulse, 0 when they
/// do not touch.
pub fn collide(a: &mut Car, b: &mut Car, world: &CollisionWorld, dt: Fixed) -> Fixed {
    let (pa, pb) = (a.pose(), b.pose());
    let Some(contact) = overlap(&a.hull.prism, &pa, &b.hull.prism, &pb) else {
        return Fixed::ZERO;
    };
    let (Some(zones_a), Some(zones_b)) =
        (zones(&a.hull, &pa, &contact), zones(&b.hull, &pb, &contact))
    else {
        return Fixed::ZERO;
    };
    let n = contact.normal;
    let j = impulse(a.vel, a.chassis_mass, b.vel, b.chassis_mass, n, dt);
    let shift = n.scale(contact.depth.sar(1));

    b.push(&contact, n, j);
    b.damage_hit(zones_b, j);
    b.impacts.push(Impact::Collision(j));
    b.move_by(shift, world);

    a.push(&contact, -n, j);
    a.damage_hit(zones_a, j);
    a.impacts.push(Impact::Collision(j));
    a.move_by(-shift, world);
    j
}

/// Every pair of cars once, in driver order, after all ticks of a frame. A hard hit sounds once on
/// the first car, until a pair's hit is soft again.
pub fn collide_all(cars: &mut [Car], world: &CollisionWorld, dt: Fixed) {
    for i in 0..cars.len() {
        let (head, tail) = cars.split_at_mut(i + 1);
        let a = &mut head[i];
        for b in tail {
            let j = collide(a, b, world, dt);
            let latched = (a.sound_state.car_hit, b.sound_state.car_hit);
            if j > LOUD_HIT {
                if latched == (false, false) {
                    a.sound_state.car_hit = true;
                    b.sound_state.car_hit = true;
                    a.sound_events.push(CarSoundEvent::Shock);
                }
            } else if latched == (true, true) {
                a.sound_state.car_hit = false;
                b.sound_state.car_hit = false;
            }
        }
    }
}
