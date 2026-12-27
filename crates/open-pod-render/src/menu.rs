// SPDX-License-Identifier: GPL-3.0-or-later
//! The front end on screen: a menu frame's images, texts and graph rows on the 640×480
//! screen, scaled to the window's height and centred.

use std::collections::HashMap;

use open_pod_formats::hud::FontFile;
use open_pod_formats::image::MenuImage;
use open_pod_formats::menu;
use open_pod_frame::{MenuFrame, Part, SpriteDraw, SpriteMirror, Tint};
use open_pod_hud::{HudFonts, OPAQUE};
use open_pod_mesh::RgbaImage;
use raylib::prelude::*;

use crate::{Filtering, GpuHud, GpuTexture, RenderError, SpriteShader};

const SCREEN_WIDTH: f32 = menu::SCREEN_WIDTH as f32;
const SCREEN_HEIGHT: f32 = menu::SCREEN_HEIGHT as f32;

/// The front end's images and glyph pages in GPU memory.
pub struct GpuMenu {
    glyphs: GpuHud,
    /// Track and car previews by sprite id: they stay loaded.
    previews: HashMap<i32, GpuTexture>,
    /// The current menu's screen file: its id and images.
    screen: Option<(i32, HashMap<i32, GpuTexture>)>,
    sprites: SpriteShader,
}

impl GpuMenu {
    /// Uploads the menu fonts and the previews, each at its sprite id.
    pub fn upload<'a>(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        fonts: &FontFile,
        previews: impl IntoIterator<Item = (i32, &'a MenuImage)>,
    ) -> Result<Self, RenderError> {
        let previews = previews
            .into_iter()
            .map(|(id, image)| Ok((id, texture(rl, thread, image)?)))
            .collect::<Result<_, RenderError>>()?;
        Ok(Self {
            glyphs: GpuHud::upload(rl, thread, fonts)?,
            previews,
            screen: None,
            sprites: SpriteShader::load(rl, thread),
        })
    }

    /// The menu whose screen is loaded.
    #[must_use]
    pub fn screen(&self) -> Option<i32> {
        self.screen.as_ref().map(|(menu, _)| *menu)
    }

    /// Loads a menu's screen file, replacing the last.
    pub fn set_screen(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        menu: i32,
        images: &[MenuImage],
    ) -> Result<(), RenderError> {
        let textures = images
            .iter()
            .map(|image| Ok((i32::from(image.id), texture(rl, thread, image)?)))
            .collect::<Result<_, RenderError>>()?;
        self.screen = Some((menu, textures));
        Ok(())
    }

    /// Draws a frame on a screen of `(width, height)` pixels.
    pub fn draw(
        &mut self,
        d: &mut (impl RaylibDraw + RaylibBlendModeExt + RaylibShaderModeExt),
        (width, height): (i32, i32),
        fonts: &HudFonts,
        frame: &MenuFrame,
    ) {
        let d = &mut self.sprites.begin(d);
        let (left, top, scale) = layout((width, height));
        let white = Color::new(OPAQUE, OPAQUE, OPAQUE, OPAQUE);

        // A sprite of the screen file first, as the menu's ids are; previews otherwise.
        let screen = self.screen.as_ref().map(|(_, textures)| textures);
        for sprite in &frame.sprites {
            let Some(texture) = screen
                .and_then(|textures| textures.get(&sprite.id))
                .or_else(|| self.previews.get(&sprite.id))
            else {
                continue;
            };
            let raw = texture.raw();
            let (source, target) =
                sprite_rects(sprite, (raw.width, raw.height), (left, top, scale));
            d.draw_texture_pro(raw, source, target, Vector2::zero(), 0.0, white);
        }

        draw_tints(d, &frame.tints, (left, top, scale));

        for text in &frame.texts {
            let at = (text.font, text.x, text.y, text.size);
            let [r, g, b] = text.tint;
            self.glyphs.draw_text_shaded(
                d,
                fonts,
                at,
                text.text.as_bytes(),
                (left, top, scale),
                Color::new(r, g, b, OPAQUE),
            );
        }

        for span in &frame.spans {
            let [r, g, b] = span.color;
            d.draw_rectangle_rec(
                Rectangle::new(
                    left + span.left as f32 * scale,
                    top + span.y as f32 * scale,
                    (span.right - span.left + 1) as f32 * scale,
                    scale,
                ),
                Color::new(r, g, b, OPAQUE),
            );
        }

        if let Some(cursor) = &frame.cursor {
            let at = (cursor.font, cursor.x, cursor.y, cursor.size);
            self.glyphs.draw_text_shaded(
                d,
                fonts,
                at,
                cursor.text.as_bytes(),
                (left, top, scale),
                white,
            );
        }
    }
}

