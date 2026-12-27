// SPDX-License-Identifier: GPL-3.0-or-later
//! The picture drawn into a render target of its own, then copied to the window once a frame.
//!
//! ```text
//!  views: sky, track, cars
//!    │  MSAA 4×: multisampled, resolved
//!    ▼
//!  render target (render size) ─┬─ same size: copy (FXAA in it) ──────────────▶ window
//!                               └─ scaled: FXAA pass ─▶ Catmull-Rom upscale ──▶ window
//!                                                         then the HUD, sharp, at the window's size
//! ```
//!
//! FXAA runs before the upscale: after it, the edges would be blurred already.

use raylib::ffi;
use raylib::prelude::*;

use crate::msaa::Multisampled;
use crate::sprite::SPRITE_VS;
use crate::{RenderError, Viewport};

/// Catmull-Rom upscaling: the sharp bicubic, its 16 taps folded into 9 bilinear fetches, the four
/// corners' left out and the rest renormalised: 5 fetches (Jimenez, filmic SMAA). Plain bilinear
/// blurs a picture scaled by 1.5 (720p on 1080p) visibly more than a display's scaler.
const UPSCALE_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
uniform sampler2D texture0;
uniform vec2 sourceSize;
out vec4 finalColor;
void main() {
    vec2 at = fragTexCoord * sourceSize;
    vec2 centre = floor(at - 0.5) + 0.5;
    vec2 f = at - centre;
    // The cubic's weights for the texels at -1, 0, +1 and +2.
    vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    vec2 w3 = f * f * (-0.5 + 0.5 * f);
    // The middle two by one bilinear fetch between them.
    vec2 w12 = w1 + w2;
    vec2 t0 = (centre - 1.0) / sourceSize;
    vec2 t12 = (centre + w2 / w12) / sourceSize;
    vec2 t3 = (centre + 2.0) / sourceSize;
    // The cross of five; the corners weigh little.
    vec4 sum = texture(texture0, vec2(t12.x, t0.y)) * (w12.x * w0.y)
        + texture(texture0, vec2(t0.x, t12.y)) * (w0.x * w12.y)
        + texture(texture0, vec2(t12.x, t12.y)) * (w12.x * w12.y)
        + texture(texture0, vec2(t3.x, t12.y)) * (w3.x * w12.y)
        + texture(texture0, vec2(t12.x, t3.y)) * (w12.x * w3.y);
    float weight = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y;
    sum /= weight;
    // The negative lobes may overshoot at hard edges.
    finalColor = vec4(clamp(sum.rgb, 0.0, 1.0), 1.0) * fragColor;
}
";

/// Fast approximate antialiasing (Lottes, FXAA 3.11, quality preset): where the luma's local
/// contrast marks an edge, the edge's direction and ends are searched, and the pixel is fetched
/// across it, bilinear, by how far it lies from the ends. Thin features get a sub-pixel blend.
const FXAA_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
uniform sampler2D texture0;
uniform vec2 sourceSize;
out vec4 finalColor;

// An edge: local contrast over 1/8 of the brightest luma, and over a floor for dark areas.
const float EDGE_THRESHOLD = 0.125;
const float EDGE_THRESHOLD_MIN = 0.0312;
const float SUBPIXEL = 0.75;
// The search along the edge, in texels a step.
const int STEPS = 10;
const float STEP[STEPS] = float[](1.0, 1.0, 1.0, 1.0, 1.5, 2.0, 2.0, 2.0, 4.0, 8.0);

float luma(vec2 at) {
    return dot(texture(texture0, at).rgb, vec3(0.299, 0.587, 0.114));
}

// The luma `offset` texels away.
float lumaAt(vec2 offset) {
    return luma(fragTexCoord + offset / sourceSize);
}

