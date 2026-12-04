// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::common::{FaceIndices, Mesh};
use open_pod_formats::track::{RepairZone, Track};
use open_pod_math::{Fixed, FixedVec3};

use crate::beacons::{ScriptedBeacon, scripted_beacons};
use crate::graph::Graph;
use crate::setup::Difficulty;

/// Distance tested beyond the radius before the exact test.
pub(crate) const BOUNDS_MARGIN: Fixed = Fixed::from_raw(0x2_49F0);
/// A sphere this far behind a face no longer touches it.
const BEHIND_LIMIT: Fixed = Fixed::from_raw(-0x2_49F0);
/// The zero-normal threshold of a generated normal.
const SMALL_NORMAL: i32 = 0x2D5;
/// The loader widens every sector's box below the file's, and above.
const BOX_BELOW: Fixed = Fixed::from_int(2);
const BOX_ABOVE: Fixed = Fixed::from_int(10);
/// A part is in at most this many sectors.
pub(crate) const MAX_CANDIDATES: usize = 5;

/// The vertices and normals of a face.
#[derive(Clone, Debug)]
pub enum FaceShape {
    /// A triangle.
    Triangle([usize; 3]),
    /// A quad with the normals of its two triangles.
    Quad([usize; 4], [FixedVec3; 2]),
}

/// A face of the road or walls.
#[derive(Clone, Debug)]
pub struct Face {
    /// Normal from the file.
    pub normal: FixedVec3,
    /// Corners.
    pub shape: FaceShape,
    /// Drawn; the camera bumps into these.
    pub visible: bool,
    /// Wheels stand on it.
    pub road: bool,
    /// Parts collide with it.
    pub wall: bool,
    /// Index into the terrain table.
    pub terrain: u8,
}

/// One track sector as the physics sees it.
#[derive(Clone, Debug)]
pub struct Sector {
    /// Vertices.
    pub vertices: Vec<FixedVec3>,
    /// Quads first, then triangles: the order the game tests them.
    pub faces: Vec<Face>,
    /// How many of `faces` are quads.
    pub quads: usize,
    /// Lower corner.
    pub bbox_min: FixedVec3,
    /// Upper corner.
    pub bbox_max: FixedVec3,
    /// Sectors tested when the part is here; `None` keeps the sector out of every search.
    pub visible: Option<Vec<usize>>,
}

/// The road and walls of a track.
#[derive(Clone, Debug)]
pub struct CollisionWorld {
    /// All sectors.
    pub sectors: Vec<Sector>,
    /// The track graph of the difficulty level, if it has one.
    pub graph: Option<Graph>,
    /// Beacons of the forward direction with event chains.
    pub beacons: Vec<ScriptedBeacon>,
    /// Where damaged cars mend.
    pub repair_zones: Vec<RepairZone>,
    /// How long a full repair takes; 0 when the track gives none.
    pub repair_time: Fixed,
}

impl CollisionWorld {
    /// Builds the world from a parsed track, for the forward direction.
    #[must_use]
    pub fn from_track(track: &Track, difficulty: Difficulty) -> Self {
        let sectors = track
            .route
            .sectors
            .iter()
            .enumerate()
            .map(|(i, sector)| {
                let (faces, quads) = build_faces(&sector.mesh);
                Sector {
                    vertices: sector.mesh.vertices.clone(),
                    faces,
                    quads,
                    bbox_min: FixedVec3::new(
                        sector.bbox_min.x,
                        sector.bbox_min.y,
                        sector.bbox_min.z - BOX_BELOW,
                    ),
                    bbox_max: FixedVec3::new(
                        sector.bbox_max.x,
                        sector.bbox_max.y,
                        sector.bbox_max.z + BOX_ABOVE,
                    ),
                    visible: if track.unsearchable[i] {
                        None
                    } else {
                        Some(track.visibility[i].clone())
                    },
                }
            })
            .collect();
        let graph = track
            .forward
            .difficulties
            .get(difficulty.track_level())
            .and_then(Graph::from_level);
        Self {
            sectors,
            graph,
            beacons: scripted_beacons(track),
            repair_zones: track.repair_zones.clone(),
            repair_time: track.repair_time.unwrap_or(Fixed::ZERO),
        }
    }

    /// Candidate sectors around a point: the current one and its visible list.
    pub(crate) fn local_search(&self, p: FixedVec3, current: usize) -> Vec<usize> {
        let sector = &self.sectors[current];
        let mut out = Vec::new();
        if sector.visible.is_some() && sector.contains(p) {
            out.push(current);
        }
        for &other in track_list(sector) {
            let candidate = &self.sectors[other];
            if candidate.visible.is_some() && candidate.contains(p) && out.len() < MAX_CANDIDATES {
                out.push(other);
            }
        }
        out
    }

    /// Candidates over the whole track, the current one first.
    pub(crate) fn full_search(&self, p: FixedVec3, current: usize) -> Vec<usize> {
        let sector = &self.sectors[current];
        let mut out = Vec::new();
        if sector.visible.is_some() && sector.contains(p) {
            out.push(current);
        }
        for (i, candidate) in self.sectors.iter().enumerate() {
            if i != current
                && candidate.visible.is_some()
                && candidate.contains(p)
                && out.len() < MAX_CANDIDATES
            {
                out.push(i);
            }
        }
        out
    }

