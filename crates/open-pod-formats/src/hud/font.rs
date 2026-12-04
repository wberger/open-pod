// SPDX-License-Identifier: GPL-3.0-or-later
//! `.BP3` bitmap fonts, such as `HABILAGE.BP3`.
//!
//! Texture chapters hold the pictures; each font maps characters to rectangles on them. The HUD
//! fonts are picture sets: a character can stand for a dial or a digit.

use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey, Reader};

use crate::common::TextureChapter;
use crate::{AssetVariant, FormatError, Result};

const KEY: PbdfKey = PbdfKey(0x0FAE);
const BLOCK_SIZE: usize = 0x4000;
/// Pages are this many texels wide, palettised in every variant.
const PAGE_SIZE: usize = 256;
/// A glyph record: character, page, left, top, right, bottom.
const GLYPH_SIZE: usize = 1 + 5 * 4;
/// The RGB palette the menu fonts store before each chapter.
const MENU_PALETTE_SIZE: usize = 0x300;

/// Where a chapter's palette is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Palette {
    /// Only inside the chapter.
    InChapter,
    /// Also before it.
    BeforeChapter,
}

/// A named texture chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontChapter {
    /// Its name, such as `habille.PAG`.
    pub name: String,
    /// Its pages.
    pub chapter: TextureChapter,
}

/// A character's picture: a rectangle on a page, edges inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// The character, as stored (the game reads `@` as a space).
    pub character: u8,
    /// The page of the font's chapter.
    pub page: usize,
    /// Left edge in texels.
    pub left: i32,
    /// Top edge in texels.
    pub top: i32,
    /// Right edge in texels.
    pub right: i32,
    /// Bottom edge in texels.
    pub bottom: i32,
}

impl Glyph {
    /// Width in pixels.
    #[must_use]
    pub const fn width(&self) -> i32 {
        self.right - self.left + 1
    }

    /// Height in pixels.
    #[must_use]
    pub const fn height(&self) -> i32 {
        self.bottom - self.top + 1
    }
}

/// A font: its name, its chapter and its glyphs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    /// Its name, such as `typo025`.
    pub name: String,
    /// The chapter its glyphs lie on.
    pub chapter: String,
    /// Its glyphs.
    pub glyphs: Vec<Glyph>,
}

/// A whole font file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFile {
    /// The picture chapters.
    pub chapters: Vec<FontChapter>,
    /// The fonts.
    pub fonts: Vec<Font>,
}

impl FontFile {
    /// Decrypts and parses a file of the `HABILAGE.BP3` kind.
    pub fn from_file_bytes(bytes: &[u8]) -> Result<Self> {
        let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
        let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
        Self::parse(&mut r)
    }

    /// Decrypts and parses `FNT_MENU.BP3`, whose chapters carry a palette before them. The
    /// chapter's own palette is the same, so the first is skipped.
    pub fn from_menu_file_bytes(bytes: &[u8]) -> Result<Self> {
        let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
        let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
        Self::parse_with(&mut r, Palette::BeforeChapter)
    }

    fn parse(r: &mut Reader<'_>) -> Result<Self> {
        Self::parse_with(r, Palette::InChapter)
    }

    fn parse_with(r: &mut Reader<'_>, palette: Palette) -> Result<Self> {
        let chapter_count = r.count(4)?;
        let chapters = (0..chapter_count)
            .map(|_| {
                let name = r.pstring()?;
                if palette == Palette::BeforeChapter {
                    r.skip(MENU_PALETTE_SIZE)?;
                }
                Ok(FontChapter {
                    name,
                    chapter: TextureChapter::parse(r, AssetVariant::Software, PAGE_SIZE)?,
                })
            })
            .collect::<Result<_>>()?;

        let font_count = r.count(4)?;
        let fonts = (0..font_count)
            .map(|_| {
                let name = r.pstring()?;
                let chapter = r.pstring()?;
                let glyph_count = r.count(GLYPH_SIZE)?;
                let glyphs = (0..glyph_count)
                    .map(|_| {
                        let character = r.u8()?;
                        let page = r.i32()?;
                        Ok(Glyph {
                            character,
                            page: usize::try_from(page)
                                .map_err(|_| FormatError::invalid("glyph page", page))?,
                            left: r.i32()?,
                            top: r.i32()?,
                            right: r.i32()?,
                            bottom: r.i32()?,
                        })
                    })
                    .collect::<Result<_>>()?;
                Ok(Font {
                    name,
                    chapter,
                    glyphs,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self { chapters, fonts })
    }

    /// A font by its name, as the layout gives it.
    #[must_use]
    pub fn font(&self, name: &str) -> Option<&Font> {
        self.fonts.iter().find(|font| font.name == name)
    }

    /// A chapter by its name.
    #[must_use]
    pub fn chapter(&self, name: &str) -> Option<&TextureChapter> {
        self.chapters
            .iter()
            .find(|chapter| chapter.name == name)
            .map(|chapter| &chapter.chapter)
    }
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::{PbdfBuilder, Writer};

    use super::*;
    use crate::fixtures;

    fn file() -> Vec<u8> {
        let mut w = Writer::new();
        w.i32(1).pstring("habille.PAG");
        w.bytes(&fixtures::chapter(AssetVariant::Software, PAGE_SIZE, 1));
        w.i32(1).pstring("typo025").pstring("habille.PAG").i32(2);
        w.u8(b'@').i32(0).i32(10).i32(20).i32(17).i32(39);
        w.u8(b'1').i32(0).i32(0).i32(0).i32(32).i32(47);
        PbdfBuilder::new(KEY, BlockSize::new(BLOCK_SIZE).unwrap())
            .section(w.into_bytes())
            .build()
    }

    #[test]
    fn reads_chapters_and_glyphs() {
        let file = FontFile::from_file_bytes(&file()).unwrap();

        assert!(file.chapter("habille.PAG").is_some());
        let font = file.font("typo025").unwrap();
        assert_eq!(font.chapter, "habille.PAG");
        let space = font.glyphs[0];
        assert_eq!(
            (space.character, space.width(), space.height()),
            (b'@', 8, 20)
        );
        assert_eq!(font.glyphs[1].width(), 33);
    }
}
