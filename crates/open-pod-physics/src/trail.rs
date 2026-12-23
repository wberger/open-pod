// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

/// Where a vertex waits until first used.
const UNUSED_VERTEX_Z: Fixed = Fixed::from_raw(10_000);

/// What skid marks and smoke have in common: rings of vertices and quads, where new ones overwrite
/// the oldest.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Trail {
    /// The vertex ring.
    pub vertices: Vec<FixedVec3>,
    /// The quad ring: indices into [`Self::vertices`].
    pub quads: Vec<[u16; 4]>,
    /// Next vertex to write.
    pub next_vertex: usize,
    /// Next quad to write.
    pub next_quad: usize,
}

impl Trail {
    pub(crate) fn new(vertices: usize, quads: usize) -> Self {
        Self {
            vertices: vec![FixedVec3::new(Fixed::ZERO, Fixed::ZERO, UNUSED_VERTEX_Z); vertices],
            quads: vec![[0; 4]; quads],
            next_vertex: 0,
            next_quad: 0,
        }
    }

    /// The vertex `back` steps before the newest.
    pub(crate) fn back(&self, back: usize) -> usize {
        let index = self.next_vertex as isize - 1 - back as isize;
        if index < 0 {
            (index + self.vertices.len() as isize) as usize
        } else {
            index as usize
        }
    }

    /// Writes the next vertex and returns its index.
    pub(crate) fn push(&mut self, vertex: FixedVec3) -> u16 {
        if self.next_vertex >= self.vertices.len() {
            self.next_vertex = 0;
        }
        let index = self.next_vertex;
        self.vertices[index] = vertex;
        self.next_vertex += 1;
        index as u16
    }

    /// Takes the next quad. The one after it collapses, so the oldest part vanishes before it
    /// would be reused.
    pub(crate) fn take_quad(&mut self) -> usize {
        let size = self.quads.len();
        let quad = self.next_quad;
        self.next_quad += 1;
        let oldest = match self.next_quad {
            n if n == size => 0,
            n if n < size => n,
            _ => 1,
        };
        let last = self.quads[oldest][3];
        self.quads[oldest] = [last; 4];

        if quad < size {
            quad
        } else {
            self.next_quad = 1;
            0
        }
    }
}
