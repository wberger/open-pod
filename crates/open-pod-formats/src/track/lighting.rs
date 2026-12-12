// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::FixedVec3;
use open_pod_pbdf::Reader;

use crate::common::Light;
use crate::{Edition, Parse, ParseContext, Result};

/// Light levels and light sources of the track (`.lum`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackLighting {
    /// Ambient light index of objects.
    pub object_ambient: i32,
    /// Light direction; the game normalises it after loading.
    pub direction: FixedVec3,
    /// Light index of a car in a tunnel with no light source reaching it.
    pub object_tunnel: i32,
    /// Light sources of the global list; the object light code does not read it.
    pub global: Vec<Light>,
    /// Light sources per sector (sector record +0x30).
    pub sectors: Vec<Vec<Light>>,
}

/// Bytes of the object shadow level and of the palette limits.
const OBJECT_SHADOW: usize = 4;
const PALETTE_LIMITS: usize = 12;

impl TrackLighting {
    /// Parses the light part after its file name.
    pub(super) fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self> {
        let sectors = r.count(4)?;
        let object_ambient = r.i32()?;
        let direction = r.vec3()?;
        // trackLight, trackDark
        r.skip(2 * 4)?;
        let object_tunnel = r.i32()?;
        // objShadow, then u8 paletteLimits[12], which OEM files lack
        r.skip(match ctx.edition {
            Edition::Oem => OBJECT_SHADOW,
            Edition::Retail => OBJECT_SHADOW + PALETTE_LIMITS,
        })?;
        let mut lists = (0..=sectors)
            .map(|_| {
                let n = r.count(64)?;
                (0..n)
                    .map(|_| Light::parse(r, ctx))
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        let global = lists.remove(0);
        Ok(Self {
            object_ambient,
            direction,
            object_tunnel,
            global,
            sectors: lists,
        })
    }
}