    /// The first sector holding a point.
    pub(crate) fn locate(&self, p: FixedVec3) -> Option<usize> {
        self.sectors
            .iter()
            .position(|s| s.visible.is_some() && s.contains(p))
    }
}

impl Sector {
    /// Strictly inside the box.
    fn contains(&self, p: FixedVec3) -> bool {
        let (lo, hi) = (self.bbox_min, self.bbox_max);
        lo.x < p.x && p.x < hi.x && lo.y < p.y && p.y < hi.y && lo.z < p.z && p.z < hi.z
    }

    /// Whether a sphere reaches the box.
    pub(crate) fn reaches(&self, p: FixedVec3, radius: Fixed) -> bool {
        let (lo, hi) = (self.bbox_min, self.bbox_max);
        lo.x - radius <= p.x
            && hi.x + radius >= p.x
            && lo.y - radius <= p.y
            && hi.y + radius >= p.y
            && lo.z - radius <= p.z
            && hi.z + radius >= p.z
    }

    /// Whether a sphere can reach the face: no X or Y side has all corners beyond it.
    pub(crate) fn may_touch(&self, face: &Face, centre: FixedVec3, radius: Fixed) -> bool {
        let corners: &[usize] = match &face.shape {
            FaceShape::Triangle(c) => c,
            FaceShape::Quad(c, _) => c,
        };
        let all = |test: &dyn Fn(FixedVec3) -> bool| {
            corners.iter().all(|&corner| test(self.vertices[corner]))
        };
        !(all(&|vertex| vertex.x > centre.x + radius)
            || all(&|vertex| vertex.x < centre.x - radius)
            || all(&|vertex| vertex.y > centre.y + radius)
            || all(&|vertex| vertex.y < centre.y - radius))
    }

    /// Penetration of a sphere into a face, or 0. 0 also means "no contact" in the game, so a
    /// sphere exactly at the radius is a miss. Of a quad, only the two outer edges of the chosen
    /// triangle are tested.
    pub(crate) fn sphere_depth(&self, face: &Face, centre: FixedVec3, radius: Fixed) -> Fixed {
        let at = |i: usize| self.vertices[i];
        let (normal, origin, edges): (FixedVec3, FixedVec3, &[(FixedVec3, FixedVec3)]) =
            match &face.shape {
                FaceShape::Triangle([p, q, r]) => (
                    face.normal,
                    at(*p),
                    &[(at(*p), at(*q)), (at(*q), at(*r)), (at(*r), at(*p))],
                ),
                FaceShape::Quad([p, q, r, s], normals) => {
                    let side = (at(*r) - at(*p)).cross(centre - at(*p)).dot(face.normal);
                    if side < Fixed::ZERO {
                        (normals[0], at(*p), &[(at(*p), at(*q)), (at(*q), at(*r))])
                    } else {
                        (normals[1], at(*p), &[(at(*r), at(*s)), (at(*s), at(*p))])
                    }
                }
            };
        if normal.is_zero() {
            return Fixed::ZERO;
        }
        let distance = (centre - origin).dot(normal);
        if distance > radius || distance < BEHIND_LIMIT {
            return Fixed::ZERO;
        }
        let inside = edges
            .iter()
            .all(|&(from, to)| (to - from).cross(centre - from).dot(normal) >= Fixed::ZERO);
        if inside {
            radius - distance
        } else {
            Fixed::ZERO
        }
    }
}

fn track_list(sector: &Sector) -> &[usize] {
    sector.visible.as_deref().unwrap_or_default()
}

/// Normal of a triangle: both edges unit, cross, normalised unless tiny.
fn generated_normal(first: FixedVec3, second: FixedVec3, third: FixedVec3) -> FixedVec3 {
    let (mut along, mut across) = (second - first, third - first);
    along.normalize();
    across.normalize();
    let mut normal = along.cross(across);
    let small = |value: Fixed| value.raw().wrapping_abs() < SMALL_NORMAL;
    if small(normal.x) && small(normal.y) && small(normal.z) {
        return FixedVec3::ZERO;
    }
    normal.normalize();
    normal
}

fn build_faces(mesh: &Mesh) -> (Vec<Face>, usize) {
    let mut quads = Vec::new();
    let mut triangles = Vec::new();
    for face in &mesh.faces {
        // The loader drops faces without a normal.
        if face.normal.is_zero() {
            continue;
        }
        let property = face.property;
        let make = |shape| Face {
            normal: face.normal,
            shape,
            visible: property.is_visible(),
            road: property.is_road(),
            wall: property.is_wall(),
            terrain: property.terrain(),
        };
        match face.indices {
            FaceIndices::Quad(i) => {
                let corner = |k: usize| mesh.vertices[i[k] as usize];
                let normals = [
                    generated_normal(corner(0), corner(1), corner(2)),
                    generated_normal(corner(2), corner(3), corner(0)),
                ];
                quads.push(make(FaceShape::Quad(i.map(|c| c as usize), normals)));
            }
            FaceIndices::Tri(i) => {
                triangles.push(make(FaceShape::Triangle(i.map(|c| c as usize))));
            }
        }
    }
    let count = quads.len();
    quads.extend(triangles);
    (quads, count)
}
