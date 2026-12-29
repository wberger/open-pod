// SPDX-License-Identifier: GPL-3.0-or-later
//! Track objects that move when hit: the environment's global decorations.
//!
//! ```text
//!   after the car pairs, every frame:
//!   each car × each object        car↔object      hit → the object moves
//!   each moving object
//!       × each other object      object↔object   hit → the other moves
//!       step: gravity, ground and wall planes, integrate, turn; at rest it stops
//! ```

use open_pod_formats::common::{Decor, Prism};
use open_pod_formats::track::Environment;
use open_pod_math::{Fixed, FixedVec3};

use crate::car::Car;
use crate::collide::{Contact, PIECES, Pose, impulse, overlap, to_world, zones};
use crate::impact::Impact;
use crate::world::{CollisionWorld, FaceShape};

/// Gravity per contact sphere: its mass times this.
const GRAVITY: Fixed = Fixed::from_raw(45);
/// An object this far below its sector's floor is gone.
const FALLEN: Fixed = Fixed::from_int(8);
/// Object hits are a quarter as hard as car hits.
const OBJECT_HIT_SHIFT: u32 = 2;
/// A contact normal this close to a support's takes it over.
const SAME_SUPPORT: i32 = 58_000;
/// Grounded, the spin keeps this much each step.
const SPIN_KEPT: Fixed = Fixed::from_raw(60_000);
/// Slower along the ground, the object stops.
const SLIDING: Fixed = Fixed::from_raw(30_000);
/// A sideways force under this, per mass, does not move a grounded object.
const GRIP_LIMIT: i32 = 8;
/// More grounded contacts than this at rest: the object stops moving.
const RESTING_CONTACTS: usize = 2;

/// A normal an object rests on: a face's, or one an object hit stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NormalRef {
    /// A face of a sector.
    Face {
        /// The sector.
        sector: usize,
        /// The face, in the sector's order.
        face: usize,
    },
    /// The normal stored for an object's slot.
    Slot(usize),
}

/// What the spheres' sinking gives: the force with their weight, and how many touch the
/// ground and the wall.
struct Sinking {
    force: FixedVec3,
    grounded: usize,
    walled: usize,
}

/// A plane an object meets: a point on it and its normal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plane {
    /// The face's first corner, or the contact point.
    pub point: FixedVec3,
    /// Where the normal is.
    pub normal: NormalRef,
}

/// A collision sphere of an object (64 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sphere {
    /// Radius.
    pub radius: Fixed,
    /// Centre in the object.
    pub local: FixedVec3,
    /// Centre in the track, this step.
    pub world: FixedVec3,
    /// Mass, 16.16.
    pub mass: Fixed,
    /// The step's force that moves it.
    pub drive: FixedVec3,
    /// The step's force that holds it out of a plane: it moves the object, but
    /// does not stay in its velocity.
    pub hold: FixedVec3,
    /// The sector its object was last found touching.
    pub sector: usize,
    /// Touching the ground this step.
    pub on_ground: bool,
    /// Touching a wall this step.
    pub on_wall: bool,
}

/// A decoration that can be pushed (208 bytes).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackObject {
    /// Its place in the environment's global list, which also picks its model.
    pub placement: usize,
    /// Its box.
    pub prism: Prism,
    /// Mass, 16.16; divisions use its whole part.
    pub mass: Fixed,
    /// How much of its sliding speed it loses at once.
    pub friction: Fixed,
    /// Inertia per axis, raw divisors.
    pub inertia: [i32; 3],
    /// Hits lower them; nothing happens below 0.
    pub hit_points: i32,
    /// The stored matrix, as the placement gives it; its columns are the model's
    /// axes in the track.
    pub rot: [FixedVec3; 3],
    /// Position of its origin.
    pub pos: FixedVec3,
    /// Velocity.
    pub vel: FixedVec3,
    /// Angular velocity.
    pub spin: FixedVec3,
    /// The force of the frame's hits.
    pub force: FixedVec3,
    /// Their torque.
    pub torque: FixedVec3,
    /// What it rests on when no ground is under it.
    pub support: Option<Plane>,
    /// Its collision spheres.
    pub spheres: Vec<Sphere>,
}

/// The objects of a track.
#[derive(Clone, Debug, Default, Hash)]
pub struct TrackObjects {
    /// The objects, in the environment's order.
    pub objects: Vec<TrackObject>,
    /// Whether each slot moves. A deleted object's slot keeps its byte.
    pub moving: Vec<bool>,
    /// The normals of object hits, by slot.
    normals: Vec<FixedVec3>,
}

