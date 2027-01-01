// SPDX-License-Identifier: GPL-3.0-or-later
//! What lies beyond the track geometry: sky plane, background panorama, sun and lens flare.
//!
//! The renderer evaluates the texture mapping per pixel. This module turns the track's parameters
//! into the constants it needs and keeps the formulas, so they can be tested. Texel coordinates
//! follow the span fillers' 8.7 convention: a 16.16 texture coordinate `t` addresses texel
//! `t >> 7`.

use glam::{Vec2, Vec3};
use open_pod_formats::common::{ColorFormat, TextureChapter};
use open_pod_formats::track::{FLARE_PAGE_SIZE, Track};
use open_pod_math::Fixed;

use crate::glide_flare::GAME_SCREEN_HEIGHT;
use crate::{Rgba, RgbaImage, TextureAtlas, color, coords, sample_trilinear};

/// Bits of a 16.16 texture coordinate below the texel.
const TEXEL_SHIFT: i32 = 7;
/// Highest the eye may be below the sky plane for it to be drawn: 2560 units.
const SKY_MAX_DEPTH: f32 = 2560.0;
/// Lowest unit-direction height of the sky, `12_000` (16.16, asin ≈ 10.5°): the strips are clipped
/// there, and the centred mapping reaches the page edge there.
pub const SKY_NEAR: f32 = Fixed::from_raw(12000).to_f32();
/// Frames per second assumed for the per-frame wind scroll *(inferred: the game adds
/// `windSpeed` once per rendered frame)*.
const WIND_FRAME_RATE: f32 = 30.0;
/// Sky light bounds of the 16-bit modes.
const SKY_BASE_LIGHT: f32 = 24_704.0;
const SKY_MIN_LIGHT: f32 = SKY_BASE_LIGHT;
const SKY_MAX_LIGHT: f32 = 28_544.0;
/// The sky filler's table row is `light >> 7`; rows `192 + k` are the sky's tinted rows, so
/// `k = (light >> 7) − 192`.
const SKY_ROW_SHIFT: u32 = 7;
const SKY_FIRST_ROW: u32 = 192;
/// Tint factor of row `k`: `128 ± 4k`, in 1/128.
const TINT_NEUTRAL: u32 = 128;
const TINT_PER_STEP: u32 = 4;
/// Glide sky: grey added (or alpha removed) per tinted step.
const GLIDE_SKY_STEP: u32 = 8;
/// Bound of the shading intensity (`gouraudIntensity`).
const SKY_MAX_INTENSITY: i32 = 7000;
/// Extended centred sky: the page rim's radius in texels, and how fast it blurs with the
/// distance beyond it (mipmap levels per doubling; `RIM` and `RIM_BLUR` in the plane shader).
const EXTENDED_RIM: f32 = 126.0;
const EXTENDED_RIM_BLUR: f32 = 2.0;
/// The panorama's height spans `8064 >> 7` = 63 texels.
const PANORAMA_HEIGHT: f32 = 63.0;
/// Panorama `u` units per half turn (one turn is `131_072`) and its offset.
const PANORAMA_HALF_TURN: f32 = 131_072.0;
const PANORAMA_U_OFFSET: f32 = 512.0;
/// Texels per column (BL3) or strip height (BL4) of the panorama page.
const PANORAMA_COLUMN: usize = 64;
/// Positions along the horizon per turn, interleaved columns per BL3 row, positions per BL4
/// strip.
const PANORAMA_LENGTH: usize = 1024;
const PANORAMA_COLUMNS: usize = 4;
const PANORAMA_STRIP: usize = 256;
/// Flare sizes in screen pixels: long rays, the core triangles' legs, and the rays' half base (3
/// when the screen is wider than 400).
const FLARE_RAY: f32 = 350.0;
const FLARE_CORE: f32 = 20.0;
const FLARE_HALF_BASE: f32 = 3.0;
/// Scale of the whole flare on a screen wider than 400: 50000/65536 (25000 on narrower screens).
const FLARE_SCALE: f32 = Fixed::from_raw(50000).to_f32();
/// Flare opacity of the S3 build, at the sun and at the other two corners. Its light values through
/// row `220` of its table give rays 82 and 41, core 98 and 45. The recording shows
/// twice that alpha *(measured; the cause was not traced)*.
const FLARE_RAY_OPACITY: [f32; 3] = [164.0 / 255.0, 82.0 / 255.0, 82.0 / 255.0];
const FLARE_CORE_OPACITY: [f32; 3] = [196.0 / 255.0, 90.0 / 255.0, 90.0 / 255.0];
/// Angle between a core triangle's two outer corners (`51_472`, π/4).
const FLARE_CORE_ANGLE: f32 = std::f32::consts::FRAC_PI_4;
/// Minimum `view · lightDirection` for the sun to be considered (`−10_000`).
const SUN_VIEW_LIMIT: f32 = -0.153;

/// How sky and panorama meet what lies below them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkyStyle {
    /// As the game draws them, with the hard borders.
    #[default]
    Original,
    /// Without the borders, from the track's own data alone.
    Extended,
}

/// Extended sky: lowest unit-direction height used for the plane's mapping, so its distance
/// stays finite.
pub const HORIZON_SIN: f32 = 0.001;

/// Extended sky: distance that sets the tint at unit-direction height `sin`, for a plane
/// `above` the eye. It stops growing at the game's 10.5° limit, so the sky keeps the tint it
/// has there and a weak tint does not rush to full strength in the last degree.
pub fn extended_tint_distance(above: f32, sin: f32) -> f32 {
    above / sin.max(SKY_NEAR)
}

/// The elevation tangent of a unit-direction height.
pub fn tan_of_sin(sin: f32) -> f32 {
    sin / (1.0 - sin * sin).sqrt()
}

/// Extended sky: share of the sky's own texture at unit-direction height `sin`; the rest is
/// its average colour. Full from 10.5° up, none at the horizon, so nothing streaks there.
pub fn extended_texture_share(sin: f32) -> f32 {
    (sin / SKY_NEAR).clamp(0.0, 1.0)
}

/// Extended sky: what fills the gap between 10.5° and the horizon. PODMMX shows black there,
/// unless BL3's panorama holds a haze (POMPEII, VEITLAND), which BL4's pages lack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HorizonFill {
    /// A sky that is white by 10.5°, behind a panorama, goes on to the horizon, standing in
    /// for the haze.
    Haze,
    /// Otherwise it ends just below 10.5°, as PODMMX's does, only without the hard edge.
    Dark,
}

