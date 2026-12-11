// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Mat4, Vec2, Vec3};
use open_pod_formats::common::{FaceFill, Mesh, Shading};

use crate::light::{ObjectLight, RenderProfile};
use crate::{Rgba, TextureAtlas, color, coords};

/// An indexed triangle mesh in renderer space.
///
/// Every face gets its own vertices, because texture coordinates and colours are per face
/// corner in the source data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriMesh {
    /// Vertex positions.
    pub positions: Vec<Vec3>,
    /// Vertex normals (unit length or zero).
    pub normals: Vec<Vec3>,
    /// Texture coordinates into the car's [`TextureAtlas`].
    pub uvs: Vec<Vec2>,
    /// Vertex colours: the plain face colour (white for textured faces) for unlit meshes,
    /// the 16-bit table encoding of [`build_lit_mesh`] for lit ones.
    ///
    /// Alpha is a flag, not opacity: 0 marks corners of colour-keyed faces (property
    /// `0x100`), whose black texels the renderer must discard. [`UNLIT_ALPHA`] and
    /// [`KEYED_UNLIT_ALPHA`] mark faces the fog skips, [`STIPPLE_ALPHA`] those to stipple. All
    /// other corners are 255.
    pub colors: Vec<Rgba>,
    /// Triangle list, counter-clockwise when seen from the front.
    pub indices: Vec<u32>,
}

impl TriMesh {
    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Returns `true` if there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Axis-aligned bounds after applying `transform`, or `None` for an empty mesh.
    pub fn bounds(&self, transform: Mat4) -> Option<(Vec3, Vec3)> {
        self.positions
            .iter()
            .map(|&p| transform.transform_point3(p))
            .fold(None, |acc, p| {
                Some(acc.map_or((p, p), |(lo, hi): (Vec3, Vec3)| (lo.min(p), hi.max(p))))
            })
    }

    /// Appends `other` with `transform` applied. The transform must be rigid (rotation and
    /// translation), so normals only need its rotation.
    pub fn append(&mut self, other: &TriMesh, transform: Mat4) {
        let base = self.positions.len() as u32;
        self.positions.extend(
            other
                .positions
                .iter()
                .map(|&p| transform.transform_point3(p)),
        );
        self.normals.extend(
            other
                .normals
                .iter()
                .map(|&n| transform.transform_vector3(n).normalize_or_zero()),
        );
        self.uvs.extend_from_slice(&other.uvs);
        self.colors.extend_from_slice(&other.colors);
        self.indices.extend(other.indices.iter().map(|&i| base + i));
    }

    /// Returns `true` if the ray from `origin` along `direction` hits a triangle (either
    /// side) in front of the origin (Möller–Trumbore).
    #[allow(clippy::many_single_char_names)] // the textbook names of the algorithm
    pub fn ray_hits(&self, origin: Vec3, direction: Vec3) -> bool {
        const EPSILON: f32 = 1e-6;
        self.indices.as_chunks::<3>().0.iter().any(|tri| {
            let [a, b, c] = tri.map(|i| self.positions[i as usize]);
            let (e1, e2) = (b - a, c - a);
            let p = direction.cross(e2);
            let det = e1.dot(p);
            if det.abs() < EPSILON {
                return false;
            }
            let inv = 1.0 / det;
            let s = origin - a;
            let u = s.dot(p) * inv;
            if !(0.0..=1.0).contains(&u) {
                return false;
            }
            let q = s.cross(e1);
            let v = direction.dot(q) * inv;
            v >= 0.0 && u + v <= 1.0 && e2.dot(q) * inv > EPSILON
        })
    }

    /// Splits the mesh into pieces of at most `max_vertices` vertices each, without
    /// splitting a triangle. Renderers with 16-bit indices need this for large meshes.
    pub fn split(&self, max_vertices: usize) -> Vec<TriMesh> {
        self.split_with_sources(max_vertices)
            .into_iter()
            .map(|(piece, _)| piece)
            .collect()
    }

