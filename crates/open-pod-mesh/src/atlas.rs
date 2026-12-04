// SPDX-License-Identifier: GPL-3.0-or-later
use glam::Vec2;
use open_pod_formats::common::{ColorFormat, TextureChapter};

use crate::color;
use crate::{Rgba, RgbaImage};

/// Height of the white strip below the pages, used by untextured faces.
const WHITE_STRIP: usize = 4;
const WHITE: Rgba = [255, 255, 255, 255];
/// Faces address texels in a 256 × 256 page, whatever the stored page size. BV4 files keep
/// the BV3 coordinates although their pages are only 128 texels wide.
const UV_SPACE: f32 = 256.0;

/// All pages of a texture chapter in one RGBA image.
///
/// Pages are stacked vertically (page `i` occupies rows `i·size .. (i+1)·size`), followed by a
/// small white strip. One texture per car keeps the renderer side trivial: one material, and
/// colours of untextured faces come from vertex colours multiplied with white.
///
/// Every texel is opaque. The game keys out black texels only on faces with the "transparent"
/// property bit (`0x100`), and no car face sets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureAtlas {
    image: RgbaImage,
    page_size: usize,
    page_count: usize,
}

impl TextureAtlas {
    /// Builds the atlas of a chapter; `None` gives a white-only atlas (untextured cars).
    pub fn from_chapter(chapter: Option<&TextureChapter>) -> Self {
        Self::stacked(chapter, None)
    }

    /// As [`Self::from_chapter`], with `extra`'s first page after the chapter's, scaled to
    /// their size: a car's atlas with the chrome page (`DURAL`). [`Self::last_page`] is it.
    pub fn with_page(chapter: Option<&TextureChapter>, extra: &TextureChapter) -> Self {
        Self::stacked(chapter, Some(extra))
    }

    fn stacked(chapter: Option<&TextureChapter>, extra: Option<&TextureChapter>) -> Self {
        let mut pages: Vec<(usize, Vec<Rgba>)> = chapter
            .into_iter()
            .flat_map(|c| (0..c.page_count()).map(move |p| (c.page_size, page_rgba(c, p))))
            .collect();
        let size = chapter
            .map(|c| c.page_size)
            .or(extra.map(|e| e.page_size))
            .unwrap_or(1);
        if let Some(extra) = extra.filter(|e| e.page_count() > 0) {
            pages.push((extra.page_size, page_rgba(extra, 0)));
        }
        let mut image = RgbaImage::filled(size, size * pages.len() + WHITE_STRIP, WHITE);
        for (p, (from, texels)) in pages.iter().enumerate() {
            for y in 0..size {
                let row = image.row_mut(p * size + y);
                for (x, dst) in row.iter_mut().enumerate() {
                    // Nearest texel of a page of another size.
                    *dst = texels[(y * from / size) * from + x * from / size];
                }
            }
        }
        Self {
            image,
            page_size: size,
            page_count: pages.len(),
        }
    }

    /// The last page: the extra one of [`Self::with_page`].
    pub fn last_page(&self) -> Option<usize> {
        self.page_count.checked_sub(1)
    }

    /// The atlas image.
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// Number of texture pages (0 for untextured cars).
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// Normalised texture coordinates of face texel `(u, v)` (0..=255) on `page`, or `None`
    /// if the page does not exist.
    ///
    /// Coordinates address texel centres (`+ 0.5`): faces store inclusive texel ranges such
    /// as `128..=191`, and centre sampling maps exactly that range with nearest filtering.
    /// Smaller pages are addressed proportionally (see `UV_SPACE`).
    pub fn uv(&self, page: usize, [u, v]: [u32; 2]) -> Option<Vec2> {
        if page >= self.page_count {
            return None;
        }
        let in_page = |t: u32| ((t as f32).min(UV_SPACE - 1.0) + 0.5) / UV_SPACE;
        let size = self.page_size as f32;
        Some(Vec2::new(
            in_page(u),
            (page as f32 + in_page(v)) * size / self.image.height() as f32,
        ))
    }

    /// Texture coordinates of a pure white texel (for vertex-coloured faces).
    pub fn white_uv(&self) -> Vec2 {
        let y = self.image.height() as f32 - WHITE_STRIP as f32 / 2.0;
        Vec2::new(
            0.5 / self.image.width() as f32,
            y / self.image.height() as f32,
        )
    }
}