/// Extended sky: unit-direction height (about 2°) over which it fades to black where PODMMX
/// stops drawing, so the edge is soft *(viewer choice)*.
pub const SKY_EDGE_FADE: f32 = 0.035;

impl HorizonFill {
    /// Brightness of the extended sky at unit-direction height `sin`.
    pub fn brightness(self, sin: f32) -> f32 {
        match self {
            Self::Haze => (1.0 + sin / SKY_EDGE_FADE).clamp(0.0, 1.0),
            Self::Dark => (1.0 + (sin - SKY_NEAR) / SKY_EDGE_FADE).clamp(0.0, 1.0),
        }
    }
}

/// The textured sky plane.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyPlane {
    /// Page 0 of the sky chapter.
    pub image: RgbaImage,
    /// Height of the plane (renderer Y).
    pub height: f32,
    /// `true`: texture centred above the eye (`skyType & 16`); `false`: fixed in the
    /// world and drifting with the wind.
    pub centred: bool,
    /// World mapping: texels per world unit, `2^(16 − zoom − 7)`.
    pub texels_per_unit: f32,
    /// World mapping: texels the texture drifts per second (both axes).
    pub scroll_per_second: f32,
    /// Distance shading: brightness at distance 0 and per unit, with its bounds.
    pub shading: SkyShading,
}

/// Direction of the sky's distance tint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyTint {
    /// `gouraudIntensity > 0`: towards white.
    Whiten,
    /// Otherwise (the intensity is negated): towards black.
    Darken,
}

/// Distance shading of the sky (16-bit formula).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyShading {
    /// Distance where the shading starts (world units).
    pub start: f32,
    /// Light index change per unit beyond the start.
    pub slope: f32,
    /// Lowest and highest light index.
    pub min: f32,
    /// See `min`.
    pub max: f32,
    /// Towards white or black.
    pub tint: SkyTint,
}

impl SkyShading {
    /// Shading of a world-mapped sky from the track's `gouraudStart` and
    /// `gouraudIntensity`: `L = 24_704 + ((8·d − start)·|intensity|) >> 16` with
    /// `d = length >> 15`, so `8·d` is 16 per unit.
    pub fn new(start: i32, intensity: i32) -> Self {
        let tint = if intensity > 0 {
            SkyTint::Whiten
        } else {
            SkyTint::Darken
        };
        let intensity = intensity.abs().min(SKY_MAX_INTENSITY);
        Self {
            start: start as f32 / 16.0,
            slope: 16.0 * Fixed::from_raw(intensity).to_f32(),
            min: SKY_MIN_LIGHT,
            max: SKY_MAX_LIGHT,
            tint,
        }
    }

    /// Shading of the centred sky: equal bounds, so one row everywhere.
    pub fn even(intensity: i32) -> Self {
        Self {
            min: SKY_BASE_LIGHT,
            max: SKY_BASE_LIGHT,
            ..Self::new(0, intensity)
        }
    }

    /// Whether the tint is towards white and complete by `distance`, ignoring the bounds of
    /// an even shading.
    pub fn whitens_by(&self, distance: f32) -> bool {
        let reach = self.start + (SKY_MAX_LIGHT - SKY_BASE_LIGHT) / self.slope;
        self.tint == SkyTint::Whiten && distance >= reach
    }

    /// Tinted row `k` (1 near … 31 far) at `distance` from the eye.
    pub fn tint_step(&self, distance: f32) -> u32 {
        let beyond = (distance - self.start).max(0.0);
        let light = (SKY_BASE_LIGHT + beyond * self.slope).clamp(self.min, self.max);
        (light as u32 >> SKY_ROW_SHIFT) - SKY_FIRST_ROW
    }

    /// Colour of a sky texel at `distance` as the 3dfx build draws it: with
    /// `k = ((light & 32_640) − 24_576) >> 4` (8 per step), whiten adds grey `k`, darken scales by
    /// `(255 − k)/255`.
    pub fn shade_glide(&self, distance: f32, rgb: [u8; 3]) -> [u8; 3] {
        let k = GLIDE_SKY_STEP * self.tint_step(distance);
        let max = u32::from(u8::MAX);
        rgb.map(|c| {
            let c = u32::from(c);
            let shaded = match self.tint {
                SkyTint::Whiten => (c + k).min(max),
                SkyTint::Darken => c * (max - k) / max,
            };
            shaded as u8
        })
    }

    /// Colour of a sky texel at `distance`, per component as the game computes it.
    pub fn shade(&self, distance: f32, rgb: [u8; 3]) -> [u8; 3] {
        let step = TINT_PER_STEP * self.tint_step(distance);
        rgb.map(|c| {
            let c = u32::from(c);
            let shaded = match self.tint {
                SkyTint::Whiten => c + (((255 - c) * step) >> 7),
                SkyTint::Darken => (c * (TINT_NEUTRAL - step)) >> 7,
            };
            shaded as u8
        })
    }
}

impl SkyPlane {
    /// What the extended sky settles to by the horizon ([`extended_texture_share`]), 0…1: the
    /// page's average colour. A centred page has no distance tint, so with a haze it goes to
    /// white (as BL3 VEITLAND's).
    pub fn settled_colour(&self, fill: HorizonFill) -> [f32; 3] {
        if self.centred && fill == HorizonFill::Haze {
            return [1.0; 3];
        }
        let mut sum = [0u64; 3];
        for y in 0..self.image.height() {
            for x in 0..self.image.width() {
                let texel = self.image.get(x, y);
                for (total, channel) in sum.iter_mut().zip(texel) {
                    *total += u64::from(channel);
                }
            }
        }
        let count = (self.image.width() * self.image.height()).max(1) as f64;
        sum.map(|total| (total as f64 / count / f64::from(u8::MAX)) as f32)
    }