void main() {
    vec2 texel = 1.0 / sourceSize;
    vec2 uv = fragTexCoord;
    vec3 centre = texture(texture0, uv).rgb;
    float m = dot(centre, vec3(0.299, 0.587, 0.114));
    float n = lumaAt(vec2(0.0, 1.0));
    float s = lumaAt(vec2(0.0, -1.0));
    float e = lumaAt(vec2(1.0, 0.0));
    float w = lumaAt(vec2(-1.0, 0.0));
    float lowest = min(m, min(min(n, s), min(e, w)));
    float highest = max(m, max(max(n, s), max(e, w)));
    float range = highest - lowest;
    if (range < max(EDGE_THRESHOLD_MIN, highest * EDGE_THRESHOLD)) {
        finalColor = vec4(centre, 1.0) * fragColor;
        return;
    }

    // The edge's direction: horizontal where the luma changes most from row to row.
    float nw = lumaAt(vec2(-1.0, 1.0));
    float ne = lumaAt(vec2(1.0, 1.0));
    float sw = lumaAt(vec2(-1.0, -1.0));
    float se = lumaAt(vec2(1.0, -1.0));
    float vertical = abs(sw + nw - 2.0 * w) + 2.0 * abs(s + n - 2.0 * m) + abs(se + ne - 2.0 * e);
    float horizontal = abs(nw + ne - 2.0 * n) + 2.0 * abs(w + e - 2.0 * m) + abs(sw + se - 2.0 * s);
    bool across = vertical >= horizontal;

    // The side of the steeper change: the edge lies half a texel that way.
    float below = across ? s : w;
    float above = across ? n : e;
    float gradientBelow = below - m;
    float gradientAbove = above - m;
    bool belowSteeper = abs(gradientBelow) >= abs(gradientAbove);
    float gradient = 0.25 * max(abs(gradientBelow), abs(gradientAbove));
    float stepLength = across ? texel.y : texel.x;
    float edgeLuma;
    if (belowSteeper) {
        stepLength = -stepLength;
        edgeLuma = 0.5 * (below + m);
    } else {
        edgeLuma = 0.5 * (above + m);
    }
    vec2 onEdge = uv;
    vec2 along = across ? vec2(texel.x, 0.0) : vec2(0.0, texel.y);
    if (across) {
        onEdge.y += 0.5 * stepLength;
    } else {
        onEdge.x += 0.5 * stepLength;
    }

    // Both ends: where the luma along the edge leaves its average.
    vec2 back = onEdge - along * STEP[0];
    vec2 forth = onEdge + along * STEP[0];
    float backEnd = luma(back) - edgeLuma;
    float forthEnd = luma(forth) - edgeLuma;
    bool backFound = abs(backEnd) >= gradient;
    bool forthFound = abs(forthEnd) >= gradient;
    for (int i = 1; i < STEPS && !(backFound && forthFound); i++) {
        if (!backFound) {
            back -= along * STEP[i];
            backEnd = luma(back) - edgeLuma;
            backFound = abs(backEnd) >= gradient;
        }
        if (!forthFound) {
            forth += along * STEP[i];
            forthEnd = luma(forth) - edgeLuma;
            forthFound = abs(forthEnd) >= gradient;
        }
    }

    // Blended across the edge by the distance to the nearer end, where its luma confirms the side.
    float toBack = across ? uv.x - back.x : uv.y - back.y;
    float toForth = across ? forth.x - uv.x : forth.y - uv.y;
    bool backNearer = toBack < toForth;
    float offset = 0.5 - min(toBack, toForth) / (toBack + toForth);
    bool darker = m < edgeLuma;
    bool confirmed = ((backNearer ? backEnd : forthEnd) < 0.0) != darker;
    offset = confirmed ? offset : 0.0;

    // Sub-pixel: a thin line, brighter or darker than its surround, blended in.
    float surround = (2.0 * (n + s + e + w) + nw + ne + sw + se) / 12.0;
    float subpixel = clamp(abs(surround - m) / range, 0.0, 1.0);
    subpixel = (-2.0 * subpixel + 3.0) * subpixel * subpixel;
    offset = max(offset, subpixel * subpixel * SUBPIXEL);

    vec2 fetched = uv;
    if (across) {
        fetched.y += offset * stepLength;
    } else {
        fetched.x += offset * stepLength;
    }
    finalColor = vec4(texture(texture0, fetched).rgb, 1.0) * fragColor;
}
";

