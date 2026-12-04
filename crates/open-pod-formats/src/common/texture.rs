// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_pbdf::Reader;

use crate::{AssetVariant, FormatError, Result};

/// A 256-entry RGB palette (8 bits per channel).
pub type Palette = [[u8; 3]; 256];

/// Pixel encoding of a texture chapter's pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorFormat {
    /// One byte per texel, indexing the chapter palette (software renderer).
    Indexed8 {
        /// The chapter palette.
        palette: Box<Palette>,
    },
    /// Two bytes per texel, little-endian RGB565 (3dfx renderer).
    Rgb565,
}

impl ColorFormat {
    /// Bytes per texel.
    pub const fn bytes_per_texel(&self) -> usize {
        match self {
            Self::Indexed8 { .. } => 1,
            Self::Rgb565 => 2,
        }
    }
}

/// A named rectangle on a texture page (the original `.tga` the region came from).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureRegion {
    /// Source image name, e.g. `sky.tga`.
    pub name: String,
    /// Left edge in texels.
    pub left: i32,
    /// Top edge in texels.
    pub top: i32,
    /// Right edge in texels (inclusive).
    pub right: i32,
    /// Bottom edge in texels (inclusive).
    pub bottom: i32,
    /// Index field (purpose unknown, usually 1).
    pub index: i32,
}

/// A set of square texture pages with optional palette (`.chp` + `.pls` + `.pag`).
///
/// Faces reference a page by index and address texels in page
/// coordinates (`0..size`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureChapter {
    /// Region descriptors per page.
    pub regions: Vec<Vec<TextureRegion>>,
    /// Pixel encoding.
    pub format: ColorFormat,
    /// Side length of every page in texels.
    pub page_size: usize,
    /// Raw page data, `page_size² × bytes_per_texel` bytes each.
    pub pages: Vec<Vec<u8>>,
}

impl TextureChapter {
    /// Parses a chapter whose pages are `page_size` texels wide.
    ///
    /// The page size is a parameter because it depends on the chapter's role, not just on
    /// the file variant (track routes use 256 even in 3dfx files).
    pub fn parse(r: &mut Reader<'_>, variant: AssetVariant, page_size: usize) -> Result<Self> {
        const REGION_SIZE: usize = 32 + 5 * 4;
        let page_count = r.count(4)?;
        // Stored palette count, always 1; the game overwrites it with 1 after reading.
        let _palette_count = r.i32()?;
        let regions = (0..page_count)
            .map(|_| {
                let n = r.count(REGION_SIZE)?;
                (0..n)
                    .map(|_| {
                        Ok(TextureRegion {
                            name: r.fixed_string(32)?,
                            left: r.i32()?,
                            top: r.i32()?,
                            right: r.i32()?,
                            bottom: r.i32()?,
                            index: r.i32()?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        let format = match variant {
            AssetVariant::Software => {
                let mut palette = Box::new([[0u8; 3]; 256]);
                for entry in &mut *palette {
                    *entry = r.array()?;
                }
                ColorFormat::Indexed8 { palette }
            }
            AssetVariant::Voodoo => ColorFormat::Rgb565,
        };
        let page_bytes = page_size * page_size * format.bytes_per_texel();
        let pages = (0..page_count)
            .map(|_| r.bytes(page_bytes))
            .collect::<Result<Vec<_>, _>>()?;
        if page_size == 0 {
            return Err(FormatError::invalid("texture page size", 0));
        }
        Ok(Self {
            regions,
            format,
            page_size,
            pages,
        })
    }

    /// Number of pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn parses_indexed_chapter_with_palette() {
        let bytes = fixtures::chapter(AssetVariant::Software, 4, 2);
        let mut r = Reader::new(&bytes);
        let chapter = TextureChapter::parse(&mut r, AssetVariant::Software, 4).unwrap();
        assert_eq!(chapter.page_count(), 2);
        assert_eq!(chapter.regions[0][0].name, "page0.tga");
        assert_eq!(chapter.pages[1].len(), 16);
        let ColorFormat::Indexed8 { palette } = &chapter.format else {
            panic!("expected palette")
        };
        assert_eq!(palette[1], [1, 2, 3]);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn parses_rgb565_chapter_without_palette() {
        let bytes = fixtures::chapter(AssetVariant::Voodoo, 4, 1);
        let mut r = Reader::new(&bytes);
        let chapter = TextureChapter::parse(&mut r, AssetVariant::Voodoo, 4).unwrap();
        assert_eq!(chapter.format, ColorFormat::Rgb565);
        assert_eq!(chapter.pages[0].len(), 32);
        assert_eq!(r.remaining(), 0);
    }
}
