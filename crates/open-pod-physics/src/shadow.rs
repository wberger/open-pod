// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{CHASSIS, Car};
use crate::world::{BOUNDS_MARGIN, CollisionWorld, Face, FaceShape, Sector};

/// A face's first corner may be this far below the car.
const MOST_BELOW: Fixed = Fixed::from_int(80);
/// ... and this far above it.
const MOST_ABOVE: Fixed = Fixed::from_int(-10);
/// Faces whose normal has less of Z than this are nearly vertical.
const NEARLY_VERTICAL: Fixed = Fixed::from_raw(0x300);

/// Where a car's shadow lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowPlacement {
    /// On the face, under the car.
    pub position: FixedVec3,
    /// The car's forward direction, in the face's plane.
    pub forward: FixedVec3,
    /// `up × forward`.
    pub left: FixedVec3,
    /// The face's normal.
    pub up: FixedVec3,
}

/// Whether the point lies on the inner side of an edge, seen from above.
fn inside_edge(point: FixedVec3, from: FixedVec3, to: FixedVec3) -> bool {
    let (dx, dy) = (point.x - from.x, point.y - from.y);
    dy * (to.x - from.x) + (-dx) * (to.y - from.y) >= Fixed::ZERO
}

/// Whether a face lies under a point: a road, or anything else facing up.
fn under(sector: &Sector, face: &Face, point: FixedVec3) -> bool {
    let corners: &[usize] = match &face.shape {
        FaceShape::Triangle(c) => c,
        FaceShape::Quad(c, _) => c,
    };
    let height = point.z - sector.vertices[corners[0]].z;
    if height >= MOST_BELOW || height < MOST_ABOVE || !sector.may_touch(face, point, BOUNDS_MARGIN)
    {
        return false;
    }
    (0..corners.len()).all(|i| {
        let from = sector.vertices[corners[i]];
        let to = sector.vertices[corners[(i + 1) % corners.len()]];
        inside_edge(point, from, to)
    })
}

impl Car {
    /// Where the render model hangs: the chassis point, lowered by half the box.
    fn model_position(&self) -> FixedVec3 {
        self.parts[CHASSIS].pos - self.rot[2].scale(self.half_height)
    }

    /// The shadow, or `None` without a face below the car. Quads come first, and the search stays
    /// in the car's stored sector (the rear right wheel's).
    #[must_use]
    pub fn shadow(&self, world: &CollisionWorld) -> Option<ShadowPlacement> {
        let sector = &world.sectors[self.parts[1].sector?];
        let point = self.model_position();
        let face = sector.faces.iter().find(|f| under(sector, f, point))?;

        let first = match &face.shape {
            FaceShape::Triangle(c) => c[0],
            FaceShape::Quad(c, _) => c[0],
        };
        let corner = sector.vertices[first];
        let up = face.normal;
        let z = if up.z > NEARLY_VERTICAL {
            let flat = FixedVec3::new(point.x - corner.x, point.y - corner.y, Fixed::ZERO);
            corner.z - flat.dot(up).div_or_zero(up.z)
        } else {
            corner.z
        };

        let mut left = up.cross(self.rot[0]);
        let _ = left.normalize_len();
        Some(ShadowPlacement {
            position: FixedVec3::new(point.x, point.y, z),
            forward: left.cross(up),
            left,
            up,
        })
    }
}
