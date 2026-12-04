// SPDX-License-Identifier: GPL-3.0-or-later
//! `DURAL`'s chrome: a car's textured faces show the chrome page, mapped anew every frame from the
//! view.
//!
//! In the car's own axes, per corner with vertex `p` and its vertex normal `n`:
//!
//! ```text
//!   e = eye − p                      towards the eye
//!   r = 2(n·e)n − e                  e mirrored about the normal
//!   (cx, cy) = r.xy / |r.xy|         its heading in the car's x–y plane (0 when straight up)
//!   s = |r̂ × f|                      f the view direction: the sine between them
//!   (u, v) = 128 + 128·s·(cx, cy)    texels of the 256 chrome page
//! ```
//!
//! So a corner reflecting along the view takes the page's middle, one reflecting across it the rim,
//! in the direction it turns to.

use glam::{Mat4, Vec2, Vec3};
use open_pod_formats::car::CarModels;
use open_pod_formats::common::{FaceFill, Mesh};
use open_pod_math::FixedVec3;

use crate::{PartKind, TextureAtlas, VehicleScene, coords};

/// Vertices nearer than this on every axis count as one (raw `0x40`).
const SAME_PLACE: i32 = 0x40;

/// The page's middle and reach, in its 256 texel space.
const MIDDLE: f32 = 128.0;
/// The last texel: the original's byte wraps at 256.
const LAST: f32 = 255.0;

/// A chromed corner of a built mesh: its vertex there, and where it is and faces, in the
/// mesh's own renderer space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeCorner {
    /// Index into the built mesh's vertices.
    pub vertex: usize,
    /// Its place.
    pub position: Vec3,
    /// Its vertex normal, unit length.
    pub normal: Vec3,
}

/// The chromed corners of `mesh`, in the order [`crate::build_lit_mesh`] builds them: every corner
/// of a visible textured face (the face type's texture bit), with its vertex normal.
#[must_use]
pub fn chrome_corners(mesh: &Mesh) -> Vec<ChromeCorner> {
    let mut vertex = 0;
    let mut corners = Vec::new();
    for face in mesh.faces.iter().filter(|f| f.property.is_visible()) {
        let indices = face.indices.as_slice();
        if matches!(face.fill, FaceFill::Texture { .. }) {
            let face_normal = coords::to_render(face.normal).normalize_or_zero();
            for (k, &vi) in indices.iter().enumerate() {
                let vi = vi as usize;
                let normal = mesh
                    .vertex_normals
                    .get(vi)
                    .map_or(face_normal, |n| coords::to_render(*n).normalize_or_zero());
                corners.push(ChromeCorner {
                    vertex: vertex + k,
                    position: coords::to_render(mesh.vertices[vi]),
                    normal,
                });
            }
        }
        vertex += indices.len();
    }
    corners
}

/// The chrome texel of a corner seen from `eye` looking along `forward`, all in the mesh's
/// renderer space.
#[must_use]
pub fn chrome_texel(corner: &ChromeCorner, eye: Vec3, forward: Vec3) -> [u32; 2] {
    let e = eye - corner.position;
    let n = corner.normal;
    let r = 2.0 * n.dot(e) * n - e;
    // The car's x and y: renderer x and −z (`coords::from_pod_f32`).
    let flat = Vec2::new(r.x, -r.z);
    let heading = flat.try_normalize().unwrap_or(Vec2::ZERO);
    let sine = r
        .normalize_or_zero()
        .cross(forward.normalize_or_zero())
        .length();
    let texel = |c: f32| (MIDDLE + MIDDLE * sine * c).clamp(0.0, LAST) as u32;
    [texel(heading.x), texel(heading.y)]
}

/// The texels of a mesh's chromed corners for a view: `eye` and `forward` in the world,
/// `transform` the mesh's placement there.
#[must_use]
pub fn chrome_texels(
    corners: &[ChromeCorner],
    transform: Mat4,
    eye: Vec3,
    forward: Vec3,
) -> Vec<[u32; 2]> {
    let to_mesh = transform.inverse();
    let (eye, forward) = (
        to_mesh.transform_point3(eye),
        to_mesh.transform_vector3(forward),
    );
    corners
        .iter()
        .map(|corner| chrome_texel(corner, eye, forward))
        .collect()
}

/// A chromed scene's mapping: each chromed part's corners and its texture coordinates as
/// built, which a view's chrome replaces.
#[derive(Clone, Debug, PartialEq)]
pub struct ChromeMap {
    page: usize,
    parts: Vec<(PartKind, Vec<ChromeCorner>, Vec<Vec2>)>,
}

impl ChromeMap {
    /// The mapping of a scene built chromed ([`VehicleScene::from_car_chromed`]).
    #[must_use]
    pub fn of(scene: &VehicleScene) -> Option<Self> {
        let chrome = scene.chrome.as_ref()?;
        let parts = chrome
            .parts
            .iter()
            .filter_map(|(kind, corners)| {
                let part = scene.parts.iter().find(|part| part.kind == *kind)?;
                Some((*kind, corners.clone(), part.mesh.uvs.clone()))
            })
            .collect();
        Some(Self {
            page: chrome.page,
            parts,
        })
    }

