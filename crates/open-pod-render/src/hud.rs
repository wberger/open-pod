// SPDX-License-Identifier: GPL-3.0-or-later
//! The HUD on screen: glyph pages as textures, text draws as scaled quads.
//!
//! The layout is 640×480, a split view's 640×240. It is scaled to fit its view, so a pixel
//! stays square, and each text keeps to its edge or the middle on a wider view, to the top or
//! the bottom on a taller one (`TextDraw::anchor`, `TextDraw::edge`):
//!
//! ```text
//! 4:3     |dial    total    laps|
//! 16:9    |dial       total       laps|
//! ```

use std::collections::HashMap;

use open_pod_formats::common::ColorFormat;
use open_pod_formats::hud::FontFile;
use open_pod_hud::{
    Anchor, Edge, FontId, HudFonts, HudFrame, LAYOUT_WIDTH, OPAQUE, Seat, TextSize,
};
use open_pod_mesh::RgbaImage;
use raylib::prelude::*;

use crate::{Filtering, GpuTexture, RenderError, SpriteShader, Viewport};

/// Palette index 0 is transparent.
const TRANSPARENT: u8 = 0;

/// Glyph pages by chapter name, in page order.
type Pages = HashMap<String, Vec<GpuTexture>>;

/// The HUD's glyph pages in GPU memory.
pub struct GpuHud {
    pages: Pages,
    sprites: SpriteShader,
}

impl GpuHud {
    /// Uploads every page of the font file: crisp, as the game blits them.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        file: &FontFile,
    ) -> Result<Self, RenderError> {
        let mut pages = HashMap::new();
        for chapter in &file.chapters {
            let ColorFormat::Indexed8 { palette } = &chapter.chapter.format else {
                continue;
            };
            let size = chapter.chapter.page_size;
            let mut textures = Vec::with_capacity(chapter.chapter.pages.len());
            for page in &chapter.chapter.pages {
                let mut image = RgbaImage::filled(size, size, [0; 4]);
                for (y, row) in page.chunks_exact(size).enumerate() {
                    for (pixel, &texel) in image.row_mut(y).iter_mut().zip(row) {
                        let [r, g, b] = palette[usize::from(texel)];
                        let alpha = if texel == TRANSPARENT { 0 } else { OPAQUE };
                        *pixel = [r, g, b, alpha];
                    }
                }
                let texture = GpuTexture::upload(rl, thread, &image, Filtering::Nearest)?;
                textures.push(texture);
            }
            pages.insert(chapter.name.clone(), textures);
        }
        Ok(Self {
            pages,
            sprites: SpriteShader::load(rl, thread),
        })
    }

    /// Draws a frame of a seat's layout into a view: the map's lines, then the
    /// texts.
    pub fn draw(
        &mut self,
        d: &mut (impl RaylibDraw + RaylibShaderModeExt),
        view: Viewport,
        seat: Seat,
        fonts: &HudFonts,
        frame: &HudFrame,
    ) {
        let (left, top) = (view.x as f32, view.y as f32);
        let scale = scale(view, seat);
        let mut d = self.sprites.begin(d);

        // The map sits at the left; a line is a layout pixel thick, as Glide's.
        let at = |(x, y): (i32, i32)| Vector2::new(left + x as f32 * scale, top + y as f32 * scale);
        for line in &frame.lines {
            let [r, g, b] = line.color;
            d.draw_line_ex(
                at(line.from),
                at(line.to),
                scale,
                Color::new(r, g, b, OPAQUE),
            );
        }

        for text in &frame.texts {
            let tint = Color::new(OPAQUE, OPAQUE, OPAQUE, text.opacity);
            let text_at = (text.font, text.x, text.y, text.size);
            let offset = placement(view, seat, (text.anchor, text.edge));
            draw_glyphs(
                &self.pages,
                &mut d,
                fonts,
                text_at,
                &text.text,
                offset,
                tint,
            );
        }
    }

    /// Draws a text standing on `(x, y)` of the layout, placed on the screen at
    /// `offset + layout · scale`.
    pub fn draw_text(
        &mut self,
        d: &mut (impl RaylibDraw + RaylibShaderModeExt),
        fonts: &HudFonts,
        at: (FontId, i32, i32, TextSize),
        text: &[u8],
        offset: (f32, f32, f32),
        tint: Color,
    ) {
        let mut d = self.sprites.begin(d);
        draw_glyphs(&self.pages, &mut d, fonts, at, text, offset, tint);
    }

    /// As [`Self::draw_text`], within a [`SpriteShader`]'s mode already begun.
    pub(crate) fn draw_text_shaded(
        &self,
        d: &mut impl RaylibDraw,
        fonts: &HudFonts,
        at: (FontId, i32, i32, TextSize),
        text: &[u8],
        offset: (f32, f32, f32),
        tint: Color,
    ) {
        draw_glyphs(&self.pages, d, fonts, at, text, offset, tint);
    }
}

