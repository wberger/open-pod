// SPDX-License-Identifier: GPL-3.0-or-later
//! `CHROME.CH3` / `.CH4`: the chrome page, an environment map that the `DURAL` code's chrome faces
//! show.

use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey};

use crate::common::TextureChapter;
use crate::{AssetVariant, FormatError, Result};

const KEY: PbdfKey = PbdfKey(0x0DD6);
const BLOCK_SIZE: usize = 0x4000;

/// The chrome page's chapter: 256 texels in the `.CH3`, 128 in the `.CH4`, as a car's.
pub fn from_file_bytes(bytes: &[u8], variant: AssetVariant) -> Result<TextureChapter> {
    let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
    let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
    TextureChapter::parse(&mut r, variant, variant.object_page_size())
}
