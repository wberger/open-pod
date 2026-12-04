// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;
use open_pod_pbdf::Reader;

use crate::common::TextureChapter;
use crate::{AssetVariant, Result};

/// Fog and background switches (main-section item 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct World {
    /// Distance where fog starts.
    pub fog_distance: Fixed,
    /// Fog rate.
    pub fog_intensity: Fixed,
    /// Mist height (use not traced).
    pub mist_z: Fixed,
    /// Mist intensity (use not traced).
    pub mist_intensity: i32,
    /// Background panorama switch.
    pub background_on: i32,
    /// Background colour (stored as one byte).
    pub background_color: i32,
}

impl World {
    pub(super) fn parse(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            fog_distance: r.fixed()?,
            fog_intensity: r.fixed()?,
            mist_z: r.fixed()?,
            mist_intensity: r.i32()?,
            background_on: r.i32()?,
            background_color: r.i32()?,
        })
    }
}

/// The background panorama (main-section item 12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Background {
    /// Name of the texture chapter.
    pub texture_name: String,
    /// The panorama: one 256-texel page, stored sideways.
    pub textures: TextureChapter,
    /// Lower edge of the band, as the tangent of the elevation in 16.16.
    pub start: i32,
    /// Upper edge of the band, likewise.
    pub end: i32,
}

impl Background {
    pub(super) fn parse(r: &mut Reader<'_>, variant: AssetVariant) -> Result<Self> {
        Ok(Self {
            texture_name: r.pstring()?,
            textures: TextureChapter::parse(r, variant, 256)?,
            start: r.i32()?,
            end: r.i32()?,
        })
    }
}

/// Size of the BL4 lens-flare page: 128 × 128 RGB565 texels.
pub const FLARE_PAGE_SIZE: usize = 128;
const FLARE_PAGE_BYTES: usize = FLARE_PAGE_SIZE * FLARE_PAGE_SIZE * 2;

/// The sky plane (main-section item 13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sky {
    /// 0 = no sky; bit `0x10` selects the fixed mapping and enables the sun.
    pub kind: i32,
    /// Height of the sky plane.
    pub height: Fixed,
    /// Texture scale shift.
    pub zoom: i32,
    /// Distance shading slope.
    pub gouraud_intensity: i32,
    /// Distance where the shading starts.
    pub gouraud_start: i32,
    /// Texture scroll per frame.
    pub wind_speed: i32,
    /// Name of the texture chapter.
    pub texture_name: String,
    /// Sky texture (object page size of the variant).
    pub textures: TextureChapter,
    /// BL4 only: the 3dfx build's lens-flare page, 128 × 128 RGB565 texels (little-endian).
    /// PODMMX draws its flare untextured.
    pub flare: Option<Vec<u8>>,
    /// Sun colour, `0x00RRGGBB`.
    pub sun_color: u32,
}

impl Sky {
    pub(super) fn parse(r: &mut Reader<'_>, variant: AssetVariant) -> Result<Self> {
        let kind = r.i32()?;
        let height = r.fixed()?;
        let zoom = r.i32()?;
        let gouraud_intensity = r.i32()?;
        let gouraud_start = r.i32()?;
        let wind_speed = r.i32()?;
        let texture_name = r.pstring()?;
        let textures = TextureChapter::parse(r, variant, variant.object_page_size())?;
        let flare = if variant == AssetVariant::Voodoo {
            Some(r.bytes(FLARE_PAGE_BYTES)?)
        } else {
            None
        };
        let sun_color = r.u32()?;
        Ok(Self {
            kind,
            height,
            zoom,
            gouraud_intensity,
            gouraud_start,
            wind_speed,
            texture_name,
            textures,
            flare,
            sun_color,
        })
    }

    /// Returns `true` if the track has a sky plane.
    pub fn is_enabled(&self) -> bool {
        self.kind != 0
    }

    /// Bit `0x10`: the texture is centred above the camera and the sun is shown.
    pub fn has_sun(&self) -> bool {
        self.kind & 0x10 != 0
    }
}
