// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::car::CarModels;
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{Car, Part, WHEELS};
use crate::trail::Trail;

/// Vertices and quads a wheel's ribbon holds. Older marks are overwritten.
pub const RIBBON_VERTICES: usize = 90;
/// See [`RIBBON_VERTICES`].
pub const RIBBON_QUADS: usize = 18;
/// A quad this long is closed, the next tick opens a new one.
const QUAD_LENGTH: Fixed = Fixed::from_raw(0x1_7530);
/// The mark's half width, of the wheel's.
const WIDTH_SHARE: Fixed = Fixed::from_raw(0xB333);
/// Wheels narrower than this count as [`DEFAULT_WHEEL_WIDTH`].
const NARROW_WHEEL: Fixed = Fixed::from_raw(0x3333);
const DEFAULT_WHEEL_WIDTH: Fixed = Fixed::from_raw(0x9C40);

/// Half the width of each wheel: of its mesh, from the first vertex to the last.
#[must_use]
pub fn wheel_half_widths(models: &CarModels) -> [Fixed; WHEELS] {
    std::array::from_fn(|w| {
        let vertices = &models.wheels[w].mesh.vertices;
        let width = match (vertices.first(), vertices.last()) {
            (Some(first), Some(last)) => (first.y - last.y).abs(),
            _ => Fixed::ZERO,
        };
        if width < NARROW_WHEEL {
            DEFAULT_WHEEL_WIDTH.sar(1)
        } else {
            width.sar(1)
        }
    })
}

/// How far a ribbon has got (`+0x560`, values as in the game).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RibbonState {
    /// No mark being laid.
    Idle = 0,
    /// Two vertices down, no quad yet.
    Started = 3,
    /// The last quad is closed.
    Closed = 1,
    /// The newest quad grows with the wheel.
    Open = 7,
}

/// A wheel's strip of quads.
#[derive(Clone, Debug)]
pub struct Ribbon {
    /// Where its vertices and quads are.
    pub trail: Trail,
    /// How far it has got.
    pub state: RibbonState,
}

impl Ribbon {
    fn new() -> Self {
        Self {
            trail: Trail::new(RIBBON_VERTICES, RIBBON_QUADS),
            state: RibbonState::Idle,
        }
    }

    /// Lays the mark up to the wheel's position now.
    fn extend(&mut self, contact: FixedVec3, side: FixedVec3, width: Fixed) {
        let offset = side.scale(width);
        let (outer, inner) = (contact + offset, contact - offset);

        match self.state {
            RibbonState::Idle => {
                self.trail.push(inner);
                self.trail.push(outer);
                self.state = RibbonState::Started;
            }
            RibbonState::Open => {
                let trail = &mut self.trail;
                let (front_inner, front_outer) = (trail.back(1), trail.back(0));
                trail.vertices[front_inner] = inner;
                trail.vertices[front_outer] = outer;
                if (trail.vertices[trail.back(3)] - inner).length() >= QUAD_LENGTH {
                    self.state = RibbonState::Closed;
                }
            }
            RibbonState::Started | RibbonState::Closed => {
                let trail = &mut self.trail;
                let quad = trail.take_quad();
                let from = [trail.back(0) as u16, trail.back(1) as u16];
                let to = [trail.push(inner), trail.push(outer)];
                trail.quads[quad] = [from[0], from[1], to[0], to[1]];
                self.state = RibbonState::Open;
            }
        }
    }

    /// The mark ends, the next one starts apart. A start without a quad is taken back.
    fn end(&mut self) {
        if self.state == RibbonState::Started {
            self.trail.next_vertex = self.trail.back(1);
        }
        self.state = RibbonState::Idle;
    }
}

/// Which way a wheel rolls, by the sign of its spin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rolling {
    Forward,
    Backward,
}

impl Rolling {
    pub(crate) fn of(spin: Fixed) -> Self {
        if spin < Fixed::ZERO {
            Self::Backward
        } else {
            Self::Forward
        }
    }
}

/// The marks of a human's car; the others leave none.
#[derive(Clone, Debug)]
pub struct SkidMarks {
    /// One ribbon per wheel.
    pub ribbons: [Ribbon; WHEELS],
    half_widths: [Fixed; WHEELS],
    /// The sector of the last tick (part `+0x20`).
    last_sector: [Option<usize>; WHEELS],
}

impl SkidMarks {
    /// Empty ribbons for wheels of these half widths.
    #[must_use]
    pub fn new(half_widths: [Fixed; WHEELS]) -> Self {
        Self {
            ribbons: std::array::from_fn(|_| Ribbon::new()),
            half_widths,
            last_sector: [None; WHEELS],
        }
    }

    /// The corners of every quad, counter-clockwise seen from above.
    pub fn quads(&self) -> impl Iterator<Item = [FixedVec3; 4]> + '_ {
        self.ribbons.iter().flat_map(|ribbon| {
            ribbon
                .trail
                .quads
                .iter()
                .map(|quad| quad.map(|corner| ribbon.trail.vertices[usize::from(corner)]))
        })
    }

    fn update_wheel(&mut self, w: usize, part: &Part, car_side: FixedVec3, before: Rolling) {
        let width = self.half_widths[w] * WIDTH_SHARE;
        let sector_changed = self.last_sector[w] != part.sector;
        self.last_sector[w] = part.sector;

        let ribbon = &mut self.ribbons[w];
        if !part.on_ground || sector_changed {
            ribbon.end();
        }
        if !part.on_ground {
            return;
        }
        if !part.skid_light && !part.skid_hard {
            ribbon.end();
            return;
        }

        // A little above the road: the wheel's point at 5/8 of its radius.
        let depth = Fixed::from_raw(part.radius.raw().wrapping_mul(5) >> 3);
        let contact = part.pos + part.normal.scale(-depth);

        // The side flips with the rolling direction, so the quads keep facing up.
        match (before, Rolling::of(part.spin)) {
            (Rolling::Forward, Rolling::Forward) => ribbon.extend(contact, car_side, width),
            (Rolling::Backward, Rolling::Backward) => ribbon.extend(contact, -car_side, width),
            _ => ribbon.end(),
        }
    }
}

impl Car {
    /// Lays the marks of this tick, with the rolling before the spin's update.
    pub(crate) fn lay_skid_marks(&mut self, before: [Rolling; WHEELS]) {
        let Some(marks) = &mut self.skid_marks else {
            return;
        };
        let side = self.rot[1];
        for (w, rolling) in before.into_iter().enumerate() {
            marks.update_wheel(w, &self.parts[w], side, rolling);
        }
    }
}
