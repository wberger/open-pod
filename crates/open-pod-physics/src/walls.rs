// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{CHASSIS, Car, FaceRef, PARTS, WHEELS};
use crate::damage::{Zone, Zones};
use crate::impact::Impact;
use crate::world::{BOUNDS_MARGIN, CollisionWorld, Face, FaceShape, MAX_CANDIDATES};

/// `|Z·n|` below this means the part hits the face instead of standing on it.
const STANDING: Fixed = Fixed::from_raw(12_768);
/// Bounce of a wheel on an unusable road face.
const WHEEL_BOUNCE: Fixed = Fixed::ONE;
/// Bounce of the chassis on a road face.
const CHASSIS_BOUNCE: Fixed = Fixed::from_raw(20_000);
/// Bounce of a wall.
const WALL_BOUNCE: Fixed = Fixed::from_raw(72_089);
/// Reach added to the car's radius when collecting walls.
const WALL_MARGIN: Fixed = BOUNDS_MARGIN;
/// Sinks a car this far under its sector before it is put back.
const FALL_LIMIT: Fixed = Fixed::from_int(10);
/// What of a part's impulse counts for the sound of a hit.
const HIT_SHARE_SHIFT: u32 = 2;
/// The zones a part's hit damages: front right, rear right, front left, rear left wheel, and the
/// chassis (both sides).
const ZONE_SINGLE: [Zones; 5] = [
    Zones::of(&[Zone::FrontRight]),
    Zones::of(&[Zone::RearRight]),
    Zones::of(&[Zone::FrontLeft]),
    Zones::of(&[Zone::RearLeft]),
    Zones::of(&[Zone::RightSide, Zone::LeftSide]),
];
/// A wheel's corner and its side, when the other wheel of that side is hit too.
const ZONE_SIDE: [Zones; 4] = [
    Zones::of(&[Zone::FrontRight, Zone::RightSide]),
    Zones::of(&[Zone::RearRight, Zone::RightSide]),
    Zones::of(&[Zone::FrontLeft, Zone::LeftSide]),
    Zones::of(&[Zone::RearLeft, Zone::LeftSide]),
];
/// The other wheel on the same side.
const NEIGHBOUR: [usize; 4] = [1, 0, 3, 2];
/// Speed subtracted from the approach before an impact.
const IMPACT_SLACK: Fixed = Fixed::from_raw(17_300);
/// Wall friction (`20_000` over `10_000`, Coulomb limit).
const WALL_FRICTION: Fixed = Fixed::from_raw(10_000);
/// Ticks between forced road tests of the chassis.
const CHASSIS_TEST_PERIOD: u32 = 17;
/// Whether the chassis tests the road: 0 no.
const CHASSIS_SKIPS_ROAD: u8 = 0;

impl Car {
    /// Road and wall contacts of all parts. Returns `true` if the car fell under the track and must
    /// be put back.
    pub(crate) fn contacts(&mut self, world: &CollisionWorld) -> bool {
        self.search_counter = self.search_counter.wrapping_add(1);
        let mut merged: Vec<usize> = Vec::with_capacity(MAX_CANDIDATES);
        let mut found = 0;

        for i in 0..PARTS {
            let mut test_road = if i == CHASSIS { self.chassis_test() } else { 1 };

            let mut candidates = Vec::new();
            let kept = self.parts[i].on_ground && self.same_face(i, world);
            if kept {
                test_road = 1;
                found += 1;
                if let Some(sector) = self.parts[i].sector {
                    candidates.push(sector);
                }
            } else {
                self.parts[i].on_ground = false;
                let centre = self.parts[i].pos;
                let current = self.parts[i].sector.unwrap_or(0);
                candidates = if self.search_counter.wrapping_add(i as u32) & 3 != 0 {
                    world.local_search(centre, current)
                } else {
                    world.full_search(centre, current)
                };
                if !candidates.is_empty() {
                    found += 1;
                    self.parts[i].sector = None;
                }
                if test_road != CHASSIS_SKIPS_ROAD {
                    for &sector in &candidates {
                        if self.find_road(i, sector, world) {
                            self.parts[i].sector = Some(sector);
                            break;
                        }
                    }
                }
                if self.parts[i].sector.is_none() {
                    self.parts[i].sector = candidates.first().copied();
                }
            }
            for sector in candidates {
                if !merged.contains(&sector) && merged.len() < MAX_CANDIDATES {
                    merged.push(sector);
                }
            }
        }

        self.wall_contacts(&merged, world);

        if found != 0 {
            return false;
        }
        let Some(sector) = self.parts[0].sector else {
            return false;
        };
        world.sectors[sector].bbox_min.z - FALL_LIMIT > self.pos.z
    }