/// Whether a hit's normal leans like the other object's support, so the two share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lean {
    /// Nearly the same plane: its support is taken.
    Same,
    /// Another: the object gets its own, with the hit's normal.
    Own,
}

impl TrackObject {
    /// An object at a placement, at rest.
    #[must_use]
    pub fn new(
        placement: usize,
        decor: &Decor,
        rot: [FixedVec3; 3],
        pos: FixedVec3,
        world: &CollisionWorld,
    ) -> Self {
        let sector = world.locate(pos).unwrap_or_default();
        Self {
            placement,
            prism: decor.prism,
            mass: Fixed::from_raw(decor.mass),
            friction: Fixed::from_raw(decor.friction),
            inertia: [
                decor.inertia.x.raw(),
                decor.inertia.y.raw(),
                decor.inertia.z.raw(),
            ],
            hit_points: decor.resistance,
            rot,
            pos,
            vel: FixedVec3::ZERO,
            spin: FixedVec3::ZERO,
            force: FixedVec3::ZERO,
            torque: FixedVec3::ZERO,
            support: None,
            spheres: decor
                .contacts
                .iter()
                .map(|c| Sphere {
                    radius: c.radius,
                    local: c.center,
                    mass: Fixed::from_raw(c.mass),
                    sector,
                    ..Sphere::default()
                })
                .collect(),
        }
    }

    /// The model's axes in the track: the columns of the stored matrix. The game's routines that
    /// place points and boxes read the matrix so.
    fn axes(&self) -> [FixedVec3; 3] {
        let [r0, r1, r2] = self.rot;
        [
            FixedVec3::new(r0.x, r1.x, r2.x),
            FixedVec3::new(r0.y, r1.y, r2.y),
            FixedVec3::new(r0.z, r1.z, r2.z),
        ]
    }

    fn pose(&self) -> Pose {
        Pose {
            rot: self.axes(),
            pos: self.pos,
            offsets: [FixedVec3::ZERO; PIECES],
        }
    }

    /// Each grounded sphere's share of what the ground holds: the push into it, and the fall
    /// stopped.
    fn ground_hold(&self, n: FixedVec3, force: FixedVec3, grounded: usize, tick: i64) -> FixedVec3 {
        let pushed = n.dot(force);
        let mut share = if pushed < Fixed::ZERO {
            pushed.raw().wrapping_neg()
        } else {
            0
        };
        let falling = n.dot(self.vel);
        if falling < Fixed::ZERO {
            share = share
                .wrapping_sub(divide(i64::from(falling.raw()) * self.mass_units(), tick).raw());
        }
        n.scale(Fixed::from_raw(share / grounded as i32))
    }

    /// The spheres' pushes, spent: the force, the planes' hold and the torque.
    fn sum_spheres(&mut self, on_ground: FixedVec3) -> (FixedVec3, FixedVec3, FixedVec3) {
        let mut force = self.force;
        let mut out_of_planes = FixedVec3::ZERO;
        let mut torque = self.torque;
        for sphere in &mut self.spheres {
            if sphere.on_ground {
                sphere.drive += on_ground;
            }
            force += sphere.drive;
            out_of_planes += sphere.hold;
            torque += (sphere.world - self.pos).cross(sphere.drive);
            sphere.drive = FixedVec3::ZERO;
            sphere.hold = FixedVec3::ZERO;
        }
        (force, out_of_planes, torque)
    }

    /// Whole mass units, the divisor of the step.
    fn mass_units(&self) -> i64 {
        i64::from(self.mass.to_int())
    }

    /// Gravity on each sphere, and how far each sinks into the ground and wall, given as a point on
    /// each and its normal.
    fn sink(
        &mut self,
        ground: Option<(FixedVec3, FixedVec3)>,
        wall: Option<(FixedVec3, FixedVec3)>,
        tick: i64,
        tick_squared: i64,
    ) -> Sinking {
        let mut force = self.force;
        let (mut grounded, mut walled) = (0usize, 0usize);
        let axes = self.axes();
        for sphere in &mut self.spheres {
            (sphere.on_ground, sphere.on_wall) = (false, false);
            sphere.world = to_world(&axes, sphere.local, self.pos);
            let weight = sphere.mass * GRAVITY;
            force.z -= weight;
            sphere.drive.z -= weight;
            let units = i64::from(sphere.mass.to_int());
            if let Some((point, n)) = ground {
                let d = n.dot(sphere.world - point);
                if d < sphere.radius {
                    sphere.on_ground = true;
                    grounded += 1;
                    sphere.hold += n.scale(divide(
                        i64::from((sphere.radius - d).raw()) * units,
                        tick_squared,
                    ));
                }
            }
            if let Some((point, n)) = wall {
                let d = n.dot(sphere.world - point);
                if d < sphere.radius {
                    sphere.on_wall = true;
                    walled += 1;
                    sphere.hold += n.scale(divide(
                        i64::from((sphere.radius - d).raw()) * units,
                        tick_squared,
                    ));
                    // Moving into the wall: a bounce of 1.25 its speed.
                    let into = n.dot(self.vel);
                    if into < Fixed::ZERO {
                        let back = into.raw().wrapping_neg();
                        let back = back.wrapping_add(back >> 2);
                        sphere.drive += n.scale(divide(i64::from(back) * units, tick));
                    }
                }
            }
        }
        Sinking {
            force,
            grounded,
            walled,
        }
    }

