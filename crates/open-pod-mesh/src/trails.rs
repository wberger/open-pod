// SPDX-License-Identifier: GPL-3.0-or-later
//! Skid marks and smoke as meshes whose vertices move: the quads stay, their corners change.

use glam::Vec3;

use crate::coords::from_pod_f32;
use crate::{Rgba, TriMesh};

/// Corners of a quad.
const QUAD_CORNERS: usize = 4;
/// A quad's triangles: counter-clockwise, as its corners run.
const QUAD_TRIANGLES: [u32; 6] = [0, 1, 2, 0, 2, 3];

/// A mesh of `quads` quads, all still at the origin. Trails are not lit or textured.
#[must_use]
pub fn trail_mesh(quads: usize) -> TriMesh {
    let vertices = quads * QUAD_CORNERS;
    TriMesh {
        positions: vec![Vec3::ZERO; vertices],
        normals: vec![Vec3::ZERO; vertices],
        uvs: vec![glam::Vec2::ZERO; vertices],
        colors: vec![[0; 4]; vertices],
        indices: (0..quads as u32)
            .flat_map(|quad| QUAD_TRIANGLES.map(|i| quad * QUAD_CORNERS as u32 + i))
            .collect(),
    }
}

/// The vertices of [`trail_mesh`] for these quads, whose corners are in POD axes.
pub fn trail_positions(quads: impl Iterator<Item = [[f32; 3]; 4]>) -> Vec<Vec3> {
    quads.flatten().map(from_pod_f32).collect()
}

/// White vertices of these alphas, for [`trail_mesh`]: what smoke adds to the screen.
pub fn trail_white(alphas: impl Iterator<Item = [u8; 4]>) -> Vec<Rgba> {
    alphas
        .flatten()
        .map(|alpha| [u8::MAX, u8::MAX, u8::MAX, alpha])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quad as the game lays it: corners counter-clockwise, seen from above.
    const QUAD: [[f32; 3]; 4] = [
        [0.0, 1.0, 5.0],
        [0.0, -1.0, 5.0],
        [2.0, -1.0, 5.0],
        [2.0, 1.0, 5.0],
    ];

    #[test]
    fn each_quad_has_its_own_corners_and_two_triangles() {
        let mesh = trail_mesh(3);
        assert_eq!(mesh.vertex_count(), 12);
        assert_eq!(mesh.triangle_count(), 6);
        assert_eq!(mesh.indices[6..12], [4, 5, 6, 4, 6, 7]);
    }

    #[test]
    fn the_positions_fill_the_mesh_in_quad_order() {
        let positions = trail_positions([QUAD, QUAD].into_iter());
        assert_eq!(positions.len(), trail_mesh(2).vertex_count());
        assert_eq!(positions[1], from_pod_f32(QUAD[1]));
        assert_eq!(positions[6], from_pod_f32(QUAD[2]));
    }

    #[test]
    fn white_keeps_each_corners_alpha() {
        let colors = trail_white(std::iter::once([0, 10, 20, 30]));
        assert_eq!(colors.len(), trail_mesh(1).vertex_count());
        assert_eq!(colors[2], [255, 255, 255, 20]);
    }

    /// The renderer culls by winding, so a mark must face up to be seen from above.
    #[test]
    fn a_quad_faces_up_in_render_space() {
        let p = trail_positions(std::iter::once(QUAD));
        let mesh = trail_mesh(1);
        for triangle in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| p[triangle[k] as usize]);
            let normal = (b - a).cross(c - a);
            assert!(normal.y > 0.0, "{normal}");
        }
    }
}