/// Where a sprite comes from in its texture of `size`, and where it goes on screen, placed by
/// `(left, top, scale)`.
fn sprite_rects(
    sprite: &SpriteDraw,
    (raw_width, raw_height): (i32, i32),
    (left, top, scale): (f32, f32, f32),
) -> (Rectangle, Rectangle) {
    let part = sprite.part.unwrap_or(Part {
        x: 0,
        y: 0,
        width: raw_width,
        height: raw_height,
    });
    // A negative width flips the part left to right.
    let width = match sprite.mirror {
        SpriteMirror::None => part.width as f32,
        SpriteMirror::Horizontal => -(part.width as f32),
    };
    let source = Rectangle::new(part.x as f32, part.y as f32, width, part.height as f32);
    let (to_width, to_height) = sprite.size.unwrap_or((part.width, part.height));
    let target = Rectangle::new(
        left + sprite.x as f32 * scale,
        top + sprite.y as f32 * scale,
        to_width as f32 * scale,
        to_height as f32 * scale,
    );
    (source, target)
}

/// A tint keeps some bits of each pixel and sets others: approximated by multiplying by the kept
/// bits, then adding the set ones.
fn draw_tints(
    d: &mut impl RaylibBlendModeExt,
    tints: &[Tint],
    (left, top, scale): (f32, f32, f32),
) {
    let rect = |tint: &Tint| {
        Rectangle::new(
            left + tint.left as f32 * scale,
            top + tint.top as f32 * scale,
            tint.width as f32 * scale,
            tint.height as f32 * scale,
        )
    };
    let solid = |[red, green, blue]: [u8; 3]| Color::new(red, green, blue, OPAQUE);
    for tint in tints {
        let mut multiplied = d.begin_blend_mode(BlendMode::BLEND_MULTIPLIED);
        multiplied.draw_rectangle_rec(rect(tint), solid(tint.keep));
        drop(multiplied);
        let mut added = d.begin_blend_mode(BlendMode::BLEND_ADDITIVE);
        added.draw_rectangle_rec(rect(tint), solid(tint.add));
    }
}

/// An image as a crisp texture: the game blits them unscaled.
fn texture(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    source: &MenuImage,
) -> Result<GpuTexture, RenderError> {
    let mut image = RgbaImage::filled(source.width, source.height, [0; 4]);
    if source.width > 0 {
        for (y, row) in source.pixels.chunks_exact(source.width).enumerate() {
            for (pixel, &[r, g, b]) in image.row_mut(y).iter_mut().zip(row) {
                *pixel = [r, g, b, OPAQUE];
            }
        }
    }
    GpuTexture::upload(rl, thread, &image, Filtering::Nearest)
}

/// Where the 640×480 menu stands on a screen: its left and top edges and its scale, the
/// height or width filled, centred.
fn layout((width, height): (i32, i32)) -> (f32, f32, f32) {
    let scale = (width as f32 / SCREEN_WIDTH).min(height as f32 / SCREEN_HEIGHT);
    let left = (width as f32 - SCREEN_WIDTH * scale) / 2.0;
    let top = (height as f32 - SCREEN_HEIGHT * scale) / 2.0;
    (left, top, scale)
}

/// Where a menu rectangle lands on a screen of `screen` pixels: for a 3-D view drawn into it.
#[must_use]
pub fn menu_viewport(screen: (i32, i32), frame: &open_pod_formats::menu::Frame) -> crate::Viewport {
    let (left, top, scale) = layout(screen);
    let at = |x: i32, from: f32| (from + x as f32 * scale).round() as i32;
    let (x, y) = (at(frame.left, left), at(frame.top, top));
    crate::Viewport {
        x,
        y,
        width: at(frame.right, left) - x,
        height: at(frame.bottom, top) - y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1280×800 window: the menu twice and a bit as large, centred across.
    #[test]
    fn a_menu_rectangle_lands_scaled_and_centred() {
        let frame = open_pod_formats::menu::Frame {
            top: 0,
            bottom: 480,
            left: 0,
            right: 640,
        };
        let viewport = menu_viewport((1280, 800), &frame);
        assert_eq!(
            (viewport.x, viewport.y, viewport.width, viewport.height),
            (107, 0, 1066, 800)
        );
        let half = open_pod_formats::menu::Frame { left: 320, ..frame };
        assert_eq!(menu_viewport((640, 480), &half).x, 320);
    }
}
