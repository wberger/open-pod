// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_pbdf::Reader;

use crate::common::{Decor, Mesh, MeshFlags, Prism, Shading, TextureChapter};
use crate::{Edition, Parse, ParseContext, Result};

/// Chassis pieces in file order within one damage state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChassisPiece {
    /// Rear right.
    RearRight = 0,
    /// Rear left.
    RearLeft = 1,
    /// Side right.
    SideRight = 2,
    /// Side left.
    SideLeft = 3,
    /// Front right.
    FrontRight = 4,
    /// Front left.
    FrontLeft = 5,
}

impl ChassisPiece {
    /// All pieces in file order.
    pub const ALL: [Self; 6] = [
        Self::RearRight,
        Self::RearLeft,
        Self::SideRight,
        Self::SideLeft,
        Self::FrontRight,
        Self::FrontLeft,
    ];
}

/// Visual damage level of the chassis pieces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DamageState {
    /// Intact.
    #[default]
    Intact = 0,
    /// Dented.
    Damaged = 1,
    /// Wrecked.
    Wrecked = 2,
}

impl DamageState {
    /// All states, mildest first.
    pub const ALL: [Self; 3] = [Self::Intact, Self::Damaged, Self::Wrecked];
}

/// A mesh with its bounding box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPart {
    /// Geometry.
    pub mesh: Mesh,
    /// Bounding box.
    pub prism: Prism,
}

impl ModelPart {
    fn parse(r: &mut Reader<'_>, ctx: ParseContext, flags: MeshFlags) -> Result<Self> {
        Ok(Self {
            mesh: Mesh::parse(r, flags)?,
            prism: Prism::parse(r, ctx)?,
        })
    }
}

/// The full-detail car models (`.v3d`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarModels {
    /// Name of the texture chapter.
    pub texture_name: String,
    /// The texture chapter; `None` when the car is untextured (`GOURAUD`).
    pub textures: Option<TextureChapter>,
    /// Chassis pieces per damage state, indexed by [`DamageState`] and [`ChassisPiece`].
    pub chassis: [[ModelPart; 6]; 3],
    /// Wheels in part order (FR, RR, FL, RL). Meshes are local to the wheel centre.
    pub wheels: [ModelPart; 4],
    /// Shadow polygons: rear and front, for damage states 0 and 2.
    pub shadows: [Mesh; 4],
}

impl CarModels {
    /// The chassis piece for a damage state.
    pub fn chassis_piece(&self, state: DamageState, piece: ChassisPiece) -> &ModelPart {
        &self.chassis[state as usize][piece as usize]
    }

    /// Makes every shadow face flat, correcting the data: JAERO's shadow faces and one of
    /// BAKAR's are Gouraud, apparently by mistake, so PODMMX draws them solid black where every
    /// other car's are stippled.
    pub fn flatten_shadows(&mut self) {
        let faces = self.shadows.iter_mut().flat_map(|mesh| &mut mesh.faces);
        for face in faces {
            face.shading = Shading::Flat;
        }
    }
}

impl Parse for CarModels {
    fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self> {
        let texture_name = r.pstring()?;
        let textures = if texture_name.eq_ignore_ascii_case("GOURAUD") {
            None
        } else {
            Some(TextureChapter::parse(
                r,
                ctx.variant,
                ctx.variant.object_page_size(),
            )?)
        };
        let flags = MeshFlags {
            has_material: r.i32()? != 0,
            has_mirror: false,
        };
        let mut parts = Vec::with_capacity(22);
        for _ in 0..22 {
            parts.push(ModelPart::parse(r, ctx, flags)?);
        }
        let shadows = match ctx.edition {
            // One shadow for every state: it stands in the front slots, intact and wrecked.
            Edition::Oem => {
                let shadow = Mesh::parse(r, flags)?;
                [shadow.clone(), Mesh::default(), shadow, Mesh::default()]
            }
            Edition::Retail => [
                Mesh::parse(r, flags)?,
                Mesh::parse(r, flags)?,
                Mesh::parse(r, flags)?,
                Mesh::parse(r, flags)?,
            ],
        };
        let mut parts = parts.into_iter();
        let mut next = || parts.next().expect("22 parts were parsed");
        let chassis = std::array::from_fn(|_| std::array::from_fn(|_| next()));
        let wheels = std::array::from_fn(|_| next());
        Ok(Self {
            texture_name,
            textures,
            chassis,
            wheels,
            shadows,
        })
    }
}

/// A simplified model used for distant cars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarLod {
    /// Source file name.
    pub name: String,
    /// Model and physical data.
    pub decor: Decor,
}

impl Parse for CarLod {
    fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self> {
        Ok(Self {
            name: r.pstring()?,
            decor: Decor::parse(r, ctx)?,
        })
    }
}
