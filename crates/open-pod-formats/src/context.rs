// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_pbdf::Reader;

use crate::Result;

/// Which renderer generation an asset file targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AssetVariant {
    /// Software renderer (PODMMX): `.BL3`, `.BV3`, `.CH3` — 8-bit palettised textures.
    #[default]
    Software,
    /// 3dfx / Direct3D builds: `.BL4`, `.BV4`, `.CH4` — 16-bit RGB565 textures, no palette.
    Voodoo,
}

impl AssetVariant {
    /// File-name suffix digit used by this variant (`3` or `4`).
    pub const fn digit(self) -> char {
        match self {
            Self::Software => '3',
            Self::Voodoo => '4',
        }
    }

    /// Texture page side length for objects (cars, decor, sky).
    ///
    /// Track route textures are 256 in both variants; see `TextureChapter::parse`.
    pub const fn object_page_size(self) -> usize {
        match self {
            Self::Software => 256,
            Self::Voodoo => 128,
        }
    }
}

/// Information that influences how a structure is parsed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParseContext {
    /// Asset generation of the file being parsed.
    pub variant: AssetVariant,
}

impl ParseContext {
    /// Creates a context for the given variant.
    pub const fn new(variant: AssetVariant) -> Self {
        Self { variant }
    }
}

/// A structure that can be read from a decrypted POD data stream.
pub trait Parse: Sized {
    /// Parses one value at the reader's position and advances past it.
    fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self>;
}