    /// [`Self::split`], each piece with the source index of each of its vertices: what a
    /// recolouring of the whole mesh needs to recolour the pieces.
    pub fn split_with_sources(&self, max_vertices: usize) -> Vec<(TriMesh, Vec<usize>)> {
        assert!(max_vertices >= 3, "a piece must hold at least one triangle");
        let mut pieces = Vec::new();
        let mut piece = TriMesh::default();
        let mut sources = Vec::new();
        // Index of each source vertex in the current piece, if already copied.
        let mut remap = vec![u32::MAX; self.vertex_count()];
        for tri in self.indices.as_chunks::<3>().0 {
            let new = tri
                .iter()
                .filter(|&&i| remap[i as usize] == u32::MAX)
                .count();
            if piece.vertex_count() + new > max_vertices {
                pieces.push((std::mem::take(&mut piece), std::mem::take(&mut sources)));
                remap.fill(u32::MAX);
            }
            for &i in tri {
                let i = i as usize;
                if remap[i] == u32::MAX {
                    remap[i] = piece.push_vertex(
                        self.positions[i],
                        self.normals[i],
                        self.uvs[i],
                        self.colors[i],
                    );
                    sources.push(i);
                }
                piece.indices.push(remap[i]);
            }
        }
        if !piece.is_empty() {
            pieces.push((piece, sources));
        }
        pieces
    }

    fn push_vertex(&mut self, position: Vec3, normal: Vec3, uv: Vec2, color: Rgba) -> u32 {
        let index = self.positions.len() as u32;
        self.positions.push(position);
        self.normals.push(normal);
        self.uvs.push(uv);
        self.colors.push(color);
        index
    }
}

/// Converts a POD mesh into a triangle mesh that samples `atlas`, unlit: corners carry the
/// plain face colour (white for textured faces).
pub fn build_mesh(mesh: &Mesh, atlas: &TextureAtlas) -> TriMesh {
    build_with(mesh, atlas, |_, color, _, _| color)
}

/// One face corner, as seen by the light function of [`build_lit_mesh`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// Index of the vertex in the source mesh.
    pub vertex: usize,
    /// Position of the vertex (renderer space, mesh-local).
    pub position: Vec3,
    /// The normal used for the corner (renderer space): the vertex normal on smooth faces,
    /// the face normal otherwise.
    pub normal: Vec3,
}

/// Whether a face samples a texture or shows its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FillKind {
    Texture,
    Color,
}

/// Vertex alpha of faces the light and the fog skip (see [`TriMesh::colors`]).
pub const UNLIT_ALPHA: u8 = 170;
/// [`UNLIT_ALPHA`] for colour-keyed faces.
pub const KEYED_UNLIT_ALPHA: u8 = 85;

/// Converts a POD mesh like [`build_mesh`], lit by `light(corner)`, the game's light index,
/// through the 16-bit shading tables (`light::shade`). The shader doubles the corner colour
/// `s` and draws `texel·s` up to 1 and `texel + (1 − texel)·(s − 1)` above:
/// * textured corners are grey `row / 64`, since the whitening depends on the texel;
/// * colour corners hold the table colour, halved.
pub fn build_lit_mesh(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    profile: RenderProfile,
    light: impl Fn(Corner) -> i32,
) -> TriMesh {
    use crate::light::{FACTOR_PER_ROW, table_row};
    lit_with(mesh, atlas, profile, |corner| {
        [FACTOR_PER_ROW * table_row(light(corner)); 3]
    })
}

/// Converts a POD mesh like [`build_lit_mesh`], every corner on the tinted rows of `factors`
/// (`light::tint`), one per channel: a car in a repair zone (`light::repair_tint`). With other
/// factors than plain, for the software look only, and unused so far; the 3dfx look keeps its cars
/// plain and adds the flash in the shader (`light::repair_glow`).
pub fn build_tinted_mesh(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    profile: RenderProfile,
    factors: [u32; 3],
) -> TriMesh {
    lit_with(mesh, atlas, profile, |_| factors)
}

/// The face loop of [`build_lit_mesh`] and [`build_tinted_mesh`]: `factors(corner)` gives each
/// channel's shading factor, `0x80` plain, 4 per row of the 16-bit tables.
fn lit_with(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    profile: RenderProfile,
    factors: impl Fn(Corner) -> [u32; 3],
) -> TriMesh {
    build_with(mesh, atlas, |corner, color, kind, shading| {
        let look = CornerLook::new(profile, color, kind, shading);
        look.color(profile, || factors(corner))
    })
}

/// How a corner takes the light, fixed by its face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Response {
    Lit,
    /// The constant colour: `FLAT` in both builds; `TEXTURE` too in PODX3DFX, as a decal. No
    /// vertex light, so no fog either.
    Unlit,
    /// PODMMX stipples the black flat faces.
    Stippled,
}