    /// Extended sky: its colour (0…1) in a view with `heading` (radians, POD `atan2`) and
    /// unit-direction height `sin`, at or below 10.5°, for the page's `mips`
    /// ([`RgbaImage::mip_chain`]). As the plane shader, with the eye at height 0: on the
    /// tracks with a haze the tint is the same over a whole lap.
    ///
    /// A centred page gives its rim, blurred the more the lower the view. A world-mapped page
    /// moves with the eye and the wind, so it gives its settled colour: the tint has whitened
    /// it by 10.5°, so the texture would change it by a few levels at most.
    pub fn extended_colour(
        &self,
        mips: &[RgbaImage],
        heading: f32,
        sin: f32,
        fill: HorizonFill,
    ) -> Vec3 {
        let settled = Vec3::from(self.settled_colour(fill));
        let texture = if self.centred {
            let radius = centred_scale() / tan_of_sin(sin.max(HORIZON_SIN));
            let towards = Vec2::new(heading.cos(), heading.sin());
            let (at, lod) = if radius > EXTENDED_RIM {
                let blur = EXTENDED_RIM_BLUR * (radius / EXTENDED_RIM).log2();
                (towards * EXTENDED_RIM, blur)
            } else {
                (towards * radius, 0.0)
            };
            sample_trilinear(mips, (Vec2::splat(128.0) + at) / 256.0, lod)
        } else {
            settled
        };
        let colour = settled.lerp(texture, extended_texture_share(sin));

        // PODMMX's tint (`SkyShading::shade`), unrounded.
        let step = self
            .shading
            .tint_step(extended_tint_distance(self.height, sin));
        let tint = (TINT_PER_STEP * step) as f32 / TINT_NEUTRAL as f32;
        let tinted = match self.shading.tint {
            SkyTint::Whiten => colour + (Vec3::ONE - colour) * tint,
            SkyTint::Darken => colour * (1.0 - tint),
        };
        tinted * fill.brightness(sin)
    }

    /// The plane is drawn while the eye is below it by at most 2560 units.
    pub fn is_visible_from(&self, eye: Vec3) -> bool {
        let depth = self.height - eye.y;
        depth > 0.0 && depth <= SKY_MAX_DEPTH
    }

    /// Whether the plane is drawn in view `direction` (renderer axes): only above 10.5°
    /// elevation. Below, the clear colour shows.
    pub fn covers(direction: Vec3) -> bool {
        direction.normalize_or_zero().y >= SKY_NEAR
    }

    /// Texel (fractional, unwrapped) of the world mapping at a POD-space point `(x, y)` on
    /// the plane, `seconds` after the start.
    pub fn world_texel(&self, pod_xy: Vec2, seconds: f32) -> Vec2 {
        pod_xy * self.texels_per_unit + Vec2::splat(seconds * self.scroll_per_second)
    }

    /// Texel of the centred mapping for a view offset `(x, y, z)` in POD axes, `z` the height above
    /// the eye: `uv = (x/z, y/z)·k + 16_384`.
    pub fn centred_texel(pod_offset: Vec3) -> Vec2 {
        let ratio = Vec2::new(pod_offset.x, pod_offset.y) / pod_offset.z;
        Vec2::splat(128.0) + ratio * centred_scale()
    }
}

/// What shows where neither sky, panorama nor world is drawn: black on every reference
/// (BELTANE `bgColor` 0, POMPEII 7). The `bgColor` value the game builds is never read.
pub const CLEAR_COLOR: Rgba = [0, 0, 0, u8::MAX];

/// Texels per unit of `x/z` in the centred mapping: the page edge (128 texels from the centre)
/// lies where `x/z = √(1 − c²)/c`, `c` the sky near value.
pub fn centred_scale() -> f32 {
    let c = SKY_NEAR;
    128.0 * c / (1.0 - c * c).sqrt()
}

/// The background panorama: a band around the eye between two elevations.
#[derive(Clone, Debug, PartialEq)]
pub struct Panorama {
    /// The page (see [`PanoramaLayout`]).
    /// Texels with colour index 0 (RGB565 `0` in BL4) have alpha 0: the filler
    /// skips them, so the sky shows through.
    pub image: RgbaImage,
    /// Tangent of the lower band elevation.
    pub tan_start: f32,
    /// Tangent of the upper band elevation.
    pub tan_end: f32,
    /// How the page stores the image.
    pub layout: PanoramaLayout,
}

/// Storage of the 1024 × 64 panorama in its 256² page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanoramaLayout {
    /// BL3: sideways; page row `p / 4`, column `p % 4` holds position `p` along the horizon, the
    /// band height running along x from the column's left.
    Interleaved,
    /// BL4: upright; strip `p / 256` (64 rows, band top at the strip top), x `p % 256`.
    Strips,
}

impl Panorama {
    /// Page texel `(x, y)` for a view direction with heading `angle` (radians, POD `atan2`)
    /// and elevation tangent `tan`, or `None` outside the band.
    pub fn texel(&self, angle: f32, tan: f32) -> Option<(usize, usize)> {
        if tan < self.tan_start || tan > self.tan_end || self.tan_end <= self.tan_start {
            return None;
        }
        // u = ((angle + π)·131_072/π + 131_072)/2 + 512. The span word is u >> 1, the filler
        // The filler addresses word >> 8 << 8 | (word & 192) | h. So one image spans one turn.
        let turn = (angle + std::f32::consts::PI) / std::f32::consts::PI;
        let u = (f32::midpoint(turn * PANORAMA_HALF_TURN, PANORAMA_HALF_TURN) + PANORAMA_U_OFFSET)
            as i64;
        let position = (u >> 7) as usize % PANORAMA_LENGTH;
        let height =
            ((tan - self.tan_start) / (self.tan_end - self.tan_start) * PANORAMA_HEIGHT) as usize;
        Some(self.page_texel(position, height))
    }

    /// Page texel `(x, y)` of `position` along the horizon and `height` from the band's lower
    /// edge.
    fn page_texel(&self, position: usize, height: usize) -> (usize, usize) {
        match self.layout {
            PanoramaLayout::Interleaved => (
                position % PANORAMA_COLUMNS * PANORAMA_COLUMN + height,
                position / PANORAMA_COLUMNS,
            ),
            PanoramaLayout::Strips => (
                position % PANORAMA_STRIP,
                position / PANORAMA_STRIP * PANORAMA_COLUMN + PANORAMA_HEIGHT as usize - height,
            ),
        }
    }

    /// Heading (radians, POD `atan2`) at `position` along the band, fractional: the inverse of
    /// [`Self::texel`]'s mapping. Column `p`'s centre is at `p + 0.5`.
    pub fn heading(position: f32) -> f32 {
        let u = position * f32::from(1u8 << TEXEL_SHIFT);
        let turn = (2.0 * (u - PANORAMA_U_OFFSET) - PANORAMA_HALF_TURN) / PANORAMA_HALF_TURN;
        turn * std::f32::consts::PI - std::f32::consts::PI
    }

