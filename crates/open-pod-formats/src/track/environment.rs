// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{FixedMat3, FixedVec3};
use open_pod_pbdf::Reader;

use super::skip;
use crate::common::{Decor, TextureChapter};
use crate::{AssetVariant, FormatError, Parse, ParseContext, Result};

/// A decoration model with its own textures (`.env` descriptor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecorDescriptor {
    /// Source file name, e.g. `arbre.dec`.
    pub file: String,
    /// Name of the texture chapter.
    pub texture_name: String,
    /// Textures of the model (object page size of the variant).
    pub textures: TextureChapter,
    /// Model and physical properties.
    pub decor: Decor,
}

/// One placed decoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecorPlacement {
    /// Index into [`Environment::descriptors`].
    pub descriptor: usize,
    /// Position of the model origin.
    pub position: FixedVec3,
    /// Orientation: the rows are the model's axes in track space (the game composes the object
    /// matrix this way), so `world = position + Σ local[i] · rows[i]`.
    pub rotation: FixedMat3,
}

/// Decorations of a track (`.env`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Environment {
    /// Source file name.
    pub name: String,
    /// The distinct decoration models.
    pub descriptors: Vec<DecorDescriptor>,
    /// Placements per list: list 0 is global, list `1 + s` belongs to sector `s`.
    pub placements: Vec<Vec<DecorPlacement>>,
}

impl Environment {
    /// Parses the environment after its file name; `sectors` is the route's sector count.
    pub(super) fn parse(
        r: &mut Reader<'_>,
        name: String,
        sectors: usize,
        variant: AssetVariant,
    ) -> Result<Self> {
        let ctx = ParseContext::new(variant);
        skip::event_list(r)?;
        let count = r.count(4)?;
        let descriptors = (0..count)
            .map(|_| {
                Ok(DecorDescriptor {
                    file: r.pstring()?,
                    texture_name: r.pstring()?,
                    textures: TextureChapter::parse(r, variant, variant.object_page_size())?,
                    decor: Decor::parse(r, ctx)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let placements = (0..=sectors)
            .map(|_| {
                let n = r.count(4)?;
                (0..n)
                    .map(|_| parse_placement(r, descriptors.len()))
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            name,
            descriptors,
            placements,
        })
    }

    /// All placements, global ones first.
    pub fn all_placements(&self) -> impl Iterator<Item = &DecorPlacement> {
        self.placements.iter().flatten()
    }
}

fn parse_placement(r: &mut Reader<'_>, descriptor_count: usize) -> Result<DecorPlacement> {
    let raw = r.i32()?;
    let descriptor = usize::try_from(raw)
        .ok()
        .filter(|&d| d < descriptor_count)
        .ok_or_else(|| FormatError::invalid("decoration descriptor", raw))?;
    // Event references {int32 index, unused}: they switch the decoration on and off.
    let events = r.count(8)?;
    r.skip(events * 8)?;
    Ok(DecorPlacement {
        descriptor,
        position: r.vec3()?,
        rotation: r.mat3()?,
    })
}