/// What a corner's colour is made of besides the light: the face's colour, fill and response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CornerLook {
    color: Rgba,
    kind: FillKind,
    response: Response,
}

impl CornerLook {
    fn new(profile: RenderProfile, color: Rgba, kind: FillKind, shading: &Shading) -> Self {
        let [r, g, b, _] = color;
        let unlit = match profile {
            RenderProfile::Software => *shading == Shading::Flat,
            RenderProfile::Glide => matches!(shading, Shading::Texture | Shading::Flat),
        };
        let stippled =
            profile == RenderProfile::Software && *shading == Shading::Flat && [r, g, b] == [0; 3];
        let response = match (stippled, unlit) {
            (true, _) => Response::Stippled,
            (false, true) => Response::Unlit,
            (false, false) => Response::Lit,
        };
        Self {
            color,
            kind,
            response,
        }
    }

    /// The vertex colour on `factors()`, each channel's shading factor; unlit corners stay plain.
    fn color(self, profile: RenderProfile, factors: impl FnOnce() -> [u32; 3]) -> Rgba {
        use crate::light::{FACTOR_PER_ROW, PLAIN_FACTOR};
        let [r, g, b, flag] = self.color;
        let (flag, factors) = match (self.response, flag) {
            (Response::Stippled, _) => return [0, 0, 0, STIPPLE_ALPHA],
            (Response::Lit, _) => (flag, factors()),
            (Response::Unlit, 0) => (KEYED_UNLIT_ALPHA, [PLAIN_FACTOR; 3]),
            (Response::Unlit, _) => (UNLIT_ALPHA, [PLAIN_FACTOR; 3]),
        };
        let halve = |c: u32| c.div_ceil(2) as u8;
        match self.kind {
            FillKind::Texture => {
                // `row / 64` per channel, rounded: the shader doubles it.
                let [r, g, b] = factors.map(|f| ((255 * f + PLAIN_FACTOR) / 256) as u8);
                [r, g, b, flag]
            }
            FillKind::Color => {
                let shaded = match profile {
                    RenderProfile::Software => crate::light::tint([r, g, b], factors),
                    RenderProfile::Glide => {
                        let mut out = [0; 3];
                        for ((o, c), f) in out.iter_mut().zip([r, g, b]).zip(factors) {
                            *o = crate::light::shade_glide([c; 3], f / FACTOR_PER_ROW)[0];
                        }
                        out
                    }
                };
                let [r, g, b] = shaded.map(u32::from);
                [halve(r), halve(g), halve(b), flag]
            }
        }
    }
}

/// The corners of a game object (object type 4: decorations, animated objects), whose light the
/// game computes at every draw: a highlight that follows the view ([`ObjectLight::highlight`])
/// on top of a fixed part, the light sources. Parallel to its [`TriMesh`]'s vertices.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewLit {
    profile: RenderProfile,
    looks: Vec<CornerLook>,
    fixed: Vec<i32>,
}

impl ViewLit {
    /// No corners yet, for `profile`.
    #[must_use]
    pub fn new(profile: RenderProfile) -> Self {
        Self {
            profile,
            looks: Vec::new(),
            fixed: Vec::new(),
        }
    }

    /// Appends the corners of `other`, as [`TriMesh::append`] appends its mesh.
    pub fn append(&mut self, other: &ViewLit) {
        self.looks.extend_from_slice(&other.looks);
        self.fixed.extend_from_slice(&other.fixed);
    }

    /// The vertex colours of `mesh` (the mesh these corners belong to), placed by `to_world`, for
    /// a camera looking along the unit `view`.
    #[must_use]
    pub fn colors(
        &self,
        mesh: &TriMesh,
        to_world: Mat4,
        light: ObjectLight,
        view: Vec3,
    ) -> Vec<Rgba> {
        use crate::light::{FACTOR_PER_ROW, table_row};
        let profile = self.profile;
        self.looks
            .iter()
            .zip(&self.fixed)
            .zip(&mesh.normals)
            .map(|((look, &fixed), &normal)| {
                look.color(profile, || {
                    let normal = to_world.transform_vector3(normal).normalize_or_zero();
                    [FACTOR_PER_ROW * table_row(light.highlight(normal, view) + fixed); 3]
                })
            })
            .collect()
    }
}

