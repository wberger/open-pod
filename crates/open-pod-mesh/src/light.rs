// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's light indices as display brightness.
//!
//! The software renderer does not light with factors. It computes a light *index* per vertex and
//! looks the lit colour up in shading tables. In 8-bit modes the table row is the index's high byte
//! (64 rows below the fog half, index `0..=0x3FFE`), and row `k` holds the colours scaled by
//! `4k / 256`, so index `0x4000` stands for the plain texel colour.
//!
//! The viewer follows the **16-bit** tables, which the reference recordings use: there the row is
//! also `index >> 8`, but rows 0–31 darken (`8r/256`) and rows 32–63 whiten. Index `0x2000` is the
//! plain colour, twice as bright as in 8-bit, and stronger light turns towards white.
//!
//! **Fog in races.** The race set-up (after the track is loaded) overwrites the track file's fog
//! values: the start becomes the far clip plane minus 10 and the rate −255, so geometry darkens
//! over its last 10 units before the far plane (418) cuts it off. The per-vertex term is
//! `((z − start) · rate) >> 16`, i.e. `rate` per unit of view depth. Only PODMMX adds it.

use glam::Vec3;
use open_pod_formats::track::{TrackLighting, World};

use crate::{Rgba, coords};

/// 16-bit tables: the row is the light index `>> 8`; row 32 is the plain colour; each row is
/// a step of 8/256.
const ROW_SHIFT: i32 = 8;
/// See [`ROW_SHIFT`].
pub const PLAIN_ROW: u32 = 32;
const ROW_STEP: u32 = 8;
/// Glide: grey added per row above 32, `(vertex.light − 0x1000) >> 5` with 128 per row.
const GLIDE_GREY_STEP: u32 = 4;
/// Light index of the plain colour in the 16-bit tables (row 32).
pub const PLAIN_LIGHT: f32 = (PLAIN_ROW << ROW_SHIFT) as f32;
/// Highest index below the fog rows (8-bit clamp).
const MAX_LIGHT: i32 = 0x3FFE;
/// Weight of the directional term for objects: `max(0, −n·dir) · 5000 >> 16`, with `n` and
/// `dir` unit vectors in 16.16.
const DIRECTIONAL_WEIGHT: f32 = 5000.0;
/// See [`ObjectLight::typical`].
const TYPICAL_AMBIENT: i32 = 6000;
const TYPICAL_DIRECTION: Vec3 = Vec3::new(0.2, -0.98, 0.1);
/// Viewer choice for tracks without a light file.
const FALLBACK_AMBIENT: i32 = 0x2000;

/// The game's far clip plane: near 1.305 · 64 · 5.
pub const DRAW_DISTANCE: f32 = 1.305 * 64.0 * 5.0;
/// PODX3DFX's far plane after drawing a panorama.
const PANORAMA_DRAW_DISTANCE: f32 = 800.0;
/// Fog start in races: the race set-up's far plane minus 10 units.
pub const FOG_START: f32 = DRAW_DISTANCE - 10.0;
/// Fog rate in races: light index per unit of view depth beyond the start.
pub const FOG_RATE: f32 = -255.0;

/// The race fog's rate in a look: PODX3DFX passes it to its vertex light, which never reads it, so
/// only PODMMX fogs.
pub fn fog_rate(profile: RenderProfile) -> f32 {
    match profile {
        RenderProfile::Software => FOG_RATE,
        RenderProfile::Glide => 0.0,
    }
}

/// The far plane of a race on the track: PODX3DFX draws the panorama first and leaves the far plane
/// at 800, so the track beyond the fog shows black up to there; PODMMX restores it.
pub fn draw_distance(profile: RenderProfile, world: &World) -> f32 {
    match profile {
        RenderProfile::Glide if world.background_on != 0 => PANORAMA_DRAW_DISTANCE,
        RenderProfile::Glide | RenderProfile::Software => DRAW_DISTANCE,
    }
}

/// Row of the 16-bit shading tables for a light index: the face code stores
/// `vertex.light = clamp(L >> 1, 0, 0x1FFF)`, the triangle walker shifts it left by 9 and the
/// filler reads byte 2, so the row is `L >> 8`.
pub fn table_row(index: i32) -> u32 {
    (index.clamp(0, MAX_LIGHT) >> ROW_SHIFT) as u32
}