    /// Spins by the torque and turns the rotation, kept orthonormal.
    fn turn(&mut self, torque: FixedVec3, tick: i64, dt: Fixed) {
        let [r0, r1, r2] = self.rot;
        let mut c0 = FixedVec3::new(r0.x, r1.x, r2.x);
        let mut c1 = FixedVec3::new(r0.y, r1.y, r2.y);
        let c2 = FixedVec3::new(r0.z, r1.z, r2.z);
        let w = [c0, c1, c2]
            .into_iter()
            .zip(self.inertia)
            .map(|(c, inertia)| divide(i64::from(torque.dot(c).raw()) * tick, i64::from(inertia)))
            .collect::<Vec<_>>();
        let turn = |row: FixedVec3| row.x * w[0] + row.y * w[1] + row.z * w[2];
        self.spin += FixedVec3::new(turn(r0), turn(r1), turn(r2));
        c0 += self.spin.cross(c0).scale(dt);
        let _ = c0.normalize_len();
        c1 += self.spin.cross(c1).scale(dt);
        let _ = c1.normalize_len();
        let c2 = c0.cross(c1);
        let c1 = c2.cross(c0);
        self.rot = [
            FixedVec3::new(c0.x, c1.x, c2.x),
            FixedVec3::new(c0.y, c1.y, c2.y),
            FixedVec3::new(c0.z, c1.z, c2.z),
        ];
    }

    /// A hit's force and torque, and the hit points it costs.
    fn hit(&mut self, contact: &Contact, n: FixedVec3, j: Fixed) {
        let force = n.scale(j);
        self.force += force;
        self.torque += (contact.point - self.pos).cross(force);
        // Below 0 the decoration's callbacks would run; decorations have none.
        self.hit_points -= j.raw() / 2;
    }
}

impl TrackObjects {
    /// The environment's global decorations; the sector lists are scenery.
    #[must_use]
    pub fn new(environment: &Environment, world: &CollisionWorld) -> Self {
        let objects: Vec<TrackObject> = environment
            .placements
            .first()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(k, p)| {
                let decor = &environment.descriptors[p.descriptor].decor;
                TrackObject::new(k, decor, p.rotation.rows, p.position, world)
            })
            .collect();
        Self::of(objects)
    }

    /// These objects, at rest.
    #[must_use]
    pub fn of(objects: Vec<TrackObject>) -> Self {
        let count = objects.len();
        Self {
            objects,
            moving: vec![false; count],
            normals: vec![FixedVec3::ZERO; count],
        }
    }

    /// The normal stored for a slot by an object hit.
    #[must_use]
    pub fn stored_normal(&self, slot: usize) -> FixedVec3 {
        self.normals[slot]
    }

    fn normal(&self, at: NormalRef, world: &CollisionWorld) -> FixedVec3 {
        match at {
            NormalRef::Face { sector, face } => world.sectors[sector].faces[face].normal,
            NormalRef::Slot(k) => self.normals[k],
        }
    }

    /// The object pass of a frame: every car against every object, then each moving object against
    /// the others, and its step.
    pub fn update(&mut self, cars: &mut [Car], world: &CollisionWorld, dt: Fixed) {
        for car in cars.iter_mut() {
            for k in 0..self.objects.len() {
                if hit_by_car(car, &mut self.objects[k], world, dt) {
                    self.moving[k] = true;
                }
            }
        }
        let mut k = 0;
        while k < self.objects.len() {
            if self.moving[k] {
                for other in 0..self.objects.len() {
                    if other != k && self.collide_pair(k, other, dt, world) {
                        self.moving[other] = true;
                    }
                }
                self.step(k, world, dt);
            }
            k += 1;
        }
    }

    /// A moving object `a` against another `b`.
    fn collide_pair(&mut self, a: usize, b: usize, dt: Fixed, world: &CollisionWorld) -> bool {
        let (oa, ob) = (&self.objects[a], &self.objects[b]);
        let Some(contact) = overlap(&oa.prism, &oa.pose(), &ob.prism, &ob.pose()) else {
            return false;
        };
        let n = contact.normal;
        let j = Fixed::from_raw(
            impulse(oa.vel, oa.mass, ob.vel, ob.mass, n, dt).raw() >> OBJECT_HIT_SHIFT,
        );
        let shift = n.scale(Fixed::from_raw(contact.depth.raw() / 2));
        self.objects[b].pos += shift;
        self.objects[b].hit(&contact, n, j);
        self.objects[a].pos -= shift;
        self.objects[a].hit(&contact, -n, j);

        // The one resting on nothing takes the other's support, or the hit's normal.
        let point = contact.point;
        let share = |this: &Self, from: Plane| {
            let along = this.normal(from.normal, world).dot(-n);
            if along.raw().wrapping_abs() > SAME_SUPPORT {
                Lean::Same
            } else {
                Lean::Own
            }
        };
        if self.objects[a].support.is_none() {
            if let Some(theirs) = self.objects[b].support {
                self.objects[a].support =
                    Some(self.adopt(a, theirs, share(self, theirs), n, point));
            }
        } else if self.objects[b].support.is_none()
            && let Some(ours) = self.objects[a].support
        {
            self.objects[b].support = Some(self.adopt(b, ours, share(self, ours), n, point));
        }
        true
    }

    /// The support an object takes from another: theirs, or its own slot with the normal.
    fn adopt(
        &mut self,
        k: usize,
        theirs: Plane,
        lean: Lean,
        n: FixedVec3,
        point: FixedVec3,
    ) -> Plane {
        if lean == Lean::Same {
            Plane { point, ..theirs }
        } else {
            self.normals[k] = -n;
            Plane {
                point,
                normal: NormalRef::Slot(k),
            }
        }
    }
}