/// Converts a game object like [`build_lit_mesh`], placed by `to_world`, with its corners for
/// [`ViewLit::colors`]: `fixed(corner)` is the light that does not follow the view. The mesh's
/// own colours take the light without a view (`ObjectLight::index`), as the viewers show it.
pub fn build_view_lit_mesh(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    profile: RenderProfile,
    light: ObjectLight,
    to_world: Mat4,
    fixed: impl Fn(Corner) -> i32,
) -> (TriMesh, ViewLit) {
    use crate::light::{FACTOR_PER_ROW, table_row};
    let mut lit = ViewLit::new(profile);
    let tri = build_with(mesh, atlas, |corner, color, kind, shading| {
        let look = CornerLook::new(profile, color, kind, shading);
        let corner_fixed = fixed(corner);
        lit.looks.push(look);
        lit.fixed.push(corner_fixed);
        look.color(profile, || {
            let normal = to_world
                .transform_vector3(corner.normal)
                .normalize_or_zero();
            [FACTOR_PER_ROW * table_row(light.index(normal) + corner_fixed); 3]
        })
    });
    (tri, lit)
}

/// Converts the mirror faces of a sector for the 3dfx blend: the corner colour is its light
/// (`light::mirror_light`), from which the shader takes the grey it adds to the halved texel.
pub fn build_mirror_mesh(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    light: impl Fn(Corner) -> i32,
) -> TriMesh {
    build_with(mesh, atlas, |corner, [.., flag], _, _| {
        let light = crate::light::mirror_light(light(corner));
        [light, light, light, flag]
    })
}

/// Vertex alpha of the black flat faces PODMMX stipples.
pub const STIPPLE_ALPHA: u8 = 42;

/// Converts a car's shadow polygons as PODMMX draws them. The loader zeroes their colour word,
/// whatever the file says, and marks them unlit. So flat faces are stippled, [`STIPPLE_ALPHA`], and
/// Gouraud ones are black. The 3dfx build ignores all of this and darkens.
pub fn build_shadow_mesh(mesh: &Mesh, atlas: &TextureAtlas) -> TriMesh {
    build_with(mesh, atlas, |_, _, _, shading| {
        let alpha = if *shading == Shading::Flat {
            STIPPLE_ALPHA
        } else {
            u8::MAX
        };
        [0, 0, 0, alpha]
    })
}

