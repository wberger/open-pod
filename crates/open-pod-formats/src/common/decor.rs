// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

use crate::common::{Mesh, MeshFlags, Prism};
use crate::{Parse, ParseContext, Result};

/// Collision sphere of a decor object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contact {
    /// Sphere radius.
    pub radius: Fixed,
    /// Local centre.
    pub center: FixedVec3,
    /// Mass of the contact point.
    pub mass: i32,
}

/// A decor object (`.dec`): mesh plus simple physical properties.
///
/// Used for track decorations and for the two low-detail car models.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decor {
    /// The mesh.
    pub mesh: Mesh,
    /// Bounding box.
    pub prism: Prism,
    /// Total mass.
    pub mass: i32,
    /// Diagonal of the inertia matrix.
    pub inertia: FixedVec3,
    /// Hit points ("Points de vie").
    pub resistance: i32,
    /// Viscous friction coefficient.
    pub friction: i32,
    /// Collision spheres.
    pub contacts: Vec<Contact>,
}

impl Parse for Decor {
    fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self> {
        let has_material = r.i32()? != 0;
        let mesh = Mesh::parse(
            r,
            MeshFlags {
                has_material,
                has_mirror: false,
            },
        )?;
        let prism = Prism::parse(r, ctx)?;
        let mass = r.i32()?;
        let inertia = r.vec3()?;
        let resistance = r.i32()?;
        let friction = r.i32()?;
        let count = r.count(0x40)?;
        let contacts = (0..count)
            .map(|_| {
                let radius = r.fixed()?;
                let center = r.vec3()?;
                r.skip(12)?;
                let mass = r.i32()?;
                r.skip(32)?;
                Ok(Contact {
                    radius,
                    center,
                    mass,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            mesh,
            prism,
            mass,
            inertia,
            resistance,
            friction,
            contacts,
        })
    }
}