    /// Elevation tangent at `height` rows above the band's lower edge, fractional. Row `h`'s
    /// centre is at `h + 0.5`.
    pub fn row_tan(&self, height: f32) -> f32 {
        self.tan_start + height / PANORAMA_HEIGHT * (self.tan_end - self.tan_start)
    }

    /// Extended sky with a haze: the transparent texels of a [`Self::band`] in rows reaching
    /// below 10.5° take what `plane` shows behind them, so the plane need not be drawn there.
    ///
    /// ```text
    ///  row 63 ┌──────────────┐
    ///         │     ██       │  transparent above 10.5°: the plane shows through
    ///  10.5° ─│─ ─ ▓██▓─ ─ ─ │─
    ///         │▓▓▓▓████▓▓▓▓▓▓│  transparent below: the plane's colour ▓, opaque
    ///  row 0  └──────────────┘  the picture █ stays
    /// ```
    pub fn bake_haze(&self, band: &mut RgbaImage, plane: &SkyPlane) {
        let mips = plane.image.mip_chain();
        let near = tan_of_sin(SKY_NEAR);
        let rows = (0..band.height()).take_while(|&h| self.row_tan(h as f32) < near);
        for height in rows {
            let tan = self.row_tan(height as f32 + 0.5);
            let sin = tan / (1.0 + tan * tan).sqrt();
            for (position, texel) in band.row_mut(height).iter_mut().enumerate() {
                if texel[3] != 0 {
                    continue;
                }
                let heading = Self::heading(position as f32 + 0.5);
                let colour = plane.extended_colour(&mips, heading, sin, HorizonFill::Haze);
                let [r, g, b] = colour.to_array().map(unit_to_u8);
                *texel = [r, g, b, u8::MAX];
            }
        }
    }

    /// The picture as a straight band, for one texel lookup or the GPU's filtering instead of
    /// the page's layout: column `p` is position `p` along the horizon, row `h` the height from
    /// the band's lower edge.
    ///
    /// ```text
    ///  BL3 page (sideways, 4 positions a row)       band, 1024 × 64
    ///  row p/4: [p h0…h63][p+1 h0…h63][…][…]   ─▶   row 63 │ top of the band
    ///  BL4 page (upright, 4 strips of 256)                 │
    ///  strip p/256, x p%256, top row first      ─▶   row 0  │ lower edge   column = position
    /// ```
    pub fn band(&self, alpha: BandAlpha) -> RgbaImage {
        let mut band = RgbaImage::filled(PANORAMA_LENGTH, PANORAMA_COLUMN, [0; 4]);
        for height in 0..PANORAMA_COLUMN {
            for (position, texel) in band.row_mut(height).iter_mut().enumerate() {
                let (column, row) = self.page_texel(position, height);
                let [r, g, b, a] = self.image.get(column, row);
                *texel = match alpha {
                    BandAlpha::Straight => [r, g, b, a],
                    BandAlpha::Premultiplied => {
                        [premultiply(r, a), premultiply(g, a), premultiply(b, a), a]
                    }
                };
            }
        }
        band
    }
}

/// How a [`Panorama::band`] keeps its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandAlpha {
    /// As the page: for looking up single texels.
    Straight,
    /// Multiplied by their alpha: for filtering, so keyed texels add no colour.
    Premultiplied,
}

/// A colour channel 0…1 as 8 bits, rounded.
fn unit_to_u8(channel: f32) -> u8 {
    (channel * f32::from(u8::MAX))
        .round()
        .clamp(0.0, f32::from(u8::MAX)) as u8
}

/// `colour · alpha / 255`, rounded.
fn premultiply(colour: u8, alpha: u8) -> u8 {
    ((u16::from(colour) * u16::from(alpha) + 127) / 255) as u8
}

/// Sky, panorama and sun of a track.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyView {
    /// The sky plane, if the track has one.
    pub plane: Option<SkyPlane>,
    /// The panorama, if the track switches it on.
    pub panorama: Option<Panorama>,
    /// Direction towards the sun (renderer space, unit), if the track shows one.
    pub sun: Option<Vec3>,
    /// What shows where neither sky, panorama nor world is drawn.
    pub clear: Rgba,
    /// BL4 only: the 3dfx flare page (`glide_flare`), 128 × 128.
    pub flare_page: Option<RgbaImage>,
}

impl SkyView {
    /// Converts a track's sky parameters.
    pub fn from_track(track: &Track) -> Self {
        let sky = &track.sky;
        let plane = sky
            .is_enabled()
            .then(|| first_page(&sky.textures))
            .flatten()
            .map(|image| {
                let centred = sky.has_sun();
                let shading = if centred {
                    SkyShading::even(sky.gouraud_intensity)
                } else {
                    SkyShading::new(sky.gouraud_start, sky.gouraud_intensity)
                };
                SkyPlane {
                    image,
                    height: sky.height.to_f32(),
                    centred,
                    texels_per_unit: 2f32.powi(16 - sky.zoom - TEXEL_SHIFT),
                    scroll_per_second: sky.wind_speed as f32 / 128.0 * WIND_FRAME_RATE,
                    shading,
                }
            });
        let bg = &track.background;
        let panorama = (track.world.background_on != 0)
            .then(|| first_page(&bg.textures).map(|image| key_index_zero(image, &bg.textures)))
            .flatten()
            .map(|image| Panorama {
                // The parsed track does not record its variant; RGB565 pages are BL4's.
                layout: match bg.textures.format {
                    ColorFormat::Indexed8 { .. } => PanoramaLayout::Interleaved,
                    ColorFormat::Rgb565 => PanoramaLayout::Strips,
                },
                image,
                tan_start: Fixed::from_raw(bg.start).to_f32(),
                tan_end: Fixed::from_raw(bg.end).to_f32(),
            });
        // The sun stands opposite the track's light direction.
        let sun = sky
            .has_sun()
            .then_some(track.lighting.as_ref())
            .flatten()
            .map(|l| -coords::to_render(l.direction).normalize_or_zero())
            .filter(|d| *d != Vec3::ZERO);
        Self {
            plane,
            panorama,
            sun,
            clear: CLEAR_COLOR,
            flare_page: sky.flare.as_deref().map(flare_page),
        }
    }

    /// What fills the extended sky's gap above the horizon.
    pub fn horizon_fill(&self) -> HorizonFill {
        let whitens = self
            .plane
            .as_ref()
            .is_some_and(|p| p.shading.whitens_by(p.height / SKY_NEAR));
        if whitens && self.panorama.is_some() {
            HorizonFill::Haze
        } else {
            HorizonFill::Dark
        }
    }