impl TrackObjects {
    /// One step of a moving object.
    fn step(&mut self, k: usize, world: &CollisionWorld, dt: Fixed) {
        let (tick, tick_squared) = (i64::from(dt.raw()), i64::from((dt * dt).raw()));

        // 1. The sectors it is in; out of all and below the floor, it is gone.
        let object = &self.objects[k];
        let current = object.spheres.first().map_or(0, |s| s.sector);
        let sectors = world.local_search(object.pos, current);
        if sectors.is_empty() && object.pos.z < world.sectors[current].bbox_min.z - FALLEN {
            self.delete(k);
            return;
        }

        // 2., 3. The planes it meets; without ground, but pushed, its support stands in.
        let (found, wall) = planes(&mut self.objects[k], &sectors, world);
        let object = &mut self.objects[k];
        let ground = if found.is_none() && !object.force.is_zero() {
            object.support
        } else {
            object.support = found;
            found
        };
        let ground_n = ground.map(|p| self.normal(p.normal, world));
        let wall_n = wall.map(|p| self.normal(p.normal, world));
        let object = &mut self.objects[k];

        // 4. Each sphere: gravity, and how far it sinks into the planes.
        let ground_at = ground.zip(ground_n).map(|(plane, n)| (plane.point, n));
        let wall_at = wall.zip(wall_n).map(|(plane, n)| (plane.point, n));
        let Sinking {
            force,
            grounded,
            walled,
        } = object.sink(ground_at, wall_at, tick, tick_squared);

        // 5. The ground holds what pushes into it, shared by the grounded spheres; a wall
        //    takes the hit's force into it.
        let units = object.mass_units();
        let on_ground = match (grounded > 0, ground_n) {
            (true, Some(n)) => object.ground_hold(n, force, grounded, tick),
            _ => FixedVec3::ZERO,
        };
        if let (true, Some(n)) = (walled > 0, wall_n) {
            let into = n.dot(object.force);
            if into < Fixed::ZERO {
                object.force -= n.scale(into);
            }
        }

        // 6. The sums of the spheres.
        let (mut force, out_of_planes, torque) = object.sum_spheres(on_ground);

        // 7. On the ground, a small sideways force does not move it.
        if let (true, Some(n)) = (grounded > 0, ground_n) {
            let side = along_plane(force, n);
            let per_mass = (i64::from(side.length().raw()) << 16) / i64::from(object.mass.raw());
            if per_mass < i64::from(GRIP_LIMIT) {
                force -= side;
            }
        }

        // 8. Move: the position also takes the planes' hold, the velocity only the forces.
        let total = out_of_planes + force;
        let per_mass = |v: Fixed| divide(i64::from(v.raw()) * tick, units);
        let moved =
            object.vel + FixedVec3::new(per_mass(total.x), per_mass(total.y), per_mass(total.z));
        object.vel += FixedVec3::new(per_mass(force.x), per_mass(force.y), per_mass(force.z));
        object.pos += FixedVec3::new(moved.x * dt, moved.y * dt, moved.z * dt);

        // 9. Turn, about the rotation's columns.
        object.turn(torque, tick, dt);
        object.force = FixedVec3::ZERO;
        object.torque = FixedVec3::ZERO;

        // 10. On the ground it slows; slow enough, it stops.
        let Some(n) = ground_n.filter(|_| grounded > 0) else {
            return;
        };
        object.spin = object.spin.scale(SPIN_KEPT);
        let sliding = along_plane(object.vel, n);
        if sliding.length() >= SLIDING {
            object.vel -= sliding.scale(object.friction);
            return;
        }
        object.vel -= moved;
        if grounded > RESTING_CONTACTS {
            object.spin = FixedVec3::ZERO;
            self.moving[k] = false;
        }
    }

