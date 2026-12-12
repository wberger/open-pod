// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

use crate::{FormatError, Result};

/// Per-mesh switches that change the face layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshFlags {
    /// Every face starts with a material name (`pstring`).
    pub has_material: bool,
    /// Faces with a non-zero normal carry an extra `mirror` dword (BL4 track sectors only).
    pub has_mirror: bool,
}

/// The vertex indices of a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceIndices {
    /// Triangle.
    Tri([u32; 3]),
    /// Quadrilateral (corners in order).
    Quad([u32; 4]),
}

impl FaceIndices {
    /// The corner indices as a slice.
    pub fn as_slice(&self) -> &[u32] {
        match self {
            Self::Tri(i) => i,
            Self::Quad(i) => i,
        }
    }
}

/// Lighting model named by the face's effect string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shading {
    /// `FLAT`: one colour, face normal.
    Flat,
    /// `GOURAUD`: one colour, smooth vertex normals.
    Gouraud,
    /// `TEXTURE`: textured, face normal.
    Texture,
    /// `TEXGOU`: textured and Gouraud shaded.
    TexturedGouraud,
    /// Any other effect name; the game treats it as textured.
    Other(String),
}

impl Shading {
    fn from_name(name: String) -> Self {
        match name.as_str() {
            "FLAT" => Self::Flat,
            "GOURAUD" => Self::Gouraud,
            "TEXTURE" => Self::Texture,
            "TEXGOU" => Self::TexturedGouraud,
            _ => Self::Other(name),
        }
    }

    /// Returns `true` if the face uses a texture page.
    pub fn is_textured(&self) -> bool {
        !matches!(self, Self::Flat | Self::Gouraud)
    }

    /// Returns `true` if vertex normals should be interpolated.
    pub fn is_smooth(&self) -> bool {
        matches!(self, Self::Gouraud | Self::TexturedGouraud)
    }
}

/// What fills a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceFill {
    /// Solid colour, raw `u32` as stored (see `open-pod-mesh` for the decoding).
    Color(u32),
    /// Texture page and per-corner texel coordinates (`[u, v]`, page space).
    Texture {
        /// Page index in the texture chapter.
        page: u32,
        /// Texel coordinates per corner; the fourth is unused for triangles.
        uv: [[u32; 2]; 4],
    },
}

/// The `property` dword of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FaceProperty(pub u32);

impl FaceProperty {
    /// The face is drawn; the face routines skip it otherwise. Hidden faces still collide, e.g.
    /// ALDERON's grey walls (`0x60`).
    pub const fn is_visible(self) -> bool {
        self.0 & 0x01 != 0
    }

    /// Wheels can stand on the face.
    pub const fn is_road(self) -> bool {
        self.0 & 0x08 != 0
    }

    /// The face collides with car parts.
    pub const fn is_wall(self) -> bool {
        self.0 & 0x20 != 0
    }

    /// Black texels are keyed out (colour key on in the 3dfx polygon routine).
    pub const fn is_transparent(self) -> bool {
        self.0 & 0x100 != 0
    }

    /// Surface type index into the terrain table (0 road … 6 ice).
    pub const fn terrain(self) -> u8 {
        (self.0 >> 16) as u8
    }
}

/// One polygon of a mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    /// 3ds material name, if the mesh stores them.
    pub material: Option<String>,
    /// Corner vertex indices.
    pub indices: FaceIndices,
    /// Face normal.
    pub normal: FixedVec3,
    /// Lighting model.
    pub shading: Shading,
    /// Colour or texture.
    pub fill: FaceFill,
    /// Unused dwords kept for faithful re-encoding.
    pub unknown: [i32; 4],
    /// Mirror group: 0 for none, else a 1-based plane id (BL4 track sectors only).
    pub mirror: Option<i32>,
    /// Flags and terrain type.
    pub property: FaceProperty,
}

impl Face {
    /// Returns `true` if the face belongs to a mirror group.
    pub fn is_mirror(&self) -> bool {
        self.mirror.is_some_and(|group| group != 0)
    }
}

/// A polygon mesh, the "Object" of the game files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mesh {
    /// Vertex positions.
    pub vertices: Vec<FixedVec3>,
    /// Faces.
    pub faces: Vec<Face>,
    /// Smooth vertex normals (one per vertex).
    pub vertex_normals: Vec<FixedVec3>,
    /// Bounding radius.
    pub radius: Fixed,
}