/// A colour on 16-bit table row `row`: rows below 32 scale it by `8r/256`, the rows above move it
/// towards white by `8(r − 32)/256`.
pub fn shade(rgb: [u8; 3], row: u32) -> [u8; 3] {
    rgb.map(|c| {
        let c = u32::from(c);
        let shaded = if row < PLAIN_ROW {
            (c * ROW_STEP * row) >> 8
        } else {
            c + (((255 - c) * ROW_STEP * (row - PLAIN_ROW)) >> 8)
        };
        shaded as u8
    })
}

/// A colour on row `row` as the 3dfx build draws it: Glide combines `texel·α + rgb`. Below row 32,
/// α = `vertex.light >> 4` (`8r/255`) and rgb = 0; from row 32, α = 255 and rgb is grey
/// `(vertex.light − 0x1000) >> 5` (`4(r − 32)`), added and saturated. So bright light adds grey
/// instead of moving towards white.
pub fn shade_glide(rgb: [u8; 3], row: u32) -> [u8; 3] {
    rgb.map(|c| {
        let c = u32::from(c);
        let shaded = if row < PLAIN_ROW {
            c * ROW_STEP * row / u32::from(u8::MAX)
        } else {
            c + GLIDE_GREY_STEP * (row - PLAIN_ROW)
        };
        shaded.min(u32::from(u8::MAX)) as u8
    })
}

/// A tinted row's factor that leaves a channel as it is.
pub const PLAIN_FACTOR: u32 = 0x80;
/// A factor of a row: 4 per row of 1/32, so row 32 is plain.
pub const FACTOR_PER_ROW: u32 = 4;

/// PODMMX's rows of a car in a repair zone, built at a race's start, by racer colour (blue, yellow,
/// red, green): each channel's factor at level 1 and its step per level. Row `0xE2`, level 0, is
/// plain.
const REPAIR_ROWS: [[(u32, i32); 3]; 4] = [
    [(0x78, -8), (0x78, -8), (0x8C, 12)],
    [(0x8E, 14), (0x87, 7), (0x77, -9)],
    [(0x8C, 12), (0x78, -8), (0x78, -8)],
    [(0x78, -8), (0x8C, 12), (0x78, -8)],
];

/// A racer's colour, `(number − 1) mod 4` (racer +0xC8, `r + 1` outside team play), as the HUD's
/// markers and the repair flash pick it.
fn racer_colour(number: u8) -> usize {
    usize::from(number.max(1) - 1) % REPAIR_ROWS.len()
}

/// The factors per channel of a car in a repair zone in PODMMX's 16-bit modes, by its pulse's level
/// and its racer number. Its vertices all take the light `0x7100 + level·128 + colour·0x380`, which
/// picks row `light >> 7`: `0xE2` plain, then seven rows per colour from `0xE3`. At level 4 the
/// player's car is blue: red and green at 3/4, blue 3/8 of the way to white.
///
/// For the software look ([`RenderProfile::Software`]) only, and unused: the game renders in the
/// 3dfx look, whose flash is [`repair_glow`].
#[must_use]
pub fn repair_tint(level: u8, number: u8) -> [u32; 3] {
    if level == 0 {
        return [PLAIN_FACTOR; 3];
    }
    let k = i32::from(level) - 1;
    REPAIR_ROWS[racer_colour(number)].map(|(base, step)| base.saturating_add_signed(step * k))
}

/// A colour on a tinted row: per channel, a factor below `0x80` scales it by `f/128`, one above
/// moves it towards white by `(f − 128)/128`.
#[must_use]
pub fn tint(rgb: [u8; 3], factors: [u32; 3]) -> [u8; 3] {
    let mut out = [0; 3];
    for ((o, c), f) in out.iter_mut().zip(rgb).zip(factors) {
        let c = u32::from(c);
        let shaded = if f < PLAIN_FACTOR {
            (c * f) >> 7
        } else {
            c + (((255 - c) * (f - PLAIN_FACTOR)) >> 7)
        };
        *o = shaded.min(u32::from(u8::MAX)) as u8;
    }
    out
}

