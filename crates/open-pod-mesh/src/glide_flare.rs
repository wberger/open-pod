// SPDX-License-Identifier: GPL-3.0-or-later
//! The 3dfx build's lens flare: textured sprites from the BL4 flare page and grey rays, blended
//! additively and scaled by how much of the sun is visible.
//!
//! ```text
//!        ghost (k = 2.6)
//!            ·
//!   ghosts on the line sun → screen centre → beyond:  pos = centre + (centre − sun)·k
//!            ·
//!     centre ●  tiny glow
//!            ·
//!   ghosts (k = −0.45…−0.55, blue)
//!            ·
//!       sun ✳  glow, tinted ring, 15 rays
//! ```

use glam::Vec2;

/// Sample points around the sun, pixel offset and weight; their weights sum to [`FULL_COVERAGE`].
pub const COVERAGE_SAMPLES: [(i32, i32, u32); 17] = [
    (0, 0, 6),
    (4, 4, 3),
    (4, -4, 3),
    (-4, 4, 3),
    (-4, -4, 3),
    (8, 0, 2),
    (-8, 0, 2),
    (0, 8, 2),
    (0, -8, 2),
    (8, 8, 1),
    (8, -8, 1),
    (-8, 8, 1),
    (-8, -8, 1),
    (12, 0, 1),
    (-12, 0, 1),
    (0, 12, 1),
    (0, -12, 1),
];
/// Weight of a fully visible sun.
pub const FULL_COVERAGE: u32 = 34;
/// The game's sizes are pixels of a 640 × 480 screen. The viewer scales them by the window
/// height alone, so the flare keeps its shape in any aspect ratio.
pub(crate) const GAME_SCREEN_HEIGHT: f32 = 480.0;
/// Glide texture coordinates span 256 units per page side.
const TEXEL_SPACE: f32 = 256.0;
/// Glide colours are 0…255.
const CHANNEL: f32 = 255.0;

/// How much of the sun is visible: the weighted visible samples and their weighted mean
/// position (the game draws the flare there). `visible(offset)` tests one sample.
pub fn coverage(sun: Vec2, visible: impl Fn(Vec2) -> bool) -> Option<(u32, Vec2)> {
    let (mut sum, mut at) = (0, Vec2::ZERO);
    for (dx, dy, weight) in COVERAGE_SAMPLES {
        let offset = Vec2::new(dx as f32, dy as f32);
        if visible(offset) {
            sum += weight;
            at += (sun + offset) * weight as f32;
        }
    }
    (sum > 0).then(|| (sum, at / sum as f32))
}

/// A textured disc: four quads around `centre`, each mapping a page quarter's outer corner
/// (`corner_uv`) to its outer corner and `centre_uv` to the centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    /// Centre in screen pixels.
    pub centre: Vec2,
    /// Half size in screen pixels (x and y).
    pub radius: Vec2,
    /// Texture coordinate of the outer corner, `0..=1`.
    pub corner_uv: Vec2,
    /// Texture coordinate of the centre, `0..=1`.
    pub centre_uv: Vec2,
    /// Texel weight: the colour is `texel·alpha + rgb`, added to the screen.
    pub alpha: f32,
    /// Colour added on top, `0..=1`.
    pub rgb: [f32; 3],
}

impl Sprite {
    /// The four quads, each as four (position, texture coordinate) corners, in the game's
    /// vertex order. The quarters are rotated, not mirrored: the centre texel is always at
    /// the sprite centre.
    pub fn quads(&self) -> [[(Vec2, Vec2); 4]; 4] {
        let (c, r) = (self.centre, self.radius);
        let (o, m) = (self.corner_uv, self.centre_uv);
        // Texture corners: outer (o), centre (m), and the two mixed ones.
        let (om, mo) = (Vec2::new(o.x, m.y), Vec2::new(m.x, o.y));
        [
            [
                (c - r, o),
                (Vec2::new(c.x, c.y - r.y), mo),
                (c, m),
                (Vec2::new(c.x - r.x, c.y), om),
            ],
            [
                (Vec2::new(c.x, c.y - r.y), om),
                (Vec2::new(c.x + r.x, c.y - r.y), o),
                (Vec2::new(c.x + r.x, c.y), mo),
                (c, m),
            ],
            [
                (c, m),
                (Vec2::new(c.x + r.x, c.y), om),
                (c + r, o),
                (Vec2::new(c.x, c.y + r.y), mo),
            ],
            [
                (Vec2::new(c.x - r.x, c.y), mo),
                (c, m),
                (Vec2::new(c.x, c.y + r.y), om),
                (Vec2::new(c.x - r.x, c.y + r.y), o),
            ],
        ]
    }
}