/// The face loop shared by [`build_mesh`] and [`lit_with`]; `color_of` gives a corner's
/// vertex colour from the face colour (alpha = colour-key flag).
fn build_with(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    mut color_of: impl FnMut(Corner, Rgba, FillKind, &Shading) -> Rgba,
) -> TriMesh {
    const WHITE: Rgba = [255, 255, 255, 255];
    let mut out = TriMesh::default();
    for face in mesh.faces.iter().filter(|f| f.property.is_visible()) {
        let corners = face.indices.as_slice();
        let face_normal = coords::to_render(face.normal).normalize_or_zero();
        let smooth = face.shading.is_smooth();

        let (texture, mut color, kind) = match face.fill {
            // A page index outside the chapter falls back to the face colour slot (white).
            FaceFill::Texture { page, uv } => (Some((page as usize, uv)), WHITE, FillKind::Texture),
            FaceFill::Color(raw) => (None, color::face_color(raw), FillKind::Color),
        };
        if face.property.is_transparent() {
            color[3] = 0;
        }
        let base = corners
            .iter()
            .enumerate()
            .map(|(k, &vi)| {
                let vi = vi as usize; // validated by the parser
                let normal = if smooth {
                    mesh.vertex_normals
                        .get(vi)
                        .map_or(face_normal, |n| coords::to_render(*n).normalize_or_zero())
                } else {
                    face_normal
                };
                let uv = texture
                    .and_then(|(page, uv)| atlas.uv(page, uv[k]))
                    .unwrap_or_else(|| atlas.white_uv());
                let position = coords::to_render(mesh.vertices[vi]);
                let corner = Corner {
                    vertex: vi,
                    position,
                    normal,
                };
                out.push_vertex(
                    position,
                    normal,
                    uv,
                    color_of(corner, color, kind, &face.shading),
                )
            })
            .collect::<Vec<_>>();

        // Quads are split as a fan (0,1,2) + (0,2,3). Each triangle is then oriented by the
        // stored face normal instead of trusting a winding convention: the renderer culls
        // clockwise triangles, and the files do not document their order.
        for tri in [[0, 1, 2], [0, 2, 3]].into_iter().take(corners.len() - 2) {
            let [a, b, c] = tri.map(|k| base[k]);
            let [pa, pb, pc] = [a, b, c].map(|i| out.positions[i as usize]);
            let facing = (pb - pa).cross(pc - pa).dot(face_normal);
            if facing < 0.0 {
                out.indices.extend([a, c, b]);
            } else {
                out.indices.extend([a, b, c]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_formats::common::{Face, FaceIndices, FaceProperty, Shading};
    use open_pod_math::{Fixed, FixedVec3};

    fn v(x: f32, y: f32, z: f32) -> FixedVec3 {
        FixedVec3::new(Fixed::from_f32(x), Fixed::from_f32(y), Fixed::from_f32(z))
    }

    fn face(indices: FaceIndices, normal: FixedVec3, shading: Shading, fill: FaceFill) -> Face {
        Face {
            material: None,
            indices,
            normal,
            shading,
            fill,
            unknown: [0; 4],
            mirror: None,
            property: FaceProperty(1),
        }
    }

    fn square(normal_z: f32, order: [u32; 4]) -> Mesh {
        Mesh {
            vertices: vec![v(0., 0., 0.), v(1., 0., 0.), v(1., 1., 0.), v(0., 1., 0.)],
            faces: vec![face(
                FaceIndices::Quad(order),
                v(0., 0., normal_z),
                Shading::Flat,
                FaceFill::Color(0xFF_0000),
            )],
            vertex_normals: vec![v(0., 0., 1.); 4],
            radius: Fixed::ONE,
        }
    }

    fn winding_normals(mesh: &TriMesh) -> Vec<Vec3> {
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
                (b - a).cross(c - a).normalize()
            })
            .collect()
    }

    #[test]
    fn quad_becomes_two_triangles_facing_the_stored_normal() {
        let atlas = TextureAtlas::from_chapter(None);
        for (normal_z, order) in [
            (1.0, [0, 1, 2, 3]),
            (1.0, [3, 2, 1, 0]),
            (-1.0, [0, 1, 2, 3]),
        ] {
            let tri = build_mesh(&square(normal_z, order), &atlas);
            assert_eq!(tri.triangle_count(), 2);
            assert_eq!(tri.vertex_count(), 4);
            let expected = coords::from_pod_f32([0.0, 0.0, normal_z]);
            for n in winding_normals(&tri) {
                assert!(n.abs_diff_eq(expected, 1e-6), "{n} vs {expected}");
            }
        }
    }

    #[test]
    fn faces_without_the_visible_bit_are_skipped() {
        // ALDERON sector 36: grey collision walls with property 0x60 (bit 0 clear).
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        let mut hidden = mesh.faces[0].clone();
        hidden.property = FaceProperty(0x60);
        mesh.faces.push(hidden);
        assert_eq!(build_mesh(&mesh, &atlas).triangle_count(), 2);
    }

    #[test]
    fn colored_faces_use_vertex_colours_and_white_texel() {
        let atlas = TextureAtlas::from_chapter(None);
        let tri = build_mesh(&square(1.0, [0, 1, 2, 3]), &atlas);
        assert!(tri.colors.iter().all(|c| *c == [255, 0, 0, 255]));
        assert!(tri.uvs.iter().all(|uv| *uv == atlas.white_uv()));
    }

    #[test]
    fn light_scales_colours_and_keyed_faces_are_flagged() {
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Gouraud;
        mesh.faces[0].property = FaceProperty(0x101);
        let tri = build_lit_mesh(&mesh, &atlas, RenderProfile::Software, |c| {
            if c.vertex == 0 { 0x1000 } else { 0x7FFF }
        });
        // Colour faces: the table colour, halved for the shader. Row 16 halves red; row 63
        // whitens it (255, 247, 247).
        assert_eq!(tri.colors[0], [64, 0, 0, 0]);
        assert_eq!(tri.colors[1], [128, 124, 124, 0]);
    }

    #[test]
    fn textured_corners_carry_the_row_as_grey() {
        // Row / 64: the shader doubles it, so 32 (light 0x2000) is the plain texel.
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::TexturedGouraud;
        mesh.faces[0].fill = FaceFill::Texture {
            page: 0,
            uv: [[0, 0]; 4],
        };
        let tri = build_lit_mesh(&mesh, &atlas, RenderProfile::Software, |_| 0x2000);
        assert_eq!(tri.colors[0], [128, 128, 128, 255]);
    }

    #[test]
    fn glide_adds_grey_to_colour_faces() {
        // Row 63: (255, 0, 0) + 124 grey, saturated, halved for the shader.
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Gouraud;
        let tri = build_lit_mesh(&mesh, &atlas, RenderProfile::Glide, |_| 0x7FFF);
        assert_eq!(tri.colors[0], [128, 62, 62, 255]);
    }

    #[test]
    fn podmmx_clears_the_colour_of_shadow_faces() {
        // The loader zeroes the colour word, so any flat face is stippled (FRAZER's
        // 0x100800 in the reference recording).
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Flat;
        mesh.faces[0].fill = FaceFill::Color(0x10_08_00);
        let tri = build_shadow_mesh(&mesh, &atlas);
        assert_eq!(tri.colors[0], [0, 0, 0, STIPPLE_ALPHA]);

        // A Gouraud face has no stipple, and its colour is gone as well.
        mesh.faces[0].shading = Shading::Gouraud;
        let tri = build_shadow_mesh(&mesh, &atlas);
        assert_eq!(tri.colors[0], [0, 0, 0, 255]);
    }

    #[test]
    fn flat_faces_are_unlit_and_unfogged_in_both_profiles() {
        // The constant face colour: `guColorCombineFunction(1)` in PODX3DFX, the stored colour
        // word in PODMMX.
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Flat;
        for profile in [RenderProfile::Software, RenderProfile::Glide] {
            let tri = build_lit_mesh(&mesh, &atlas, profile, |_| 0x7FFF);
            assert_eq!(tri.colors[0], [128, 0, 0, UNLIT_ALPHA]);
        }

        mesh.faces[0].property = FaceProperty(0x101);
        let tri = build_lit_mesh(&mesh, &atlas, RenderProfile::Glide, |_| 0x7FFF);
        assert_eq!(tri.colors[0], [128, 0, 0, KEYED_UNLIT_ALPHA]);
    }

    #[test]
    fn only_podmmx_stipples_black_flat_faces() {
        // Colour 0 goes to the checkerboard filler.
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Flat;
        mesh.faces[0].fill = FaceFill::Color(0);
        let mmx = build_lit_mesh(&mesh, &atlas, RenderProfile::Software, |_| 0x2000);
        assert_eq!(mmx.colors[0], [0, 0, 0, STIPPLE_ALPHA]);
        let glide = build_lit_mesh(&mesh, &atlas, RenderProfile::Glide, |_| 0x2000);
        assert_eq!(glide.colors[0], [0, 0, 0, UNLIT_ALPHA]);

        // A black Gouraud face is lit and solid.
        mesh.faces[0].shading = Shading::Gouraud;
        let lit = build_lit_mesh(&mesh, &atlas, RenderProfile::Software, |_| 0x2000);
        assert_eq!(lit.colors[0][3], 255);
    }

    #[test]
    fn glide_draws_texture_faces_unlit() {
        // `TEXTURE` without Gouraud is a decal in PODX3DFX (`guColorCombineFunction(4)`).
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Texture;
        mesh.faces[0].fill = FaceFill::Texture {
            page: 0,
            uv: [[0, 0]; 4],
        };
        let tri = build_lit_mesh(&mesh, &atlas, RenderProfile::Glide, |_| 0x1000);
        assert_eq!(tri.colors[0], [128, 128, 128, UNLIT_ALPHA]);
    }

    #[test]
    fn append_transforms_and_reindexes() {
        let atlas = TextureAtlas::from_chapter(None);
        let one = build_mesh(&square(1.0, [0, 1, 2, 3]), &atlas);
        let mut both = one.clone();
        both.append(
            &one,
            Mat4::from_rotation_x(std::f32::consts::PI) * Mat4::from_translation(Vec3::X),
        );
        assert_eq!(both.vertex_count(), 8);
        assert_eq!(
            &both.indices[6..],
            &one.indices.iter().map(|i| i + 4).collect::<Vec<_>>()[..]
        );
        assert!(both.positions[4].abs_diff_eq(Vec3::X, 1e-6));
        assert!(both.normals[4].abs_diff_eq(-one.normals[0], 1e-6));
    }

    #[test]
    fn ray_hits_a_square_in_front_only() {
        let atlas = TextureAtlas::from_chapter(None);
        // The square spans renderer x 0..1, z −1..0 at y = 0.
        let tri = build_mesh(&square(1.0, [0, 1, 2, 3]), &atlas);
        let above = Vec3::new(0.5, 1.0, -0.5);
        assert!(tri.ray_hits(above, Vec3::NEG_Y));
        assert!(!tri.ray_hits(above, Vec3::Y));
        assert!(!tri.ray_hits(Vec3::new(3.0, 1.0, -0.5), Vec3::NEG_Y));
    }

    #[test]
    fn split_keeps_triangles_whole() {
        let atlas = TextureAtlas::from_chapter(None);
        let mut mesh = TriMesh::default();
        let quad = build_mesh(&square(1.0, [0, 1, 2, 3]), &atlas);
        for k in 0..5 {
            mesh.append(&quad, Mat4::from_translation(Vec3::X * k as f32));
        }
        let pieces = mesh.split(9);
        assert_eq!(
            pieces.iter().map(TriMesh::triangle_count).sum::<usize>(),
            10
        );
        assert!(pieces.iter().all(|p| p.vertex_count() <= 9));
        // Two quads (8 vertices) fit into a piece, the third quad does not.
        assert_eq!(pieces.len(), 3);
        assert!(
            pieces
                .iter()
                .all(|p| p.indices.iter().all(|&i| (i as usize) < p.vertex_count()))
        );
    }

    #[test]
    fn bounds_apply_the_transform() {
        let atlas = TextureAtlas::from_chapter(None);
        let tri = build_mesh(&square(1.0, [0, 1, 2, 3]), &atlas);
        let (lo, hi) = tri.bounds(Mat4::from_translation(Vec3::Y)).unwrap();
        assert!(lo.abs_diff_eq(Vec3::new(0.0, 1.0, -1.0), 1e-6));
        assert!(hi.abs_diff_eq(Vec3::new(1.0, 1.0, 0.0), 1e-6));
        assert_eq!(TriMesh::default().bounds(Mat4::IDENTITY), None);
    }

    /// A Gouraud copy of [`square`], lit by the light.
    fn lit_square() -> Mesh {
        let mut mesh = square(1.0, [0, 1, 2, 3]);
        mesh.faces[0].shading = Shading::Gouraud;
        mesh
    }

    /// An object's corners follow the view: looking down on a floor under a light from above
    /// mirrors the light into the eye, looking along it does not.
    #[test]
    fn an_objects_light_follows_the_view() {
        const FIXED: i32 = 1000;
        let atlas = TextureAtlas::from_chapter(None);
        let light = crate::light::ObjectLight::typical();
        let mesh = lit_square();
        for profile in [RenderProfile::Software, RenderProfile::Glide] {
            let (tri, lit) =
                build_view_lit_mesh(&mesh, &atlas, profile, light, Mat4::IDENTITY, |_| FIXED);
            let colors = [Vec3::NEG_Y, Vec3::X].map(|view| {
                let expected = build_lit_mesh(&mesh, &atlas, profile, |corner| {
                    light.highlight(corner.normal, view) + FIXED
                });
                let colors = lit.colors(&tri, Mat4::IDENTITY, light, view);
                assert_eq!(colors, expected.colors, "{profile:?}");
                colors
            });
            assert_ne!(colors[0], colors[1], "{profile:?}");
        }
    }

    /// Each piece of a split mesh names its vertices' sources, so colours follow them.
    #[test]
    fn a_split_names_its_sources() {
        let atlas = TextureAtlas::from_chapter(None);
        let mut tri = build_mesh(&square(1.0, [0, 1, 2, 3]), &atlas);
        let other = build_mesh(&square(-1.0, [0, 1, 2, 3]), &atlas);
        tri.append(&other, Mat4::from_translation(Vec3::X));
        let pieces = tri.split_with_sources(4);
        assert_eq!(pieces.len(), 2);
        for (piece, sources) in &pieces {
            assert_eq!(piece.vertex_count(), sources.len());
            for (k, &source) in sources.iter().enumerate() {
                assert_eq!(piece.positions[k], tri.positions[source]);
            }
        }
    }
}