/// The racers' colour ramps of the 3dfx face routine, by `(number − 1) mod 4`: blue, yellow, red,
/// green, as the HUD's markers.
const RACER_RAMPS: [[f32; 3]; 4] = [
    [0.0, 0.0, 1.0],
    [1.0, 1.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
];
/// A ramp's colour per unit of light: `36.43 · 1/128`, so 255 over a ramp's `0x380`.
const RAMP_SCALE: f32 = 36.428_57 / 128.0;
/// A repair level's light above its ramp's start (`<< 7`).
const LEVEL_LIGHT: f32 = 128.0;

/// What a car in a repair zone adds to its faces in the 3dfx build, 0 to 1 per channel, by its
/// pulse's level and its racer number. Its vertices all take the light
/// `0x7100 + level·128 + ramp·0x380`: no shading, and the racer's colour added, up to 146/255 at
/// level 4.
#[must_use]
pub fn repair_glow(level: u8, number: u8) -> [f32; 3] {
    let ramp = RACER_RAMPS[racer_colour(number)];
    let add = f32::from(level) * LEVEL_LIGHT * RAMP_SCALE / f32::from(u8::MAX);
    ramp.map(|c| c * add)
}

/// Opacity of the 3dfx mirror faces.
pub const MIRROR_ALPHA: f32 = 128.0 / 255.0;

/// Light index units per step of [`mirror_light`]: fine enough for [`mirror_grey`], which
/// reads the index in steps of 256.
pub const MIRROR_LIGHT_STEP: i32 = 64;

/// A mirror face's vertex light, unfogged, as a vertex colour channel: the 3dfx mirror shader fogs
/// it by the view depth and takes [`mirror_grey`] (the game lights the mirror sectors with
/// the race fog).
pub fn mirror_light(index: i32) -> u8 {
    (index.clamp(0, MAX_LIGHT) / MIRROR_LIGHT_STEP) as u8
}

/// Grey the 3dfx build adds to a mirror face, from `vertex.light`: `v >> 6` below the plain colour,
/// `((v >> 6) & 0x3F) + 32` from it. So it drops from 62 to 32 at the plain colour, as in the game.
pub fn mirror_grey(index: i32) -> u8 {
    const VERTEX_LIGHT_MASK: i32 = 0x7F80;
    const VERTEX_PLAIN: i32 = 0x1000;
    const VERTEX_MAX: i32 = 0x1FFF;

    let vertex = (index.clamp(0, MAX_LIGHT) >> 1).min(VERTEX_MAX) & VERTEX_LIGHT_MASK;
    let grey = if vertex < VERTEX_PLAIN {
        vertex >> 6
    } else {
        ((vertex >> 6) & 0x3F) + 32
    };
    grey as u8
}

/// The wrong-way sign's α in PODX3DFX's pass 0xB: every vertex's, so the texel is scaled by 144/255
/// and the face blended over the view by as much.
pub const SIGN_ALPHA: u8 = 144;
/// Blue the pass adds to the sign's grey (64.0).
const SIGN_BLUE: u32 = 64;

/// A wrong-way sign vertex's colour. The sign is object type 4, so its vertex light is
/// `0x4000 + clamp(L >> 1, 0, 0x1FFF)`, and the pass takes the grey `((v & 0x7F80) >> 5) & 0xFF`: 4
/// per table row, with 64 more blue. Glide then draws `texel·α + rgb`
/// (`grColorCombine(4, 3, 0, 1, 0)`), blended by α.
pub fn sign_color(index: i32) -> Rgba {
    let grey = GLIDE_GREY_STEP * table_row(index);
    let blue = (grey + SIGN_BLUE).min(u32::from(u8::MAX));
    [grey as u8, grey as u8, blue as u8, SIGN_ALPHA]
}

/// How the light reaches the screen: the software renderer's 16-bit tables (PODMMX) or the
/// 3dfx build's Glide colour combine (PODX3DFX).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderProfile {
    /// PODMMX, the reference for BL3.
    #[default]
    Software,
    /// PODX3DFX, the reference for BL4.
    Glide,
}

/// Light index of a track-sector vertex: its baked value shifted left by 7.
pub fn sector_vertex(baked: u8) -> i32 {
    i32::from(baked) << 7
}

/// Light of objects (decorations): track ambient plus the directional term.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectLight {
    ambient: i32,
    /// Direction the light travels, renderer space, unit length.
    direction: Vec3,
}

impl ObjectLight {
    /// The object light of a track.
    ///
    /// Every shipped track has a light file. Without one the loader does not set the ambient at all
    /// (it only clears the light lists), so the viewer falls back to half brightness and no
    /// directional term.
    pub fn new(lighting: Option<&TrackLighting>) -> Self {
        lighting.map_or(
            Self {
                ambient: FALLBACK_AMBIENT,
                direction: Vec3::ZERO,
            },
            |l| Self {
                ambient: l.object_ambient,
                // The loader normalises the direction.
                direction: coords::to_render(l.direction).normalize_or_zero(),
            },
        )
    }