/// A grey ray from the sun, fading to transparent at its tip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// Start (the sun) and tip, screen pixels.
    pub from: Vec2,
    /// See `from`.
    pub to: Vec2,
}

/// Ray colour: constant `0x7f7f7f` scaled by the vertex alpha, 192 at the sun, 0 at the tip.
pub const RAY_GREY: f32 = 127.0 / CHANNEL;
/// See [`RAY_GREY`].
pub const RAY_START_ALPHA: f32 = 192.0 / CHANNEL;

/// Page quarters in Glide texture units: outer corner, centre.
const GLOW: ([f32; 2], [f32; 2]) = ([129.0, 129.0], [255.0, 255.0]);
const RING: ([f32; 2], [f32; 2]) = ([129.0, 1.0], [255.0, 127.0]);
const DISC: ([f32; 2], [f32; 2]) = ([1.0, 129.0], [127.0, 255.0]);

/// One sprite of the game's list: position along the sun → centre line (`None`: at the
/// sun, `Some(k)`: `centre + (centre − sun)·k`), size `coverage·size_per/34 + size_min`,
/// quarter, alpha and rgb (0…255).
struct SpriteDef {
    along: Placement,
    size_per: f32,
    size_min: f32,
    quarter: ([f32; 2], [f32; 2]),
    alpha: f32,
    rgb: [f32; 3],
}

/// Where a sprite sits.
#[derive(Clone, Copy)]
enum Placement {
    Sun,
    /// The screen centre *(inferred)*.
    Centre,
    /// `centre + (centre − sun)·k`.
    Line(f32),
}

const SPRITES: [SpriteDef; 10] = [
    SpriteDef {
        along: Placement::Sun,
        size_per: 37.5,
        size_min: 12.5,
        quarter: GLOW,
        alpha: 192.0,
        rgb: [0.0, 0.0, 0.0],
    },
    SpriteDef {
        along: Placement::Sun,
        size_per: 37.5,
        size_min: 12.5,
        quarter: RING,
        alpha: 24.0,
        rgb: [48.0, 3.0, 2.0],
    },
    SpriteDef {
        along: Placement::Line(0.95),
        size_per: 9.75,
        size_min: 3.25,
        quarter: DISC,
        alpha: 6.0,
        rgb: [4.0, 6.0, 0.0],
    },
    SpriteDef {
        along: Placement::Line(0.9),
        size_per: 18.75,
        size_min: 6.25,
        quarter: DISC,
        alpha: 8.0,
        rgb: [4.0, 7.0, 1.0],
    },
    SpriteDef {
        along: Placement::Line(1.1),
        size_per: 37.5,
        size_min: 12.5,
        quarter: DISC,
        alpha: 4.0,
        rgb: [4.0, 8.0, 2.0],
    },
    SpriteDef {
        along: Placement::Line(2.6),
        size_per: 112.5,
        size_min: 37.5,
        quarter: DISC,
        alpha: 2.0,
        rgb: [2.0, 7.0, 1.0],
    },
    SpriteDef {
        along: Placement::Centre,
        size_per: 3.0,
        size_min: 1.0,
        quarter: GLOW,
        alpha: 64.0,
        rgb: [0.0, 0.0, 0.0],
    },
    SpriteDef {
        along: Placement::Line(-0.5),
        size_per: 18.75,
        size_min: 6.25,
        quarter: DISC,
        alpha: 16.0,
        rgb: [0.0, 0.0, 16.0],
    },
    SpriteDef {
        along: Placement::Line(-0.45),
        size_per: 9.0,
        size_min: 3.0,
        quarter: DISC,
        alpha: 16.0,
        rgb: [0.0, 0.0, 16.0],
    },
    SpriteDef {
        along: Placement::Line(-0.55),
        size_per: 11.25,
        size_min: 3.75,
        quarter: DISC,
        alpha: 16.0,
        rgb: [0.0, 0.0, 16.0],
    },
];

/// Ray tips, offsets in pixels of the 640 × 480 screen at full size.
const RAY_TIPS: [[f32; 2]; 15] = [
    [10.0, 80.0],
    [-80.0, -12.0],
    [-60.0, 42.0],
    [-30.0, 62.0],
    [-10.0, 80.0],
    [60.0, 22.0],
    [70.0, -32.0],
    [30.0, -68.0],
    [51.0, 58.0],
    [-58.0, -51.0],
    [-28.0, -75.0],
    [0.0, 120.0],
    [0.0, -120.0],
    [120.0, 0.0],
    [-120.0, 0.0],
];
/// Ray scale: `coverage·0.75/34 + 0.25`.
const RAY_SCALE_PER: f32 = 0.75;
const RAY_SCALE_MIN: f32 = 0.25;

