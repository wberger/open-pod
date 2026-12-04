// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

use crate::Result;

/// A repair zone (`.zrp`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepairZone {
    /// Corners of the zone's floor quad.
    pub corners: [FixedVec3; 4],
    /// Reference point.
    pub origin: FixedVec3,
    /// Height of the zone.
    pub height: Fixed,
    /// Size value.
    pub size: Fixed,
}

impl RepairZone {
    /// Parses the repair-zone list after its file name; returns the zones and the repair time.
    pub(super) fn parse_list(r: &mut Reader<'_>) -> Result<(Vec<Self>, Fixed)> {
        let n = r.count(5 * 12 + 8)?;
        let zones = (0..n)
            .map(|_| {
                Ok(Self {
                    corners: [r.vec3()?, r.vec3()?, r.vec3()?, r.vec3()?],
                    origin: r.vec3()?,
                    height: r.fixed()?,
                    size: r.fixed()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((zones, r.fixed()?))
    }
}