impl Mesh {
    /// Parses a mesh.
    pub fn parse(r: &mut Reader<'_>, flags: MeshFlags) -> Result<Self> {
        let vertex_count = r.count(12)?;
        let vertices = (0..vertex_count)
            .map(|_| r.vec3())
            .collect::<Result<Vec<_>, _>>()?;
        let face_count = r.count(4)?;
        // Triangle and quad counts are redundant with the per-face index counts.
        let _tri_count = r.i32()?;
        let _quad_count = r.i32()?;
        let faces = (0..face_count)
            .map(|_| parse_face(r, flags, vertex_count))
            .collect::<Result<Vec<_>>>()?;
        let vertex_normals = (0..vertex_count)
            .map(|_| r.vec3())
            .collect::<Result<Vec<_>, _>>()?;
        let radius = r.fixed()?;
        Ok(Self {
            vertices,
            faces,
            vertex_normals,
            radius,
        })
    }

    /// Returns `true` if the mesh has no faces.
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }
}

fn parse_face(r: &mut Reader<'_>, flags: MeshFlags, vertex_count: usize) -> Result<Face> {
    let material = if flags.has_material {
        Some(r.pstring()?)
    } else {
        None
    };
    let index_count = r.i32()?;
    let raw = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
    let indices = match index_count {
        3 => FaceIndices::Tri([raw[0], raw[1], raw[2]]),
        4 => FaceIndices::Quad(raw),
        n => return Err(FormatError::invalid("face index count", n)),
    };
    if let Some(&bad) = indices
        .as_slice()
        .iter()
        .find(|&&i| i as usize >= vertex_count)
    {
        return Err(FormatError::invalid(
            "face vertex index",
            format!("{bad} with {vertex_count} vertices"),
        ));
    }
    let normal = r.vec3()?;
    let shading = Shading::from_name(r.pstring()?);
    let fill_word = r.u32()?;
    let mut uv = [[0u32; 2]; 4];
    for corner in &mut uv {
        *corner = [r.u32()?, r.u32()?];
    }
    let fill = if shading.is_textured() {
        FaceFill::Texture {
            page: fill_word,
            uv,
        }
    } else {
        FaceFill::Color(fill_word)
    };
    let mut unknown = [r.i32()?, 0, 0, 0];
    if matches!(indices, FaceIndices::Quad(_)) {
        for slot in &mut unknown[1..] {
            *slot = r.i32()?;
        }
    }
    let mirror = if flags.has_mirror && !normal.is_zero() {
        Some(r.i32()?)
    } else {
        None
    };
    let property = FaceProperty(r.u32()?);
    Ok(Face {
        material,
        indices,
        normal,
        shading,
        fill,
        unknown,
        mirror,
        property,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn parses_quad_and_triangle_faces() {
        let bytes = fixtures::mesh(true);
        let mut r = Reader::new(&bytes);
        let mesh = Mesh::parse(
            &mut r,
            MeshFlags {
                has_material: true,
                has_mirror: false,
            },
        )
        .unwrap();
        assert_eq!(r.remaining(), 0);
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.faces.len(), 2);

        let quad = &mesh.faces[0];
        assert_eq!(quad.material.as_deref(), Some("T_TEST"));
        assert_eq!(quad.indices, FaceIndices::Quad([0, 1, 2, 3]));
        assert_eq!(quad.shading, Shading::TexturedGouraud);
        assert!(matches!(quad.fill, FaceFill::Texture { page: 1, uv } if uv[2] == [63, 63]));

        let tri = &mesh.faces[1];
        assert_eq!(tri.indices, FaceIndices::Tri([0, 1, 2]));
        assert_eq!(tri.fill, FaceFill::Color(0x18_1818));
        assert!(tri.property.is_road());
    }

    #[test]
    fn rejects_out_of_range_vertex_index() {
        let mut bytes = fixtures::mesh(false);
        // First face index lives right after vertex data + 3 counts + index count.
        let at = 4 + 4 * 12 + 12 + 4;
        bytes[at] = 99;
        let err = Mesh::parse(&mut Reader::new(&bytes), MeshFlags::default()).unwrap_err();
        assert!(matches!(
            err,
            FormatError::Invalid {
                what: "face vertex index",
                ..
            }
        ));
    }

    #[test]
    fn face_property_bits() {
        let p = FaceProperty(0x0006_0029);
        assert!(p.is_road());
        assert!(p.is_wall());
        assert!(!p.is_transparent());
        assert!(FaceProperty(0x0101).is_transparent());
        assert_eq!(p.terrain(), 6);
    }
}
