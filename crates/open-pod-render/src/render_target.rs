// SPDX-License-Identifier: GPL-3.0-or-later
//! The picture drawn into a render target of its own, then copied to the window once a frame.
//!
//! ```text
//!  render target (render size)  ── copy, scaled, aspect kept ──▶  window: picture area, bars
//!  views: sky, track, cars                                         then the HUD, sharp
//! ```
//!
//! Drawn straight into the window, fullscreen draws into the buffer the display scans out, which
//! some GPUs keep without their memory compression: an integrated Intel GPU took the track's
//! layers twice as long there. In a render target they cost a third, the copy included.

use raylib::ffi;
use raylib::prelude::*;

use crate::{RenderError, Viewport};

/// A render target with a depth buffer, kept until the render size changes.
pub struct RenderTarget {
    target: RenderTexture2D,
}

impl RenderTarget {
    /// A render target of `size` pixels.
    pub fn new(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        size: (i32, i32),
    ) -> Result<Self, RenderError> {
        let target = rl.load_render_texture(thread, size.0 as u32, size.1 as u32)?;
        // Bilinear: smooth when scaled up; at its own size, each pixel lands on one texel.
        target
            .texture()
            .set_texture_filter(thread, TextureFilter::TEXTURE_FILTER_BILINEAR);
        Ok(Self { target })
    }

    /// The render target in `size`, made anew if it had another.
    pub fn sized(
        target: Option<Self>,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        size: (i32, i32),
    ) -> Result<Self, RenderError> {
        match target {
            Some(target) if target.size() == size => Ok(target),
            _ => Self::new(rl, thread, size),
        }
    }

    /// Its size in pixels.
    #[must_use]
    pub fn size(&self) -> (i32, i32) {
        (self.target.texture.width, self.target.texture.height)
    }

    /// Draws into the render target until [`Self::end`]: viewport and projection its own.
    pub fn begin(&self) {
        // SAFETY: a loaded render texture, inside a frame's drawing.
        #[allow(unsafe_code)]
        unsafe {
            ffi::BeginTextureMode(*self.target);
        }
    }

    /// Draws into the window again.
    pub fn end(&self) {
        // SAFETY: after `begin`; raylib restores the window's viewport and projection.
        #[allow(unsafe_code)]
        unsafe {
            ffi::EndTextureMode();
        }
    }

    /// Copies the picture into `area` of the window.
    pub fn present(&self, d: &mut impl RaylibDraw, area: Viewport) {
        let (width, height) = self.size();
        // Render textures are stored bottom up.
        let source = Rectangle::new(0.0, 0.0, width as f32, -(height as f32));
        let dest = Rectangle::new(
            area.x as f32,
            area.y as f32,
            area.width as f32,
            area.height as f32,
        );
        d.draw_texture_pro(
            self.target.texture(),
            source,
            dest,
            Vector2::zero(),
            0.0,
            Color::WHITE,
        );
    }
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