    /// An object fallen out of the track: the ones after it move down a slot; the moving bytes and
    /// stored normals stay where they are. The original parks the record past the count for its
    /// reset, which the port lacks.
    fn delete(&mut self, k: usize) {
        self.objects.remove(k);
    }
}

/// `v` less its part along `n`.
fn along_plane(v: FixedVec3, n: FixedVec3) -> FixedVec3 {
    v - n.scale(v.dot(n))
}

/// A 64-bit quotient truncated to 32 bits, as `idiv` gives it.
fn divide(numerator: i64, divisor: i64) -> Fixed {
    Fixed::from_raw((numerator / divisor) as i32)
}

/// The planes the object's bounding sphere reaches, in the first sector where it reaches any: the
/// last quad, else the first triangle, that does. A road face is the ground, any other the wall.
/// The sector goes to the first sphere.
fn planes(
    object: &mut TrackObject,
    sectors: &[usize],
    world: &CollisionWorld,
) -> (Option<Plane>, Option<Plane>) {
    let centre = to_world(&object.axes(), object.prism.center, object.pos);
    let radius = object.prism.length;
    let (mut ground, mut wall) = (None, None);
    for &s in sectors {
        let sector = &world.sectors[s];
        let triangles = sector.quads..sector.faces.len();
        let quads = (0..sector.quads).filter_map(|f| touched(world, s, f, centre, radius));
        let mut found = Vec::from_iter(quads);
        if !(found.iter().any(|(_, road)| *road) && found.iter().any(|(_, road)| !*road)) {
            found.extend(
                triangles
                    .into_iter()
                    .find_map(|f| touched(world, s, f, centre, radius)),
            );
        }
        // Later faces win; the original first checks the quads' result, which only stops
        // the triangles when both kinds were found.
        for (plane, road) in found {
            if road {
                ground = Some(plane);
            } else {
                wall = Some(plane);
            }
            if let Some(first) = object.spheres.first_mut() {
                first.sector = s;
            }
        }
        if ground.is_some() || wall.is_some() {
            break;
        }
    }
    (ground, wall)
}

/// The plane of a face the sphere reaches, and whether it is road.
fn touched(
    world: &CollisionWorld,
    s: usize,
    f: usize,
    centre: FixedVec3,
    radius: Fixed,
) -> Option<(Plane, bool)> {
    let sector = &world.sectors[s];
    let face = &sector.faces[f];
    if sector.penetration_depth(face, centre, radius) <= Fixed::ZERO {
        return None;
    }
    let corner = match &face.shape {
        FaceShape::Triangle(c) => c[0],
        FaceShape::Quad(c, _) => c[0],
    };
    let plane = Plane {
        point: sector.vertices[corner],
        normal: NormalRef::Face { sector: s, face: f },
    };
    Some((plane, face.road))
}

/// A car against an object: the object is pushed and set moving.
fn hit_by_car(car: &mut Car, object: &mut TrackObject, world: &CollisionWorld, dt: Fixed) -> bool {
    let pose = car.pose();
    let Some(contact) = overlap(&car.hull.prism, &pose, &object.prism, &object.pose()) else {
        return false;
    };
    let Some(hit_zones) = zones(&car.hull, &pose, &contact) else {
        return false;
    };
    let n = contact.normal;
    let j = impulse(car.vel, car.chassis_mass, object.vel, object.mass, n, dt);
    let shift = n.scale(Fixed::from_raw(contact.depth.raw() / 2));
    object.pos += shift;
    object.hit(&contact, n, j);

    car.move_by(-shift, world);
    car.push(&contact, -n, j);
    car.damage_hit(hit_zones, j);
    car.impacts.push(Impact::Collision(j));
    true
}
