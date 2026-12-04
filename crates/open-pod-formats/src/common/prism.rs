// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

use crate::{Parse, ParseContext, Result};

/// Bounding box of an object part (28 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prism {
    /// Half extents along X, Y and Z.
    pub extent: FixedVec3,
    /// `hypot(extent.x, extent.y)`.
    pub length: Fixed,
    /// Box centre in object space.
    pub center: FixedVec3,
}

impl Parse for Prism {
    fn parse(r: &mut Reader<'_>, _ctx: ParseContext) -> Result<Self> {
        Ok(Self {
            extent: r.vec3()?,
            length: r.fixed()?,
            center: r.vec3()?,
        })
    }
}