    /// Whether the chassis point needs the road test: not while all wheels stand on faces it cannot
    /// reach.
    fn chassis_test(&mut self) -> u8 {
        self.chassis_test_counter = self.chassis_test_counter.wrapping_add(1);
        if self.chassis_test_counter == CHASSIS_TEST_PERIOD {
            self.chassis_test_counter = 0;
            return 3;
        }
        if self.grounded_wheels() < WHEELS as i32 {
            return 2;
        }
        let z = self.rot[2];
        let n = |i: usize| self.parts[i].normal;
        if n(0).dot(z) < Fixed::ZERO {
            return 1;
        }
        // Order front right, front left, rear right, rear left, as the game compares them.
        for (a, b) in [(0, 2), (2, 1), (1, 3)] {
            if n(a) != n(b) && n(b).dot(z) < Fixed::ZERO {
                return 1;
            }
        }
        CHASSIS_SKIPS_ROAD
    }

    /// A part still on its last face.
    fn same_face(&mut self, i: usize, world: &CollisionWorld) -> bool {
        let Some(FaceRef { sector, face }) = self.parts[i].face else {
            return false;
        };
        let sector = &world.sectors[sector];
        let face = &sector.faces[face];
        let radius = self.parts[i].radius;
        let depth = sector.penetration_depth(face, self.parts[i].pos, radius);
        if depth == Fixed::ZERO {
            return false;
        }
        self.road_contact(i, face, depth);
        true
    }

    /// The first road face of a sector the part touches.
    fn find_road(&mut self, i: usize, sector_index: usize, world: &CollisionWorld) -> bool {
        let sector = &world.sectors[sector_index];
        let (centre, radius) = (self.parts[i].pos, self.parts[i].radius);
        for (index, face) in sector.faces.iter().enumerate() {
            if !face.road || !sector.bounds_overlap(face, centre, radius + BOUNDS_MARGIN) {
                continue;
            }
            let depth = sector.penetration_depth(face, centre, radius);
            if depth == Fixed::ZERO {
                continue;
            }
            let part = &mut self.parts[i];
            part.on_ground = true;
            part.normal = face.normal;
            part.face = Some(FaceRef {
                sector: sector_index,
                face: index,
            });
            part.terrain = face.terrain;
            self.road_contact(i, face, depth);
            return true;
        }
        false
    }

    /// A contact with the road: pushes the wheel along the car's Z and compresses the suspension,
    /// or else counts as a collision.
    fn road_contact(&mut self, i: usize, face: &Face, depth: Fixed) {
        let z = self.rot[2];
        let c = z.dot(face.normal);
        if i == CHASSIS || c.abs() <= STANDING {
            let bounce = if i == CHASSIS {
                CHASSIS_BOUNCE
            } else {
                WHEEL_BOUNCE
            };
            let normal = self.parts[i].normal;
            self.register_collision(i, normal, depth, bounce);
            return;
        }
        let inverse = Fixed::ONE.div_recip(c);
        let part = &mut self.parts[i];
        let mut along = depth * inverse;
        if part.suspension != Fixed::ZERO {
            along = along * (part.suspension + Fixed::ONE);
        }
        part.pos += z.scale(along);
        part.offset.z += along;
        self.impacts.push(Impact::Bump(along));
        let part = &mut self.parts[i];
        let speed = (-part.vel.dot(face.normal)) * inverse;
        part.vel += z.scale(speed);
        part.susp_vel += speed;
    }

    /// Accumulates a hit on a part. Only the first hit sets the normal.
    fn register_collision(&mut self, i: usize, normal: FixedVec3, depth: Fixed, bounce: Fixed) {
        let part = &mut self.parts[i];
        if part.col_depth == Fixed::ZERO {
            part.col_normal = normal;
            part.col_bounce = bounce;
            part.col_depth = depth;
            return;
        }
        let weighted = part.col_bounce * part.col_depth + bounce * depth;
        part.col_bounce = weighted.div_or_zero(part.col_depth + depth);
        let mut sum = part.col_normal.scale(part.col_depth) + normal.scale(depth);
        part.col_depth = sum.normalize_len();
    }

    /// The wall faces near the car against the parts. Airborne wheels that passed through the plane
    /// of a grounded one are also tested at their projection.
    fn wall_contacts(&mut self, sectors: &[usize], world: &CollisionWorld) {
        let mut hit = [false; PARTS];
        let wheels_down = self.grounded_wheels();
        let projections = if wheels_down == 2 || wheels_down == 3 {
            self.wheel_projections()
        } else {
            Vec::new()
        };

        let reach = self
            .parts
            .iter()
            .map(|p| p.offset.length() + p.radius)
            .fold(Fixed::ZERO, Fixed::max);
        let behind = -BOUNDS_MARGIN - reach;

        for &sector_index in sectors {
            let sector = &world.sectors[sector_index];
            let mut near = Vec::new();

            // The game walks triangles first, then quads.
            let triangles = sector.faces[sector.quads..].iter();
            let quads = sector.faces[..sector.quads].iter();
            for face in triangles.chain(quads) {
                if !face.wall || !sector.bounds_overlap(face, self.pos, reach + WALL_MARGIN) {
                    continue;
                }
                let corner = match &face.shape {
                    FaceShape::Triangle(c) => c[0],
                    FaceShape::Quad(c, _) => c[0],
                };
                let distance = (self.pos - sector.vertices[corner]).dot(face.normal);
                if distance >= reach || distance <= behind {
                    continue;
                }
                near.push(face);
                for (i, flag) in hit.iter_mut().enumerate() {
                    let (centre, radius) = (self.parts[i].pos, self.parts[i].radius);
                    if !sector.bounds_overlap(face, centre, radius + BOUNDS_MARGIN) {
                        continue;
                    }
                    let depth = sector.penetration_depth(face, centre, radius);
                    if depth != Fixed::ZERO {
                        *flag = true;
                        self.register_collision(i, face.normal, depth, WALL_BOUNCE);
                    }
                }
            }

            for &(centre, i) in &projections {
                if hit[i] {
                    continue;
                }
                let radius = self.parts[i].radius;
                for face in sector.faces[..sector.quads]
                    .iter()
                    .chain(&sector.faces[sector.quads..])
                {
                    if !near.iter().any(|n| std::ptr::eq(*n, face)) {
                        continue;
                    }
                    let depth = sector.penetration_depth(face, centre, radius);
                    if depth != Fixed::ZERO {
                        self.register_collision(i, face.normal, depth, WALL_BOUNCE);
                    }
                }
            }
        }
    }