/// How the picture's edges are smoothed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Antialiasing {
    /// Hard edges.
    #[default]
    Off,
    /// FXAA, in the copy to the window.
    Fxaa,
    /// Multisampling, 4 samples a pixel.
    Msaa4,
}

/// MSAA 4×'s samples a pixel.
const MSAA4_SAMPLES: i32 = 4;

/// A post-process shader and its `sourceSize` uniform.
struct Pass {
    shader: Shader,
    source_size: i32,
}

impl Pass {
    fn load(rl: &mut RaylibHandle, thread: &RaylibThread, fragment: &str) -> Self {
        let shader = rl.load_shader_from_memory(thread, Some(SPRITE_VS), Some(fragment));
        let source_size = shader.get_shader_location("sourceSize");
        Self {
            shader,
            source_size,
        }
    }

    /// Draws `texture`'s `source` into `dest` through the shader.
    fn draw<D: RaylibDraw + RaylibShaderModeExt>(
        &mut self,
        d: &mut D,
        texture: &WeakTexture2D,
        source: Rectangle,
        dest: Rectangle,
    ) {
        let size = Vector2::new(texture.width as f32, texture.height as f32);
        self.shader.set_shader_value(self.source_size, size);
        let mut pass = d.begin_shader_mode(&mut self.shader);
        pass.draw_texture_pro(texture, source, dest, Vector2::zero(), 0.0, Color::WHITE);
    }
}

/// A render target, kept until the render size or the antialiasing changes, and the passes
/// that copy it to the window.
pub struct RenderTarget {
    target: Option<RenderTexture2D>,
    antialiasing: Antialiasing,
    /// Where the views are drawn under MSAA; `None` where the driver lacks it: then straight
    /// into `target`, without.
    msaa: Option<Multisampled>,
    /// FXAA's result before the upscale, at the render size.
    smoothed: Option<RenderTexture2D>,
    fxaa: Pass,
    upscale: Pass,
}

impl RenderTarget {
    /// The shaders; the render target itself comes with [`Self::fit`].
    pub fn new(rl: &mut RaylibHandle, thread: &RaylibThread) -> Self {
        Self {
            target: None,
            antialiasing: Antialiasing::default(),
            msaa: None,
            smoothed: None,
            fxaa: Pass::load(rl, thread, FXAA_FS),
            upscale: Pass::load(rl, thread, UPSCALE_FS),
        }
    }

    /// The render target in `size` and for `antialiasing`, made anew if either changed.
    pub fn fit(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        size: (i32, i32),
        antialiasing: Antialiasing,
    ) -> Result<(), RenderError> {
        if self.size() == Some(size) && self.antialiasing == antialiasing {
            return Ok(());
        }
        self.target = None;
        self.msaa = None;
        self.smoothed = None;
        self.antialiasing = antialiasing;
        self.target = Some(texture(rl, thread, size)?);
        match antialiasing {
            Antialiasing::Off => {}
            Antialiasing::Fxaa => self.smoothed = Some(texture(rl, thread, size)?),
            Antialiasing::Msaa4 => {
                self.msaa = Multisampled::new(size, MSAA4_SAMPLES);
                if self.msaa.is_none() {
                    log::warn!("render target: no MSAA");
                }
            }
        }
        Ok(())
    }

    /// Its size in pixels, once fitted.
    #[must_use]
    pub fn size(&self) -> Option<(i32, i32)> {
        (self.target.as_ref()).map(|target| (target.texture.width, target.texture.height))
    }

    /// Draws into the render target until [`Self::end`]: viewport and projection its own.
    pub fn begin(&self) {
        if let Some(target) = &self.target {
            // SAFETY: a loaded render texture, inside a frame's drawing.
            #[allow(unsafe_code)]
            unsafe {
                ffi::BeginTextureMode(**target);
            }
            if let Some(msaa) = &self.msaa {
                msaa.bind();
            }
        }
    }

    /// Draws into the window again.
    pub fn end(&self) {
        if let Some(target) = &self.target {
            if let Some(msaa) = &self.msaa {
                msaa.resolve(target.id);
            }
            // SAFETY: after `begin`; raylib restores the window's viewport and projection.
            #[allow(unsafe_code)]
            unsafe {
                ffi::EndTextureMode();
            }
        }
    }