/// A page of a chapter as RGBA texels, row by row.
fn page_rgba(chapter: &TextureChapter, page: usize) -> Vec<Rgba> {
    let data = &chapter.pages[page];
    match &chapter.format {
        ColorFormat::Indexed8 { palette } => data
            .iter()
            .map(|&index| {
                let [r, g, b] = palette[usize::from(index)];
                [r, g, b, 255]
            })
            .collect(),
        ColorFormat::Rgb565 => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|texel| color::rgb565(u16::from_le_bytes(*texel)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(format: ColorFormat, page_bytes: Vec<Vec<u8>>, size: usize) -> TextureChapter {
        TextureChapter {
            regions: vec![vec![]; page_bytes.len()],
            format,
            page_size: size,
            pages: page_bytes,
        }
    }

    #[test]
    fn indexed_pages_are_stacked_and_decoded() {
        let mut palette = Box::new([[0u8; 3]; 256]);
        palette[1] = [10, 20, 30];
        palette[2] = [40, 50, 60];
        let atlas = TextureAtlas::from_chapter(Some(&chapter(
            ColorFormat::Indexed8 { palette },
            vec![vec![1; 4], vec![2; 4]],
            2,
        )));
        let image = atlas.image();
        assert_eq!((image.width(), image.height()), (2, 2 * 2 + WHITE_STRIP));
        assert_eq!(image.get(1, 1), [10, 20, 30, 255]);
        assert_eq!(image.get(0, 2), [40, 50, 60, 255]);
        assert_eq!(image.get(0, 5), WHITE);
    }

    /// The extra page stands after the chapter's, scaled to their size.
    #[test]
    fn an_extra_page_comes_last_at_the_pages_size() {
        let extra = chapter(ColorFormat::Rgb565, vec![vec![0x00, 0xF8, 0, 0]], 1);
        let atlas = TextureAtlas::with_page(
            Some(&chapter(ColorFormat::Rgb565, vec![vec![0; 8]], 2)),
            &extra,
        );
        assert_eq!(atlas.last_page(), Some(1));
        assert_eq!(atlas.image().height(), 2 * 2 + WHITE_STRIP);
        assert_eq!(atlas.image().get(1, 3), [255, 0, 0, 255]);
        assert_eq!(atlas.image().get(1, 1), [0, 0, 0, 255]);
    }

    #[test]
    fn rgb565_pages_are_decoded() {
        let atlas = TextureAtlas::from_chapter(Some(&chapter(
            ColorFormat::Rgb565,
            vec![vec![0x00, 0xF8, 0, 0]],
            1,
        )));
        assert_eq!(atlas.image().get(0, 0), [255, 0, 0, 255]);
    }

    /// Texel of the atlas image that nearest-neighbour sampling at `uv` hits.
    fn texel(atlas: &TextureAtlas, uv: Vec2) -> (usize, usize) {
        let image = atlas.image();
        (
            (uv.x * image.width() as f32) as usize,
            (uv.y * image.height() as f32) as usize,
        )
    }

    #[test]
    fn uv_addresses_texel_centres_of_the_right_page() {
        let atlas = TextureAtlas::from_chapter(Some(&chapter(
            ColorFormat::Rgb565,
            vec![vec![0; 256 * 256 * 2]; 2],
            256,
        )));
        assert_eq!(texel(&atlas, atlas.uv(0, [0, 0]).unwrap()), (0, 0));
        assert_eq!(
            texel(&atlas, atlas.uv(1, [3, 255]).unwrap()),
            (3, 256 + 255)
        );
        // Out-of-range coordinates (unused UVs of triangles) stay on their page.
        assert_eq!(texel(&atlas, atlas.uv(0, [999, 999]).unwrap()), (255, 255));
        assert_eq!(atlas.uv(2, [0, 0]), None);
        let (x, y) = texel(&atlas, atlas.white_uv());
        assert_eq!(atlas.image().get(x, y), WHITE);
    }

    #[test]
    fn small_pages_scale_the_256_texel_coordinates() {
        // BV4: 128-texel pages, same coordinates as BV3.
        let atlas = TextureAtlas::from_chapter(Some(&chapter(
            ColorFormat::Rgb565,
            vec![vec![0; 128 * 128 * 2]; 2],
            128,
        )));
        assert_eq!(texel(&atlas, atlas.uv(0, [64, 128]).unwrap()), (32, 64));
        assert_eq!(
            texel(&atlas, atlas.uv(1, [127, 191]).unwrap()),
            (63, 128 + 95)
        );
        assert_eq!(texel(&atlas, atlas.uv(1, [255, 255]).unwrap()), (127, 255));
    }

    #[test]
    fn black_texels_are_opaque() {
        let indexed = TextureAtlas::from_chapter(Some(&chapter(
            ColorFormat::Indexed8 {
                palette: Box::new([[0u8; 3]; 256]),
            },
            vec![vec![0]],
            1,
        )));
        assert_eq!(indexed.image().get(0, 0), [0, 0, 0, 255]);

        let rgb =
            TextureAtlas::from_chapter(Some(&chapter(ColorFormat::Rgb565, vec![vec![0, 0]], 1)));
        assert_eq!(rgb.image().get(0, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn untextured_atlas_is_white() {
        let atlas = TextureAtlas::from_chapter(None);
        assert_eq!(atlas.page_count(), 0);
        assert_eq!(atlas.uv(0, [0, 0]), None);
        assert_eq!(atlas.image().get(0, 0), WHITE);
    }
}