    /// For each airborne wheel under the plane of a grounded one, its projection on that plane.
    fn wheel_projections(&self) -> Vec<(FixedVec3, usize)> {
        let mut out = Vec::new();
        for i in 0..WHEELS {
            for j in i + 1..WHEELS {
                let (a, b) = (&self.parts[i], &self.parts[j]);
                let (free, standing, index) = match (a.on_ground, b.on_ground) {
                    (false, true) => (a, b, i),
                    (true, false) => (b, a, j),
                    _ => continue,
                };
                let height = (free.pos - standing.pos).dot(standing.normal);
                let gap = height - (free.radius - standing.radius);
                if gap <= Fixed::ZERO {
                    out.push((free.pos + standing.normal.scale(-gap), index));
                }
            }
        }
        out
    }

    /// Wall impulses, each hit part's quarter of its impulse damaging its zones: a wheel's corner,
    /// or with the other wheel of its side hit too, that side.
    pub(crate) fn wall_impulses(&mut self, force: FixedVec3, dt: Fixed) {
        let hit: Vec<bool> = self
            .parts
            .iter()
            .map(|p| p.col_depth != Fixed::ZERO)
            .collect();
        let hits = hit.iter().filter(|&&h| h).count() as i32;
        if hits == 0 {
            return;
        }
        let k = self.chassis_mass.sar(8).div_recip(dt.shl(8));
        let vel = self.vel;
        if hits == 1 {
            let Some(index) = hit.iter().position(|&h| h) else {
                return;
            };
            let part = &mut self.parts[index];
            let n = part.col_normal;
            let vn = vel.dot(n);
            let mut tangent = vel + n.scale(-vn);
            let slide = tangent.normalize_len();
            let mut j = ((-vn - IMPACT_SLACK) * k) * part.col_bounce;
            let push = force.dot(n);
            if push < Fixed::ZERO {
                j -= push;
            }
            let mut strength = Fixed::ZERO;
            if j > Fixed::ZERO {
                part.impulse += n.scale(j);
                strength = j.sar(HIT_SHARE_SHIFT);
                self.damage_hit(ZONE_SINGLE[index], strength);
                let part = &mut self.parts[index];
                let limit = -(j * WALL_FRICTION);
                let friction = (-(slide * k)).max(limit);
                part.impulse += tangent.scale(friction);
            }
            self.sound_wall_hit(strength);
            return;
        }
        let mut strength = Fixed::ZERO;
        for index in 0..self.parts.len() {
            if !hit[index] {
                continue;
            }
            let part = &mut self.parts[index];
            let n = part.col_normal;
            let mut j = ((-vel.dot(n) - IMPACT_SLACK) * k) * part.col_bounce;
            let push = force.dot(n);
            if push < Fixed::ZERO {
                j -= push;
            }
            if j > Fixed::ZERO {
                j = if hits == 2 {
                    j.sar(1)
                } else {
                    j.div_recip(Fixed::from_int(hits))
                };
                part.impulse += n.scale(j);
                let zones = match NEIGHBOUR.get(index) {
                    Some(&other) if hit[other] => ZONE_SIDE[index],
                    _ => ZONE_SINGLE[index],
                };
                self.damage_hit(zones, j.sar(HIT_SHARE_SHIFT));
                strength += j.sar(HIT_SHARE_SHIFT);
            }
        }
        self.sound_wall_hit(strength);
    }

    /// A hit on the body: damage, and the wear of the wheels next to broken zones.
    pub(crate) fn damage_hit(&mut self, zones: Zones, j: Fixed) {
        if let Some(hit) = self.damage.hit(zones, j) {
            self.wear(hit.broken);
        }
    }

    /// Moves the car out of the walls.
    pub(crate) fn resolve_wall_penetration(&mut self) {
        let mut shift = FixedVec3::ZERO;
        let mut any = false;
        for part in &self.parts {
            if part.col_depth != Fixed::ZERO {
                shift += part.col_normal.scale(part.col_depth);
                any = true;
            }
        }
        if !any {
            return;
        }
        self.pos += shift;
        for part in &mut self.parts {
            part.pos += shift;
        }
    }
}