    /// Copies the picture into `area` of the window: as it is at its own size, else scaled by
    /// Catmull-Rom; with FXAA, smoothed first.
    pub fn present<D: RaylibDraw + RaylibShaderModeExt>(&mut self, d: &mut D, area: Viewport) {
        let Some(target) = &self.target else { return };
        let (width, height) = (target.texture.width, target.texture.height);
        // Render textures are stored bottom up.
        let source = Rectangle::new(0.0, 0.0, width as f32, -(height as f32));
        let whole = Rectangle::new(0.0, 0.0, width as f32, height as f32);
        let dest = Rectangle::new(
            area.x as f32,
            area.y as f32,
            area.width as f32,
            area.height as f32,
        );
        let same_size = (area.width, area.height) == (width, height);

        match (&self.smoothed, same_size) {
            (Some(_), true) => self.fxaa.draw(d, target.texture(), source, dest),
            (Some(smoothed), false) => {
                // SAFETY: a loaded render texture, inside a frame's drawing; the end restores
                // the window's viewport and projection.
                #[allow(unsafe_code)]
                unsafe {
                    ffi::BeginTextureMode(**smoothed);
                }
                self.fxaa.draw(d, target.texture(), source, whole);
                #[allow(unsafe_code)]
                unsafe {
                    ffi::EndTextureMode();
                }
                self.upscale.draw(d, smoothed.texture(), source, dest);
            }
            (None, true) => {
                d.draw_texture_pro(
                    target.texture(),
                    source,
                    dest,
                    Vector2::zero(),
                    0.0,
                    Color::WHITE,
                );
            }
            (None, false) => self.upscale.draw(d, target.texture(), source, dest),
        }
    }
}

/// A render texture of `size`, bilinear for the passes' fetches (at its own size each pixel
/// lands on one texel), clamped at its borders.
fn texture(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    size: (i32, i32),
) -> Result<RenderTexture2D, RenderError> {
    let target = rl.load_render_texture(thread, size.0.max(1) as u32, size.1.max(1) as u32)?;
    let texture = target.texture();
    texture.set_texture_filter(thread, TextureFilter::TEXTURE_FILTER_BILINEAR);
    texture.set_texture_wrap(thread, TextureWrap::TEXTURE_WRAP_CLAMP);
    Ok(target)
}

/// Where a picture of `render` size shows in a `window`: as large as fits, its aspect kept,
/// centred; bars fill the rest.
#[must_use]
pub fn picture_area(render: (i32, i32), window: (i32, i32)) -> Viewport {
    let (render_w, render_h) = (i64::from(render.0.max(1)), i64::from(render.1.max(1)));
    let (window_w, window_h) = (i64::from(window.0), i64::from(window.1));
    // The side that fills: compared crosswise, in integers.
    let (width, height) = if window_w * render_h <= window_h * render_w {
        (window_w, window_w * render_h / render_w)
    } else {
        (window_h * render_w / render_h, window_h)
    };
    Viewport {
        x: ((window_w - width) / 2) as i32,
        y: ((window_h - height) / 2) as i32,
        width: width as i32,
        height: height as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: i32, height: i32) -> Viewport {
        Viewport {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_same_size_fills_the_window() {
        assert_eq!(
            picture_area((1280, 720), (1280, 720)),
            area(0, 0, 1280, 720)
        );
    }

    #[test]
    fn a_smaller_picture_is_scaled_up() {
        assert_eq!(
            picture_area((1280, 720), (3840, 2160)),
            area(0, 0, 3840, 2160)
        );
    }

    /// 4:3 on 16:9: bars left and right; 16:9 on 16:10: bars above and below.
    #[test]
    fn another_aspect_gets_bars() {
        assert_eq!(
            picture_area((1024, 768), (1920, 1080)),
            area(240, 0, 1440, 1080)
        );
        assert_eq!(
            picture_area((1920, 1080), (1920, 1200)),
            area(0, 60, 1920, 1080)
        );
    }
}