    /// A light for cars seen without a track, which is where the game gets their light from:
    /// the median ambient of the shipped tracks, and the direction of PLANT21, PARKING and LAKE
    /// *(viewer choice)*.
    pub fn typical() -> Self {
        Self {
            ambient: TYPICAL_AMBIENT,
            direction: TYPICAL_DIRECTION.normalize(),
        }
    }

    /// Light index for a surface with the world-space `normal`.
    pub fn index(&self, normal: Vec3) -> i32 {
        let facing = (-normal.dot(self.direction)).max(0.0);
        self.ambient + (facing * DIRECTIONAL_WEIGHT) as i32
    }

    /// Light index as the game computes it for objects: the highlight `max(0, −r·dir)·5000`, with
    /// `r` the unit view direction `view` (eye to vertex) reflected about the `normal`.
    pub fn highlight(&self, normal: Vec3, view: Vec3) -> i32 {
        let reflected = view - 2.0 * normal.dot(view) * normal;
        let facing = (-reflected.dot(self.direction)).max(0.0);
        self.ambient + (facing * DIRECTIONAL_WEIGHT) as i32
    }
}

#[cfg(test)]
mod tests {
    use open_pod_math::{Fixed, FixedVec3};

    use super::*;

    fn world(background_on: i32) -> World {
        World {
            fog_distance: Fixed::ZERO,
            fog_intensity: Fixed::ZERO,
            mist_z: Fixed::ZERO,
            mist_intensity: 0,
            background_on,
            background_color: 0,
        }
    }

    /// PODX3DFX leaves 800 after a panorama; PODMMX restores 418. The fog stays.
    #[test]
    fn a_panorama_takes_the_3dfx_far_plane_to_800() {
        assert_eq!(draw_distance(RenderProfile::Glide, &world(2)), 800.0);
        assert_eq!(
            draw_distance(RenderProfile::Glide, &world(0)),
            DRAW_DISTANCE
        );
        assert_eq!(
            draw_distance(RenderProfile::Software, &world(1)),
            DRAW_DISTANCE
        );
        assert_eq!(FOG_START, DRAW_DISTANCE - 10.0);
    }

    /// PODX3DFX passes the race fog to its vertex light, which never reads it.
    #[test]
    fn only_the_software_look_is_fogged() {
        assert_eq!(fog_rate(RenderProfile::Software), FOG_RATE);
        assert_eq!(fog_rate(RenderProfile::Glide), 0.0);
    }

    /// PODMMX's rows: the player blue, red racer 3, yellow racer 2 at level 1; level 0 plain.
    #[test]
    fn a_repairing_car_takes_its_racer_rows_in_podmmx() {
        assert_eq!(repair_tint(4, 1), [0x60, 0x60, 0xB0]);
        assert_eq!(repair_tint(1, 2), [0x8E, 0x87, 0x77]);
        assert_eq!(repair_tint(2, 3), [0x98, 0x70, 0x70]);
        assert_eq!(repair_tint(0, 4), [PLAIN_FACTOR; 3]);
        // Blue at level 4 on mid grey: r and g at 3/4, b 3/8 towards white.
        assert_eq!(tint([128, 128, 128], [0x60, 0x60, 0xB0]), [96, 96, 175]);
    }

    /// Player 1 at the top of the pulse: blue, 146 of 255 (as the reference video's 7m4s);
    /// racer 3 red; level 0 nothing.
    #[test]
    fn a_repairing_car_glows_in_its_racer_colour() {
        let [r, g, b] = repair_glow(4, 1);
        assert_eq!((r, g, (b * 255.0).round()), (0.0, 0.0, 146.0));
        let [r, g, b] = repair_glow(2, 3);
        assert_eq!(((r * 255.0).round(), g, b), (73.0, 0.0, 0.0));
        assert_eq!(repair_glow(0, 2), [0.0; 3]);
    }

    #[test]
    fn typical_light_is_the_median_ambient_plus_the_directional_term() {
        let light = ObjectLight::typical();
        // Facing away from the light: ambient only.
        assert_eq!(light.index(Vec3::Y * -1.0), 6000);
        // Facing it, nearly the full directional weight on top.
        assert!(light.index(Vec3::Y) > 10800);
    }

