// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::FixedVec3;
use open_pod_pbdf::Reader;

use crate::common::{Mesh, MeshFlags, TextureChapter};
use crate::{AssetVariant, FormatError, Result};

/// One track sector: a piece of the road and its surroundings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sector {
    /// The geometry. Its faces index the route's texture chapter.
    pub mesh: Mesh,
    /// Baked light per vertex. The renderer uses `light << 7` as the vertex light index instead of
    /// computing light.
    pub vertex_light: Vec<u8>,
    /// Lower corner of the bounding box.
    pub bbox_min: FixedVec3,
    /// Upper corner of the bounding box.
    pub bbox_max: FixedVec3,
}

/// The route (`.rte`): the texture chapter of the track geometry and its sectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// Source file name, e.g. `alderon.rte`.
    pub name: String,
    /// Name of the texture chapter.
    pub texture_name: String,
    /// Textures of all sectors. Pages are 256 texels wide in both variants.
    pub textures: TextureChapter,
    /// The sectors, in file order (the index is the sector number used everywhere else).
    pub sectors: Vec<Sector>,
}

impl Route {
    /// Parses the route part, starting at its file name.
    pub(super) fn parse(r: &mut Reader<'_>, variant: AssetVariant) -> Result<Self> {
        let name = r.pstring()?;
        if variant == AssetVariant::Voodoo {
            // `.voo`: per-face LOD table of the 3dfx builds (BL4 differences).
            r.skip(16 * 4)?;
        }
        let texture_name = r.pstring()?;
        let textures = TextureChapter::parse(r, variant, 256)?;
        let flags = MeshFlags {
            has_material: r.i32()? != 0,
            has_mirror: variant == AssetVariant::Voodoo,
        };
        let count = r.count(4)?;
        let sectors = (0..count)
            .map(|_| {
                let mesh = Mesh::parse(r, flags)?;
                let vertex_light = r.bytes(mesh.vertices.len())?;
                let bbox_min = r.vec3()?;
                let bbox_max = r.vec3()?;
                Ok(Sector {
                    mesh,
                    vertex_light,
                    bbox_min,
                    bbox_max,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if sectors.is_empty() {
            return Err(FormatError::invalid("route sector count", 0));
        }
        Ok(Self {
            name,
            texture_name,
            textures,
            sectors,
        })
    }
}
