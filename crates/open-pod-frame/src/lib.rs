// SPDX-License-Identifier: GPL-3.0-or-later
//! What the front end draws, without a renderer: a menu frame's images, tinted rectangles,
//! texts and pixel rows on the 640×480 screen, and how split screen shares the window. The
//! menus produce these; a renderer draws them.

use open_pod_hud::{FontId, TextSize};

/// An image at its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteDraw {
    /// Its sprite id.
    pub id: i32,
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Drawn as is, or flipped left to right.
    pub mirror: SpriteMirror,
    /// Only this part of the image, at `(x, y)`; the whole image when `None`.
    pub part: Option<Part>,
    /// Scaled to this width and height; as large as the part when `None`.
    pub size: Option<(i32, i32)>,
}

/// A rectangle of an image, in its pixels as stored (before any flip).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

/// Whether an image is flipped: the track menu's preview of a mirrored track is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpriteMirror {
    /// As is.
    #[default]
    None,
    /// Left to right.
    Horizontal,
}

/// A text standing on a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextDraw {
    /// The font.
    pub font: FontId,
    /// Full or half size.
    pub size: TextSize,
    /// Where the text starts.
    pub x: i32,
    /// The line it stands on.
    pub y: i32,
    /// The text.
    pub text: String,
    /// The glyphs' colour, multiplied: [`UNTINTED`] keeps them as drawn.
    pub tint: [u8; 3],
}

/// A [`TextDraw`]'s tint keeping the glyphs' own colours.
pub const UNTINTED: [u8; 3] = [255; 3];

/// A row of pixels filled with a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// The row.
    pub y: i32,
    /// First pixel.
    pub left: i32,
    /// Last pixel.
    pub right: i32,
    /// Its colour.
    pub color: [u8; 3],
}

/// A rectangle whose pixels keep some bits and gain others: `(pixel & keep) | add`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tint {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
    /// The bits kept of each channel.
    pub keep: [u8; 3],
    /// The bits set.
    pub add: [u8; 3],
}

/// A frame of the front end, drawn in this order: sprites, tints, texts, spans, cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuFrame {
    /// The menu: its screen file holds the images.
    pub menu: i32,
    /// The images, background first.
    pub sprites: Vec<SpriteDraw>,
    /// Tinted rectangles over the images.
    pub tints: Vec<Tint>,
    /// The texts.
    pub texts: Vec<TextDraw>,
    /// The setup graph's rows, then the focus border's pixels.
    pub spans: Vec<Span>,
    /// The glove at the pointer, once the mouse has moved.
    pub cursor: Option<TextDraw>,
}

/// How split screen's two views share the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Split {
    /// One above the other, as the original's.
    #[default]
    Horizontal,
    /// Side by side.
    Vertical,
}

/// How a race fills the window: one view, or two split as the settings say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenLayout {
    /// The whole window.
    Single,
    /// Two views.
    Split(Split),
}

impl ScreenLayout {
    /// The layout of `views` views, split as `split` when there are two.
    #[must_use]
    pub const fn of(views: usize, split: Split) -> Self {
        if views < 2 {
            Self::Single
        } else {
            Self::Split(split)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_view_takes_the_window() {
        assert_eq!(ScreenLayout::of(1, Split::Vertical), ScreenLayout::Single);
        assert_eq!(
            ScreenLayout::of(2, Split::Vertical),
            ScreenLayout::Split(Split::Vertical)
        );
    }
}