    #[test]
    fn mirror_grey_follows_the_3dfx_vertex_light() {
        assert_eq!(mirror_grey(0), 0);
        // vertex.light 0xF80, just below the plain colour.
        assert_eq!(mirror_grey(0x1F00), 62);
        // The plain colour (vertex.light 0x1000): the grey drops.
        assert_eq!(mirror_grey(0x2000), 32);
        // Above it, up to vertex.light 0x1F80.
        assert_eq!(mirror_grey(0x3FFE), 94);
    }

    /// The vertex colour's light keeps the grey; the shader fogs it first.
    #[test]
    fn mirror_light_keeps_the_grey() {
        for index in -0x100..=0x4100 {
            let kept = i32::from(mirror_light(index)) * MIRROR_LIGHT_STEP;
            assert_eq!(mirror_grey(kept), mirror_grey(index), "{index:#x}");
        }
        assert_eq!(mirror_light(0x3FFE), 255);
    }

    #[test]
    fn light_index_selects_16_bit_rows() {
        // vertex.light = L >> 1, row = vertex.light >> 7.
        assert_eq!(table_row(0x2000), 32);
        assert_eq!(table_row(0x1000), 16);
        assert_eq!(table_row(0x7FFF), 63);
        assert_eq!(table_row(-5), 0);
        assert_eq!(table_row(sector_vertex(64)), 32);
    }

    #[test]
    fn rows_darken_below_32_and_whiten_above() {
        // Row r < 32 is c·8r/256, row r ≥ 32 is c + (255 − c)·8(r − 32)/256.
        assert_eq!(shade([200, 100, 0], 32), [200, 100, 0]);
        assert_eq!(shade([200, 100, 0], 16), [100, 50, 0]);
        assert_eq!(shade([0, 255, 100], 63), [247, 255, 250]);
    }

    #[test]
    fn glide_darkens_below_row_32_and_adds_grey_above() {
        // Colour = texel·α + rgb; α = vertex.light >> 4 below 0x1000, rgb = (vertex.light − 0x1000)
        // >> 5 above, i.e. 8r/255 and 4(r − 32).
        assert_eq!(shade_glide([200, 100, 0], 16), [100, 50, 0]);
        assert_eq!(shade_glide([200, 100, 0], 32), [200, 100, 0]);
        assert_eq!(shade_glide([200, 100, 250], 63), [255, 224, 255]);
    }

    /// PODX3DFX, the sign as object type 4: grey 4 per row, blue 64 more, α 144.
    #[test]
    fn the_sign_takes_grey_blue_and_alpha_144() {
        assert_eq!(sign_color(0x2000), [128, 128, 192, 144]);
        assert_eq!(sign_color(0x10FF), [64, 64, 128, 144]);
        assert_eq!(sign_color(-5), [0, 0, 64, 144]);
        assert_eq!(sign_color(0x7FFF), [252, 252, 255, 144]);
    }

    /// The highlight: the view reflected about the normal against the light's way.
    #[test]
    fn the_highlight_follows_the_reflected_view() {
        let light = ObjectLight {
            ambient: 6000,
            direction: Vec3::NEG_Y,
        };
        // Seen straight from above, a face up reflects the view into the light.
        assert_eq!(light.highlight(Vec3::Y, Vec3::NEG_Y), 11000);
        // Seen from below it reflects away from it.
        assert_eq!(light.highlight(Vec3::Y, Vec3::Y), 6000);
        // Seen at 45°, half way: −r·dir = cos 45°.
        let view = Vec3::new(1.0, -1.0, 0.0).normalize();
        assert_eq!(light.highlight(Vec3::Y, view), 6000 + 3535);
    }

    #[test]
    fn object_light_adds_the_directional_term() {
        let down = FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::from_f32(-2.0));
        let light = ObjectLight::new(Some(&TrackLighting {
            object_tunnel: 0,
            object_ambient: 6000,
            direction: down,
            global: Vec::new(),
            sectors: Vec::new(),
        }));
        // An upward face is fully lit, a downward one only gets the ambient.
        assert_eq!(light.index(Vec3::Y), 11000);
        assert_eq!(light.index(-Vec3::Y), 6000);
        assert_eq!(ObjectLight::new(None).index(Vec3::Y), FALLBACK_AMBIENT);
    }
}