    /// The texture coordinates of the parts `shown` for a view from `eye` along `forward`, `place`
    /// putting each part in the world.
    pub fn map(
        &self,
        atlas: &TextureAtlas,
        shown: impl Fn(PartKind) -> bool,
        place: impl Fn(PartKind) -> Mat4,
        (eye, forward): (Vec3, Vec3),
    ) -> Vec<(PartKind, Vec<Vec2>)> {
        self.parts
            .iter()
            .filter(|(kind, ..)| shown(*kind))
            .map(|(kind, corners, built)| {
                let texels = chrome_texels(corners, place(*kind), eye, forward);
                let mut uvs = built.clone();
                for (corner, texel) in corners.iter().zip(texels) {
                    if let Some(uv) = atlas.uv(self.page, texel) {
                        uvs[corner.vertex] = uv;
                    }
                }
                (*kind, uvs)
            })
            .collect()
    }
}

/// `DURAL`'s weld (`MeltTab`): over the 18 chassis meshes in file order (3 damage states × 6
/// pieces), every vertex not yet taken hands its normal to each later vertex at the same place,
/// within its mesh or the meshes after it. So the pieces meet without a seam in the chrome, and in
/// the light. No average: the first one's normal wins.
pub fn melt_normals(models: &mut CarModels) {
    let meshes: Vec<&mut Mesh> = models
        .chassis
        .iter_mut()
        .flatten()
        .map(|part| &mut part.mesh)
        .collect();
    melt(meshes);
}

/// [`melt_normals`] over `meshes`, in their order.
fn melt(mut meshes: Vec<&mut Mesh>) {
    let mut taken: Vec<Vec<bool>> = meshes
        .iter()
        .map(|m| vec![false; m.vertices.len()])
        .collect();
    for i in 0..meshes.len() {
        for j in 0..meshes[i].vertices.len() {
            if taken[i][j] {
                continue;
            }
            let (place, normal) = (
                meshes[i].vertices[j],
                meshes[i].vertex_normals.get(j).copied(),
            );
            let Some(normal) = normal else { continue };
            for m in i..meshes.len() {
                let first = if m == i { j + 1 } else { 0 };
                let mesh = &mut *meshes[m];
                let vertices = mesh.vertices.iter().zip(&mut mesh.vertex_normals);
                for ((vertex, slot), taken) in vertices.zip(&mut taken[m]).skip(first) {
                    if same_place(*vertex, place) {
                        *slot = normal;
                        *taken = true;
                    }
                }
            }
        }
    }
}

/// Within [`SAME_PLACE`] on every axis.
fn same_place(a: FixedVec3, b: FixedVec3) -> bool {
    let d = [a.x - b.x, a.y - b.y, a.z - b.z];
    d.iter().all(|c| c.raw().abs() < SAME_PLACE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(normal: Vec3) -> ChromeCorner {
        ChromeCorner {
            vertex: 0,
            position: Vec3::ZERO,
            normal,
        }
    }

    /// Facing the eye straight on, the reflection runs back along the view: the middle.
    #[test]
    fn facing_the_view_takes_the_middle() {
        let eye = Vec3::new(0.0, 10.0, 0.0);
        let texel = chrome_texel(&corner(Vec3::Y), eye, -Vec3::Y);
        assert_eq!(texel, [128, 128]);
    }

    /// Seen edge on, the reflection runs across the view: the rim, towards the car's side it
    /// turns to. Renderer −z is the car's +y.
    #[test]
    fn across_the_view_takes_the_rim() {
        // The eye along renderer +z grazes a face turned to x: it mirrors to −z, the car's +y,
        // square to a view along −x.
        let rim = chrome_texel(&corner(Vec3::X), Vec3::new(0.0, 0.0, 10.0), -Vec3::X);
        assert_eq!(rim, [128, 255]);
        // Half way: 45° between the reflection and the view, heading between x and y.
        let half = chrome_texel(
            &corner(Vec3::X),
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(0.0, 0.0, -1.0),
        );
        assert_eq!(half, [192, 192]);
    }

    fn mesh(vertices: &[(i32, i32)], normals: &[i32]) -> Mesh {
        let v = |x: i32, y: i32| FixedVec3::from_raw(x, y, 0);
        Mesh {
            vertices: vertices.iter().map(|&(x, y)| v(x, y)).collect(),
            faces: Vec::new(),
            vertex_normals: normals.iter().map(|&n| v(n, 0)).collect(),
            radius: open_pod_math::Fixed::ZERO,
        }
    }

    /// A vertex at the place of an earlier one, in its mesh or a later one, takes that one's
    /// normal; one a little off keeps its own; a taken vertex hands nothing on.
    #[test]
    fn later_vertices_take_the_first_normal_at_their_place() {
        let mut a = mesh(&[(0, 0), (0x1000, 0), (0x3F, 0)], &[1, 2, 3]);
        let mut b = mesh(&[(0x20, -0x20), (0x1000, 0x40), (0x1000, 0)], &[4, 5, 6]);
        melt(vec![&mut a, &mut b]);
        let normals = |m: &Mesh| {
            m.vertex_normals
                .iter()
                .map(|n| n.x.raw())
                .collect::<Vec<_>>()
        };
        assert_eq!(normals(&a), [1, 2, 1]);
        assert_eq!(normals(&b), [1, 5, 2]);
    }
}