/// The flare for a sun at `sun` with `coverage` (1…34) on a `screen`-sized window.
pub fn flare(sun: Vec2, coverage: u32, screen: Vec2) -> (Vec<Sprite>, Vec<Ray>) {
    let scale = screen.y / GAME_SCREEN_HEIGHT;
    let centre = screen / 2.0;
    let seen = coverage as f32 / FULL_COVERAGE as f32;
    let sprites = SPRITES
        .iter()
        .map(|s| {
            let at = match s.along {
                Placement::Sun => sun,
                Placement::Centre => centre,
                Placement::Line(k) => centre + (centre - sun) * k,
            };
            let to_uv = |t: [f32; 2]| Vec2::from(t) / TEXEL_SPACE;
            Sprite {
                centre: at,
                radius: Vec2::splat(scale * (seen * s.size_per + s.size_min)),
                corner_uv: to_uv(s.quarter.0),
                centre_uv: to_uv(s.quarter.1),
                alpha: s.alpha / CHANNEL,
                rgb: s.rgb.map(|c| c / CHANNEL),
            }
        })
        .collect();
    let length = seen * RAY_SCALE_PER + RAY_SCALE_MIN;
    let rays = RAY_TIPS
        .iter()
        .map(|&t| Ray {
            from: sun,
            to: sun + Vec2::from(t) * scale * length,
        })
        .collect();
    (sprites, rays)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_weights_sum_to_34_and_centre_on_the_visible_part() {
        assert_eq!(
            COVERAGE_SAMPLES.iter().map(|s| s.2).sum::<u32>(),
            FULL_COVERAGE
        );
        let sun = Vec2::new(100.0, 100.0);
        assert_eq!(coverage(sun, |_| true), Some((FULL_COVERAGE, sun)));
        assert_eq!(coverage(sun, |_| false), None);
        // Only the right half visible: the flare moves right.
        let (sum, at) = coverage(sun, |o| o.x > 0.0).unwrap();
        assert_eq!(sum, 3 + 3 + 2 + 1 + 1 + 1);
        assert!(at.x > sun.x && (at.y - sun.y).abs() < f32::EPSILON);
    }

    #[test]
    fn ghosts_sit_on_the_line_through_the_screen_centre() {
        let screen = Vec2::new(640.0, 480.0);
        let sun = Vec2::new(100.0, 80.0);
        let (sprites, rays) = flare(sun, FULL_COVERAGE, screen);
        assert_eq!(sprites.len(), 10);
        assert_eq!(rays.len(), 15);
        assert_eq!(sprites[0].centre, sun);
        // k = 2.6 lies beyond the centre, on the far side from the sun.
        let centre = screen / 2.0;
        assert_eq!(sprites[5].centre, centre + (centre - sun) * 2.6);
        // Full coverage: the glow's half size is 37.5 + 12.5 = 50 pixels.
        assert_eq!(sprites[0].radius, Vec2::splat(50.0));
    }

    #[test]
    fn flare_grows_with_the_screen_and_shrinks_when_covered() {
        let sun = Vec2::new(100.0, 80.0);
        let (big, _) = flare(sun, FULL_COVERAGE, Vec2::new(1280.0, 960.0));
        let (small, rays) = flare(sun, 0, Vec2::new(640.0, 480.0));
        assert_eq!(big[0].radius, Vec2::splat(100.0));
        assert_eq!(small[0].radius, Vec2::splat(12.5));
        assert_eq!(rays[11].to, sun + Vec2::new(0.0, 120.0 * 0.25));
    }

    #[test]
    fn flare_keeps_its_shape_on_wide_screens() {
        // 16:9 at height 480: same size as on the game's 4:3 screen, discs stay round.
        let sun = Vec2::new(100.0, 80.0);
        let (sprites, rays) = flare(sun, FULL_COVERAGE, Vec2::new(853.0, 480.0));
        assert_eq!(sprites[0].radius, Vec2::splat(50.0));
        assert_eq!(rays[13].to, sun + Vec2::new(120.0, 0.0));
    }

    #[test]
    fn every_quad_maps_the_centre_texel_to_the_sprite_centre() {
        let (sprites, _) = flare(
            Vec2::new(100.0, 80.0),
            FULL_COVERAGE,
            Vec2::new(640.0, 480.0),
        );
        let s = sprites[0];
        for quad in s.quads() {
            assert!(quad.contains(&(s.centre, s.centre_uv)));
            assert!(quad.iter().any(|&(_, uv)| uv == s.corner_uv));
        }
    }
}
