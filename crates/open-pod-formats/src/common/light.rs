// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedMat3, FixedVec3};
use open_pod_pbdf::Reader;

use crate::{Parse, ParseContext, Result};

/// Beam shape of a light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKind {
    /// Cylinder beam.
    Cylinder,
    /// Point light.
    Sphere,
    /// Cone (spot) light, e.g. car headlights.
    Cone,
    /// A value not seen in the shipped data.
    Unknown(i32),
}

/// Fall-off of a light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightDiffusion {
    /// Constant.
    None,
    /// Linear fall-off.
    Linear,
    /// Quadratic fall-off.
    Square,
    /// A value not seen in the shipped data.
    Unknown(i32),
}

/// A light source (64 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Light {
    /// Beam shape.
    pub kind: LightKind,
    /// Position.
    pub position: FixedVec3,
    /// Orientation.
    pub rotation: FixedMat3,
    /// Range.
    pub radius: Fixed,
    /// Intensity.
    pub intensity: Fixed,
    /// Fall-off.
    pub diffusion: LightDiffusion,
    /// Cone angle.
    pub angle: Fixed,
}

impl Parse for Light {
    fn parse(r: &mut Reader<'_>, _ctx: ParseContext) -> Result<Self> {
        let kind = match r.i32()? {
            0 => LightKind::Cylinder,
            1 => LightKind::Sphere,
            2 => LightKind::Cone,
            other => LightKind::Unknown(other),
        };
        let position = r.vec3()?;
        let rotation = r.mat3()?;
        let radius = r.fixed()?;
        let intensity = r.fixed()?;
        let diffusion = match r.i32()? {
            0 => LightDiffusion::None,
            1 => LightDiffusion::Linear,
            2 => LightDiffusion::Square,
            other => LightDiffusion::Unknown(other),
        };
        let angle = r.fixed()?;
        Ok(Self {
            kind,
            position,
            rotation,
            radius,
            intensity,
            diffusion,
            angle,
        })
    }
}
