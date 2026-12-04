// SPDX-License-Identifier: GPL-3.0-or-later
//! The HUD fonts: glyph metrics, measuring and placing text.

use open_pod_formats::hud::{FontFile, Glyph};

/// The loader reads this character as a space.
const SPACE_STAND_IN: u8 = b'@';

/// How large text is drawn: the blitter's alignment argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSize {
    /// Glyphs as they are, standing on the line.
    Full,
    /// Half size, centred on the line (`align = 1`).
    Half,
}

impl TextSize {
    /// The size of a layout parameter; the game mirrors negative values.
    #[must_use]
    pub fn from_param(param: i32) -> Self {
        if param.abs() == 1 {
            Self::Half
        } else {
            Self::Full
        }
    }

    const fn shift(self) -> u32 {
        match self {
            Self::Full => 0,
            Self::Half => 1,
        }
    }
}

/// A font of the HUD, its glyphs by character.
#[derive(Clone, Debug)]
pub struct HudFont {
    /// Its name, such as `typo025`.
    pub name: String,
    /// The texture chapter of its glyphs.
    pub chapter: String,
    glyphs: Vec<Option<Glyph>>,
}

impl HudFont {
    /// The glyph of a character, if the font has one.
    #[must_use]
    pub fn glyph(&self, character: u8) -> Option<&Glyph> {
        self.glyphs[usize::from(character)].as_ref()
    }

    /// Width and height of a text: widths add up, the tallest glyph counts.
    #[must_use]
    pub fn measure(&self, text: &[u8], size: TextSize) -> (i32, i32) {
        text.iter()
            .filter_map(|&c| self.glyph(c))
            .fold((0, 0), |(w, h), glyph| {
                (
                    w + (glyph.width() >> size.shift()),
                    h.max(glyph.height() >> size.shift()),
                )
            })
    }
}

/// Where one glyph goes on the 640×480 layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedGlyph {
    /// The glyph: page and rectangle.
    pub glyph: Glyph,
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Drawn width.
    pub width: i32,
    /// Drawn height.
    pub height: i32,
}

/// The fonts by index.
#[derive(Clone, Debug)]
pub struct HudFonts {
    fonts: Vec<HudFont>,
}

/// A font, by its place in [`HudFonts`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub usize);

impl HudFonts {
    /// The fonts of a font file.
    #[must_use]
    pub fn new(file: &FontFile) -> Self {
        let fonts = file
            .fonts
            .iter()
            .map(|font| {
                let mut glyphs = vec![None; 256];
                for glyph in &font.glyphs {
                    let c = if glyph.character == SPACE_STAND_IN {
                        b' '
                    } else {
                        glyph.character
                    };
                    glyphs[usize::from(c)] = Some(*glyph);
                }
                // The chapter as the file names it. Chapter names are file names (`Gothic3.pag`),
                // and `FNT_MENU.BP3`'s fonts write them in another case: on Windows, where the
                // game was built, file names match whatever their case.
                let chapter = file
                    .chapters
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(&font.chapter))
                    .map_or_else(|| font.chapter.clone(), |c| c.name.clone());
                HudFont {
                    name: font.name.clone(),
                    chapter,
                    glyphs,
                }
            })
            .collect();
        Self { fonts }
    }

    /// A font by name.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<FontId> {
        self.fonts
            .iter()
            .position(|font| font.name == name)
            .map(FontId)
    }

    /// A font.
    #[must_use]
    pub fn get(&self, id: FontId) -> &HudFont {
        &self.fonts[id.0]
    }

    /// The glyphs of a text from `(x, y)`, as the blitter places them: a full-size glyph
    /// stands on `y`, a half-size one is centred on it; characters without a glyph are
    /// skipped and take no room.
    pub fn place<'a>(
        &'a self,
        font: FontId,
        x: i32,
        y: i32,
        text: &'a [u8],
        size: TextSize,
    ) -> impl Iterator<Item = PlacedGlyph> + 'a {
        let font = self.get(font);
        let mut pen = x;
        text.iter().filter_map(move |&c| {
            let glyph = *font.glyph(c)?;
            let (width, height) = (glyph.width(), glyph.height());
            let placed = match size {
                TextSize::Full => PlacedGlyph {
                    glyph,
                    x: pen,
                    y: y - height,
                    width,
                    height,
                },
                TextSize::Half => PlacedGlyph {
                    glyph,
                    x: pen,
                    y: y - height / 2,
                    width: width / 2,
                    height: height / 2,
                },
            };
            pen += placed.width;
            Some(placed)
        })
    }
}