    /// Whether [`Panorama::bake_haze`] applies: the extended sky with a haze, and a band
    /// reaching above 10.5°.
    pub fn bakes_haze(&self, style: SkyStyle) -> bool {
        style == SkyStyle::Extended
            && self.horizon_fill() == HorizonFill::Haze
            && self
                .panorama
                .as_ref()
                .is_some_and(|p| p.tan_end > tan_of_sin(SKY_NEAR))
    }

    /// The sun is considered when the view faces it (`view · lightDir < −0.153`).
    pub fn sun_in_view(&self, forward: Vec3) -> Option<Vec3> {
        self.sun.filter(|&sun| forward.dot(-sun) < SUN_VIEW_LIMIT)
    }
}

/// The BL4 flare page (RGB565, little-endian) as an image.
fn flare_page(bytes: &[u8]) -> RgbaImage {
    let size = FLARE_PAGE_SIZE;
    let mut image = RgbaImage::filled(size, size, [0, 0, 0, u8::MAX]);
    for y in 0..size {
        for (x, px) in image.row_mut(y).iter_mut().enumerate() {
            let i = 2 * (y * size + x);
            *px = color::rgb565(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
        }
    }
    image
}

fn first_page(chapter: &TextureChapter) -> Option<RgbaImage> {
    if chapter.page_count() == 0 {
        return None;
    }
    let atlas = TextureAtlas::from_chapter(Some(chapter));
    let size = chapter.page_size;
    let mut image = RgbaImage::filled(size, size, [0, 0, 0, 255]);
    for y in 0..size {
        let row = image.row_mut(y);
        for (x, px) in row.iter_mut().enumerate() {
            *px = atlas.image().get(x, y);
        }
    }
    Some(image)
}

/// Sets alpha 0 on the texels of page 0 whose stored value is 0.
fn key_index_zero(mut image: RgbaImage, chapter: &TextureChapter) -> RgbaImage {
    let size = chapter.page_size;
    let page = &chapter.pages[0];
    for y in 0..size {
        let row = image.row_mut(y);
        for (x, px) in row.iter_mut().enumerate() {
            let i = y * size + x;
            let zero = match chapter.format {
                ColorFormat::Indexed8 { .. } => page[i] == 0,
                ColorFormat::Rgb565 => page[2 * i] == 0 && page[2 * i + 1] == 0,
            };
            if zero {
                px[3] = 0;
            }
        }
    }
    image
}

/// One white flare triangle in screen pixels, alpha-blended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlareTriangle {
    /// Corners in pixels.
    pub points: [Vec2; 3],
    /// Opacity per corner.
    pub opacity: [f32; 3],
}

/// The lens flare around the sun at `centre`, in pixels of a window of size `screen`: the geometry
/// of PODMMX and the white alpha-blended triangles of its S3 build, in place of PODMMX's stipple.
/// The game's sizes hold on its 480-high screen; here they scale with the window height alone, so
/// the flare keeps its shape in any aspect ratio. They use the game's "wider than 400" case, which
/// sets the half base and the overall scale.
pub fn flare(centre: Vec2, screen: Vec2) -> Vec<FlareTriangle> {
    // The game places the sun on a whole pixel and turns every 16.16 offset into pixels with
    // `sar 16`, i.e. it floors.
    let centre = centre.floor();
    let pixels = |v: f32| Fixed::from_f32(v).to_int() as f32;
    let at = |offset: Vec2| {
        let o = offset * FLARE_SCALE * screen.y / GAME_SCREEN_HEIGHT;
        centre + Vec2::new(pixels(o.x), pixels(o.y))
    };
    let mut out = Vec::new();
    let mut rays = |start: f32, length: f32| {
        for k in 0..4 {
            let angle = start + k as f32 * std::f32::consts::FRAC_PI_2;
            let dir = Vec2::from_angle(angle) * length / FLARE_RAY;
            let side = dir.perp() * FLARE_HALF_BASE;
            let tip = at(dir * FLARE_RAY);
            // The game emits the ray as two mirrored halves (a reflected and a rotated pass).
            for s in [side, -side] {
                let points = [centre, at(s), tip];
                if has_area(points) {
                    out.push(FlareTriangle {
                        points,
                        opacity: FLARE_RAY_OPACITY,
                    });
                }
            }
        }
    };
    rays(std::f32::consts::FRAC_PI_2, FLARE_RAY);
    // Second set: rotated, length 0.305 (`20000` of 65536).
    rays(std::f32::consts::FRAC_PI_4, FLARE_RAY * 0.305);
    // Core: wedges from the centre to (20, 0) and 20 at ±45°, at 90° steps.
    for k in 0..4 {
        let angle = k as f32 * std::f32::consts::FRAC_PI_2;
        let edge = Vec2::from_angle(angle) * FLARE_CORE;
        for wedge in [FLARE_CORE_ANGLE, -FLARE_CORE_ANGLE] {
            let side = Vec2::from_angle(angle + wedge) * FLARE_CORE;
            let points = [centre, at(side), at(edge)];
            if has_area(points) {
                out.push(FlareTriangle {
                    points,
                    opacity: FLARE_CORE_OPACITY,
                });
            }
        }
    }
    out
}