/// [`GpuHud::draw_text`]'s glyphs, with whatever shader is on.
fn draw_glyphs(
    pages: &Pages,
    d: &mut impl RaylibDraw,
    fonts: &HudFonts,
    (font, x, y, size): (FontId, i32, i32, TextSize),
    text: &[u8],
    (left, top, scale): (f32, f32, f32),
    tint: Color,
) {
    {
        let Some(chapter) = pages.get(&fonts.get(font).chapter) else {
            return;
        };
        for placed in fonts.place(font, x, y, text, size) {
            let Some(page) = chapter.get(placed.glyph.page) else {
                continue;
            };
            let glyph = placed.glyph;
            let source = Rectangle::new(
                glyph.left as f32,
                glyph.top as f32,
                glyph.width() as f32,
                glyph.height() as f32,
            );
            let target = Rectangle::new(
                left + placed.x as f32 * scale,
                top + placed.y as f32 * scale,
                placed.width as f32 * scale,
                placed.height as f32 * scale,
            );
            d.draw_texture_pro(page.raw(), source, target, Vector2::zero(), 0.0, tint);
        }
    }
}

/// Layout pixels to screen pixels in a view, for texts placed from the view's corner.
#[must_use]
pub fn layout_scale(view: Viewport, seat: Seat) -> f32 {
    scale(view, seat)
}

/// The layout's scale in a view: by the view's height, as far as the layout squeezed to its
/// least width fits the view's width. Each text keeps to its anchor's edge, so a layout wider
/// than the view brings its corners together.
fn scale(view: Viewport, seat: Seat) -> f32 {
    let by_height = view.height as f32 / seat.layout_height() as f32;
    by_height.min(view.width as f32 / seat.least_width() as f32)
}

/// Where a text's layout lands in a view: `screen = offset + layout · scale`, as
/// `(offset x, offset y, scale)`.
fn placement(view: Viewport, seat: Seat, (anchor, edge): (Anchor, Edge)) -> (f32, f32, f32) {
    let (left, top) = (view.x as f32, view.y as f32);
    let (width, height) = (view.width as f32, view.height as f32);
    let scale = scale(view, seat);
    let layout_height = seat.layout_height() as f32;
    if edge == Edge::Middle {
        // The layout's middle on the view's, no wider for the view than the layout.
        let scale = scale.min(width / LAYOUT_WIDTH as f32);
        let x = left + width / 2.0 - LAYOUT_WIDTH as f32 / 2.0 * scale;
        let y = top + height / 2.0 - layout_height / 2.0 * scale;
        return (x, y, scale);
    }
    // What the view has beyond the layout: below 0 the corners come together.
    let spare = width - LAYOUT_WIDTH as f32 * scale;
    let spare_below = height - layout_height * scale;
    let shift = match anchor {
        Anchor::Left => 0.0,
        Anchor::Centre => spare / 2.0,
        Anchor::Right => spare,
    };
    let below = match edge {
        Edge::Top | Edge::Middle => 0.0,
        Edge::Bottom => spare_below,
    };
    (left + shift, top + below, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(width: i32, height: i32) -> Viewport {
        Viewport {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    /// Alone and top / bottom the whole layout fits; side by side its corners come
    /// together, so it grows with the view's height up to its least width.
    #[test]
    fn the_hud_fills_its_view() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(close(scale(view(1280, 800), Seat::Alone), 800.0 / 480.0));
        assert!(close(scale(view(800, 800), Seat::Alone), 800.0 / 640.0));
        assert!(close(
            scale(view(1280, 400), Seat::SplitFirst),
            400.0 / 240.0
        ));
        assert!(close(
            scale(view(640, 800), Seat::SplitSecond),
            640.0 / 400.0
        ));
        assert!(close(
            scale(view(960, 1080), Seat::SplitFirst),
            960.0 / 400.0
        ));
    }

    /// The middle's messages: the layout's middle on the view's, as wide for a side-by-side
    /// view as alone for the screen; alone as the rest.
    #[test]
    fn the_middle_keeps_to_the_view() {
        let close =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        let middle = (Anchor::Centre, Edge::Middle);
        let land = |view: Viewport, seat: Seat| {
            let (x, y, scale) = placement(view, seat, middle);
            let centre = (LAYOUT_WIDTH as f32 / 2.0, seat.layout_height() as f32 / 2.0);
            ((x + centre.0 * scale, y + centre.1 * scale), scale)
        };

        let (at, scale) = land(view(960, 1080), Seat::SplitFirst);
        assert!(close(at, (480.0, 540.0)), "{at:?}");
        assert!((scale - 960.0 / 640.0).abs() < 1e-4, "{scale}");

        let (at, scale) = land(view(1920, 1080), Seat::Alone);
        assert!(close(at, (960.0, 540.0)), "{at:?}");
        assert!((scale - 1080.0 / 480.0).abs() < 1e-4, "{scale}");
    }
}
