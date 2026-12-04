// SPDX-License-Identifier: GPL-3.0-or-later
//! Stray stripes in the menu fonts' glyphs, cleared.
//!
//! `FNT_MENU.BP3`'s large font (`Typo042`) has an opaque column at the right edge of its 'h' and
//! 'x', apart from the letter, so a thin line follows them ("Graph|ics"; the original draws it
//! too). A glyph's last column is cleared when it is opaque over more than half its height
//! and the column before it is empty: a letter's own stroke (Typo041's ']') touches it.
//!
//! ```text
//!   ....####......#      ....####.......
//!   ....#######...#  ->  ....#######....
//!   ....###..###..#      ....###..###...
//! ```

use open_pod_formats::common::TextureChapter;
use open_pod_formats::hud::{FontFile, Glyph};

/// The palette index drawn as transparent.
const TRANSPARENT: u8 = 0;

/// Clears every font's glyphs' stray stripes.
pub(crate) fn clear(file: &mut FontFile) {
    for font in &file.fonts {
        let Some(chapter) = file
            .chapters
            .iter_mut()
            .find(|c| c.name.eq_ignore_ascii_case(&font.chapter))
        else {
            continue;
        };
        for glyph in &font.glyphs {
            clear_glyph(&mut chapter.chapter, glyph);
        }
    }
}

fn clear_glyph(chapter: &mut TextureChapter, glyph: &Glyph) {
    let size = chapter.page_size;
    let Some(page) = chapter.pages.get_mut(glyph.page) else {
        return;
    };
    let rows = || (glyph.top..=glyph.bottom).filter_map(|y| usize::try_from(y).ok());
    let texel = |y: usize, x: i32| usize::try_from(x).ok().map(|x| y * size + x);
    let opaque = |page: &[u8], x: i32| {
        rows()
            .filter_map(|y| texel(y, x))
            .filter(|&i| page.get(i).is_some_and(|&t| t != TRANSPARENT))
            .count()
    };
    let stripe = opaque(page, glyph.right);
    let height = usize::try_from(glyph.height()).unwrap_or(0);
    if stripe * 2 <= height || opaque(page, glyph.right - 1) > 0 {
        return;
    }
    for i in rows().filter_map(|y| texel(y, glyph.right)) {
        if let Some(t) = page.get_mut(i) {
            *t = TRANSPARENT;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4×4 page: a glyph 0..=3 with its letter in column 1.
    fn page(last: [u8; 4], before: u8) -> Vec<u8> {
        (0..4).flat_map(|y| [0, 9, before, last[y]]).collect()
    }

    fn cleared(page: Vec<u8>) -> Vec<u8> {
        let mut chapter = TextureChapter {
            regions: Vec::new(),
            format: open_pod_formats::common::ColorFormat::Rgb565,
            page_size: 4,
            pages: vec![page],
        };
        let glyph = Glyph {
            character: b'h',
            page: 0,
            left: 0,
            top: 0,
            right: 3,
            bottom: 3,
        };
        clear_glyph(&mut chapter, &glyph);
        chapter.pages.remove(0)
    }

    #[test]
    fn a_detached_stripe_is_cleared() {
        assert_eq!(cleared(page([5; 4], 0)), page([0; 4], 0));
    }

    #[test]
    fn a_stroke_touching_the_letter_stays() {
        assert_eq!(cleared(page([5; 4], 9)), page([5; 4], 9));
    }

    #[test]
    fn a_few_texels_stay() {
        assert_eq!(cleared(page([5, 0, 0, 0], 0)), page([5, 0, 0, 0], 0));
    }
}