/// Flooring can collapse a sub-pixel triangle onto a line; such a triangle draws nothing.
fn has_area([a, b, c]: [Vec2; 3]) -> bool {
    (b - a).perp_dot(c - a) != 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(centred: bool) -> SkyPlane {
        SkyPlane {
            image: RgbaImage::filled(1, 1, [0; 4]),
            height: 1000.0,
            centred,
            texels_per_unit: 2f32.powi(16 - 13 - 7),
            scroll_per_second: 45.0 / 128.0 * WIND_FRAME_RATE,
            shading: SkyShading::new(23500, -6700),
        }
    }

    /// Whitened by one step of 4/128 (an even shading).
    fn whitened(colour: Vec3) -> Vec3 {
        colour + (Vec3::ONE - colour) * 4.0 / 128.0
    }

    /// A centred page, red to the west (−x) and blue to the east (+x).
    fn split_plane() -> SkyPlane {
        let mut image = RgbaImage::filled(256, 256, [255, 0, 0, 255]);
        for y in 0..256 {
            image.row_mut(y)[128..].fill([0, 0, 255, 255]);
        }
        SkyPlane {
            image,
            centred: true,
            shading: SkyShading::even(1),
            ..plane(true)
        }
    }

    #[test]
    fn heights_become_tangents() {
        assert!((tan_of_sin(0.6) - 0.75).abs() < 1e-6);
        assert!((tan_of_sin(-0.6) + 0.75).abs() < 1e-6);
    }

    #[test]
    fn the_extended_sky_goes_from_its_rim_to_its_average() {
        let plane = split_plane();
        let mips = plane.image.mip_chain();
        let close = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 2e-3), "{a} against {b}");
        let colour =
            |heading: f32, sin: f32| plane.extended_colour(&mips, heading, sin, HorizonFill::Haze);
        let (east, west) = (0.0, std::f32::consts::PI);

        // At 10.5°, the rim in that direction; at the horizon, the settled colour (white for a
        // centred page with a haze); below it, black.
        close(colour(east, SKY_NEAR), whitened(Vec3::Z));
        close(colour(west, SKY_NEAR), whitened(Vec3::X));
        close(colour(east, 0.0), Vec3::ONE);
        assert_eq!(colour(east, -SKY_EDGE_FADE), Vec3::ZERO);

        // Halfway: half the blurred rim, half white.
        let rim = sample_trilinear(
            &mips,
            Vec2::new(128.0 + EXTENDED_RIM, 128.0) / 256.0,
            EXTENDED_RIM_BLUR
                * (centred_scale() / tan_of_sin(SKY_NEAR / 2.0) / EXTENDED_RIM).log2(),
        );
        close(
            colour(east, SKY_NEAR / 2.0),
            whitened(rim.lerp(Vec3::ONE, 0.5)),
        );
    }

    /// Column centres map back to their column, in both layouts.
    #[test]
    fn headings_invert_the_band_mapping() {
        for layout in [PanoramaLayout::Interleaved, PanoramaLayout::Strips] {
            let pano = Panorama {
                layout,
                ..panorama()
            };
            for position in [0, 1, 255, 516, 1023] {
                let heading = Panorama::heading(position as f32 + 0.5);
                let (x, y) = pano.texel(heading, 0.0).unwrap();
                assert_eq!(
                    pano.page_texel(position, 0),
                    (x, y),
                    "{layout:?} {position}"
                );
            }
        }
        let pano = panorama();
        assert_eq!(pano.row_tan(0.0), pano.tan_start);
        assert_eq!(pano.row_tan(63.0), pano.tan_end);
    }

    /// Only transparent texels below 10.5° take the plane's colour.
    #[test]
    fn the_haze_fills_the_gaps_below_the_sky() {
        let pano = marked(PanoramaLayout::Strips);
        let plane = split_plane();
        let mut band = pano.band(BandAlpha::Premultiplied);
        let picture = band.get(MARK.0, MARK.1);
        pano.bake_haze(&mut band, &plane);

        // 10.5° lies at row 23.4 of a band from 0 to 0.5.
        let near = tan_of_sin(SKY_NEAR) / 0.5 * 63.0;
        assert_eq!(near.floor(), 23.0);
        assert_eq!(band.get(MARK.0, MARK.1), picture);
        assert_eq!(band.get(0, 23)[3], 255);
        assert_eq!(band.get(0, 24), [0; 4]);

        // A texel's colour: the plane's at its column's heading and its row's centre.
        let tan = pano.row_tan(0.5);
        let sin = tan / (1.0 + tan * tan).sqrt();
        let mips = plane.image.mip_chain();
        let expected = plane.extended_colour(&mips, Panorama::heading(0.5), sin, HorizonFill::Haze);
        let [r, g, b] = expected.to_array().map(unit_to_u8);
        assert_eq!(band.get(0, 0), [r, g, b, 255]);
    }

    /// Half the page black, half white: grey. A centred page with a haze settles to white.
    #[test]
    fn the_sky_settles_to_its_average() {
        let mut image = RgbaImage::filled(2, 2, [0, 0, 0, 255]);
        image.row_mut(1).fill([255, 255, 255, 255]);
        let sky = SkyPlane {
            image,
            ..plane(false)
        };
        assert_eq!(sky.settled_colour(HorizonFill::Dark), [0.5; 3]);
        assert_eq!(sky.settled_colour(HorizonFill::Haze), [0.5; 3]);
        let centred = SkyPlane {
            centred: true,
            ..sky
        };
        assert_eq!(centred.settled_colour(HorizonFill::Haze), [1.0; 3]);
        assert_eq!(centred.settled_colour(HorizonFill::Dark), [0.5; 3]);
    }

    /// The game's screen, where a flare has its traced pixel sizes.
    const GAME_SCREEN: Vec2 = Vec2::new(640.0, 480.0);

    #[test]
    fn flare_scales_with_the_window_height_only() {
        let centre = Vec2::new(1000.0, 1000.0);
        let reach = |screen: Vec2| {
            flare(centre, screen)
                .iter()
                .flat_map(|t| t.points)
                .map(|p| p - centre)
                .fold(Vec2::ZERO, |a, b| a.abs().max(b.abs()))
        };
        let base = reach(GAME_SCREEN);
        assert!(
            (reach(Vec2::new(1280.0, 960.0)) - base * 2.0)
                .abs()
                .max_element()
                <= 2.0
        );

        // A wider window changes nothing, so the flare keeps its shape.
        assert_eq!(reach(Vec2::new(1920.0, 480.0)), base);
    }

    #[test]
    fn only_a_sky_white_by_its_lower_limit_counts_as_haze() {
        // POMPEII at 992 units, BELTANE at 809, SPIN at 793, and a darkening sky.
        assert!(SkyShading::new(20500, 5700).whitens_by(992.0 / SKY_NEAR));
        assert!(!SkyShading::new(-600, 600).whitens_by(809.0 / SKY_NEAR));
        assert!(!SkyShading::new(20000, 30).whitens_by(793.0 / SKY_NEAR));
        assert!(!SkyShading::new(0, -2500).whitens_by(1221.0 / SKY_NEAR));

        // VEITLAND's even shading keeps the slope of its intensity.
        assert!(SkyShading::even(6000).whitens_by(2075.0 / SKY_NEAR));
    }

    #[test]
    fn the_extended_sky_keeps_the_tint_of_its_lower_limit() {
        let above = 1000.0;
        let at_limit = above / SKY_NEAR;
        assert_eq!(extended_tint_distance(above, 1.0), above);
        assert_eq!(extended_tint_distance(above, SKY_NEAR), at_limit);
        assert_eq!(extended_tint_distance(above, HORIZON_SIN), at_limit);
        assert_eq!(extended_tint_distance(above, -0.5), at_limit);

        // SEWER's weak tint stays weak down to the horizon.
        let shading = SkyShading::new(18000, 100);
        assert_eq!(
            shading.tint_step(extended_tint_distance(above, HORIZON_SIN)),
            1
        );
    }

    #[test]
    fn the_extended_sky_settles_to_its_average_and_fades_below_the_horizon() {
        assert_eq!(extended_texture_share(1.0), 1.0);
        assert_eq!(extended_texture_share(SKY_NEAR), 1.0);
        assert_eq!(extended_texture_share(0.0), 0.0);

        // Behind a panorama it holds to the horizon, then ends quickly.
        assert_eq!(HorizonFill::Haze.brightness(0.0), 1.0);
        assert_eq!(HorizonFill::Haze.brightness(-SKY_EDGE_FADE), 0.0);

        // Otherwise it ends where PODMMX's does, without the edge.
        assert_eq!(HorizonFill::Dark.brightness(SKY_NEAR), 1.0);
        assert!(HorizonFill::Dark.brightness(SKY_NEAR - SKY_EDGE_FADE) < 1e-6);
    }

    #[test]
    fn world_mapping_repeats_every_4096_units_at_zoom_13() {
        let p = plane(false);
        assert_eq!(
            p.world_texel(Vec2::new(4096.0, 0.0), 0.0),
            Vec2::new(256.0, 0.0)
        );
        assert!(p.world_texel(Vec2::ZERO, 1.0).x > 0.0);
    }

    #[test]
    fn centred_mapping_reaches_the_page_edge_at_the_near_elevation() {
        let c = SKY_NEAR;
        let s = (1.0 - c * c).sqrt();
        let t = SkyPlane::centred_texel(Vec3::new(s, 0.0, c));
        assert!((t.x - 256.0).abs() < 0.01, "{t}");
        assert_eq!(
            SkyPlane::centred_texel(Vec3::new(0.0, 0.0, 1.0)),
            Vec2::splat(128.0)
        );
    }

    fn shading(tint: SkyTint) -> SkyShading {
        SkyShading {
            start: 1000.0,
            slope: 256.0,
            min: SKY_MIN_LIGHT,
            max: SKY_MAX_LIGHT,
            tint,
        }
    }

    #[test]
    fn sky_light_selects_tinted_rows_c1_to_df() {
        // The filler's row is light >> 7: 24_704 → 193, 28_544 → 223.
        let s = shading(SkyTint::Whiten);
        assert_eq!(s.tint_step(0.0), 1);
        assert_eq!(s.tint_step(1002.0), 5); // 25_216 → row 197
        assert_eq!(s.tint_step(1e6), 31);
    }

    #[test]
    fn far_sky_whitens_to_124_of_128() {
        // Row 192 + k has factor 128 + 4k: c + ((255 − c)·4k >> 7).
        let s = shading(SkyTint::Whiten);
        assert_eq!(s.shade(1e6, [0, 200, 255]), [247, 253, 255]);
        assert_eq!(s.shade(0.0, [0, 200, 255]), [7, 201, 255]);
    }

    #[test]
    fn glide_sky_adds_grey_or_darkens() {
        // K = ((light & 32_640) − 24_576) >> 4 = 8·step; whiten adds k, darken scales by (255 −
        // k)/255.
        let s = shading(SkyTint::Whiten);
        assert_eq!(s.shade_glide(1e6, [0, 200, 255]), [248, 255, 255]);
        assert_eq!(s.shade_glide(0.0, [0, 200, 255]), [8, 208, 255]);
        let d = shading(SkyTint::Darken);
        assert_eq!(d.shade_glide(1e6, [0, 200, 255]), [0, 5, 7]);
    }

    #[test]
    fn non_positive_intensity_darkens_with_distance() {
        // gouraudIntensity ≤ 0 is negated and the rows get factor 128 − 4k: c·f >> 7.
        let s = plane(false).shading;
        assert_eq!(s.tint, SkyTint::Darken);
        assert!(s.slope > 0.0);
        assert_eq!(s.shade(1e6, [0, 200, 255]), [0, 6, 7]);
    }

    #[test]
    fn sky_is_clipped_below_ten_and_a_half_degrees() {
        // The game clips view directions at unit height 12_000 / 65_536 (asin = 10.5°).
        let at = |degrees: f32| {
            let (s, c) = degrees.to_radians().sin_cos();
            SkyPlane::covers(Vec3::new(c, s, 0.0) * 5.0)
        };
        assert!(!at(10.0));
        assert!(at(11.0));
        assert!(at(90.0));
    }

    #[test]
    fn sky_is_drawn_only_from_below() {
        let p = plane(false);
        assert!(p.is_visible_from(Vec3::new(0.0, 100.0, 0.0)));
        assert!(!p.is_visible_from(Vec3::new(0.0, 1100.0, 0.0)));
        assert!(!p.is_visible_from(Vec3::new(0.0, -2000.0, 0.0)));
    }

    fn panorama() -> Panorama {
        Panorama {
            image: RgbaImage::filled(1, 1, [0; 4]),
            tan_start: 0.0,
            tan_end: 0.5,
            layout: PanoramaLayout::Interleaved,
        }
    }

    /// Position and height of [`marked`]'s texel.
    const MARK: (usize, usize) = (518, 10);

    /// A page with one marked texel, where `layout` keeps [`MARK`].
    fn marked(layout: PanoramaLayout) -> Panorama {
        let mut image = RgbaImage::filled(256, 256, [0; 4]);
        let (p, h) = MARK;
        let (x, y) = match layout {
            PanoramaLayout::Interleaved => (p % 4 * 64 + h, p / 4),
            PanoramaLayout::Strips => (p % 256, p / 256 * 64 + 63 - h),
        };
        image.row_mut(y)[x] = [200, 100, 50, 128];
        Panorama {
            image,
            layout,
            ..panorama()
        }
    }

    /// Both pages give the same band: column = position, row = height from the lower edge.
    #[test]
    fn the_band_is_straight_in_both_layouts() {
        for layout in [PanoramaLayout::Interleaved, PanoramaLayout::Strips] {
            let band = marked(layout).band(BandAlpha::Straight);
            assert_eq!((band.width(), band.height()), (1024, 64));
            assert_eq!(band.get(MARK.0, MARK.1), [200, 100, 50, 128]);
            assert_eq!(band.get(MARK.0, MARK.1 + 1), [0; 4]);
            let premultiplied = marked(layout).band(BandAlpha::Premultiplied);
            assert_eq!(premultiplied.get(MARK.0, MARK.1), [100, 50, 25, 128]);
        }
    }

    #[test]
    fn premultiplying_keeps_opaque_and_clears_keyed_texels() {
        assert_eq!(premultiply(200, 255), 200);
        assert_eq!(premultiply(200, 0), 0);
        assert_eq!(premultiply(255, 128), 128);
    }

    #[test]
    fn bl4_panorama_is_four_upright_strips() {
        // BL4 stores the same image upright: strip k holds the k-th quarter of the turn,
        // 64 texels high with the band's top at the strip's top.
        let pano = Panorama {
            layout: PanoramaLayout::Strips,
            ..panorama()
        };
        // angle = −π: u = 66_048 → position (u >> 7) & 1023 = 516 → strip 2, x 4.
        let at = |tan: f32| pano.texel(-std::f32::consts::PI, tan).unwrap();
        assert_eq!(at(0.0), (4, 2 * 64 + 63));
        assert_eq!(at(0.5), (4, 2 * 64));
    }

    #[test]
    fn panorama_band_and_wrap() {
        let pano = panorama();
        assert_eq!(pano.texel(0.0, -0.1), None);
        assert_eq!(pano.texel(0.0, 0.6), None);
        let y = pano.texel(0.0, 0.0).unwrap().1;
        // The image spans one turn: opposite directions show different rows.
        assert_ne!(pano.texel(std::f32::consts::PI - 0.01, 0.0).unwrap().1, y);
        assert_eq!(pano.texel(std::f32::consts::TAU, 0.0).unwrap().1, y);
    }

    #[test]
    fn panorama_height_runs_along_x_from_the_bottom() {
        // The filler: address = row << 8 | column << 6 | h, h = 0 at the lower edge.
        let pano = panorama();
        let (low, _) = pano.texel(0.0, 0.0).unwrap();
        let (high, _) = pano.texel(0.0, 0.5).unwrap();
        assert_eq!(high - low, 63);
        assert_eq!(low % 64, 0);
    }

    #[test]
    fn panorama_columns_are_interleaved() {
        // u = ((angle + π)·131_072/π + 131_072)/2 + 512; the span word is u >> 1, so column = (u
        // >> 7) & 3 and row = (u >> 9) & 255: successive headings step through the 4 columns of a
        // row.
        let pano = panorama();
        let step = std::f32::consts::PI / 512.0; // 128 units of u
        let at = |k: f32| pano.texel(-std::f32::consts::PI + k * step, 0.0).unwrap();
        // angle = −π: u = 66_048 → row 129, column 0.
        assert_eq!(at(0.0), (0, 129));
        assert_eq!(at(1.0), (64, 129));
        assert_eq!(at(3.0), (192, 129));
        assert_eq!(at(4.0), (0, 130));
    }

    #[test]
    fn flare_has_long_short_and_core_triangles() {
        // Pixels of the game's screen; the 640-wide screen scales the flare by 50000/65536, so the
        // 350-pixel rays reach 267 pixels.
        let tris = flare(Vec2::new(100.0, 100.0), GAME_SCREEN);
        // Both halves of each long ray. The short rays' bases are below a pixel, so flooring
        // can collapse a half onto a line, as in the game.
        let long = tris
            .iter()
            .filter(|t| t.points[2].distance(Vec2::new(100.0, 100.0)) > 200.0)
            .count();
        assert_eq!(long, 8);
        assert!(tris.len() <= 8 + 8 + 8);
        let reach = tris
            .iter()
            .flat_map(|t| t.points)
            .map(|p| p.distance(Vec2::new(100.0, 100.0)))
            .fold(0.0f32, f32::max);
        assert!((reach - 267.0).abs() <= 1.5, "{reach}");
        // Corners lie on whole pixels.
        assert!(tris.iter().flat_map(|t| t.points).all(|p| p == p.floor()));
    }

    #[test]
    fn flare_core_is_eight_45_degree_wedges() {
        // Core triangle: centre, 20·(cos 45°, sin 45°), (20, 0), scaled by 0.763.
        let centre = Vec2::new(100.0, 100.0);
        let core: Vec<_> = flare(centre, GAME_SCREEN)
            .into_iter()
            .filter(|t| t.points.iter().all(|p| p.distance(centre) < 20.0))
            .collect();
        assert_eq!(core.len(), 8);
        for t in &core {
            let [a, b, c] = t.points;
            let angle = (b - a).angle_to(c - a).abs().to_degrees();
            assert!((angle - 45.0).abs() < 5.0, "{angle}");
            assert!(((c - a).length() - 15.0).abs() <= 1.0);
        }
    }

    const CORE_CENTRE: f32 = 196.0;
    const CORE_RIM: f32 = 90.0;

    #[test]
    fn flare_uses_the_alpha_of_the_s3_build() {
        // PODS3DX: white vertices, alpha from its light values through table row 220, doubled
        // as measured in the recording.
        let centre = Vec2::new(100.0, 100.0);
        let tris = flare(centre, GAME_SCREEN);
        let is_core = |t: &&FlareTriangle| t.points[2].distance(centre) < 20.0;
        let reaches = |t: &&FlareTriangle, length: f32| t.points[2].distance(centre) > length;

        // The long and the short rays round to the same table entries.
        let rays: Vec<_> = tris.iter().filter(|t| !is_core(t)).collect();
        assert!(rays.iter().any(|t| reaches(t, 200.0)));
        for ray in rays {
            assert_eq!(ray.opacity, [164.0 / 255.0, 82.0 / 255.0, 82.0 / 255.0]);
        }
        for core in tris.iter().filter(is_core) {
            assert_eq!(
                core.opacity,
                [CORE_CENTRE, CORE_RIM, CORE_RIM].map(|a| a / 255.0)
            );
        }
    }

    #[test]
    fn flare_draws_both_mirrored_halves() {
        // The video's rays sit symmetric around the sun, and its core is a full blob: the
        // game draws both mirrored passes of every triangle.
        let centre = Vec2::new(100.0, 100.0);
        let down: Vec<_> = flare(centre, GAME_SCREEN)
            .into_iter()
            .filter(|t| t.points[2].y > centre.y + 200.0)
            .collect();
        assert_eq!(down.len(), 2);
        assert!(down.iter().any(|t| t.points[1].x < centre.x));
        assert!(down.iter().any(|t| t.points[1].x > centre.x));
    }
}
