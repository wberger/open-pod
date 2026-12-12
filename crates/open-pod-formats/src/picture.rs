// SPDX-License-Identifier: GPL-3.0-or-later
//! `.IMG` menu screens and previews.
//!
//! ```text
//! int32 count, dataSize, paletteCount
//! image[count]                16 bytes: u16 width, height, id, _; int32 offset; u16 palette, _
//! u16 palettes[paletteCount][256]   RGB555
//! u8  pixels[dataSize]        8-bit indices, or RGB555 where palette = 0xFFFF
//! ```
//!
//! OEM files have no palettes: `count, dataSize`, 12-byte entries without the palette
//! number, RGB555 pixels.

use open_pod_pbdf::Reader;

use crate::{Edition, FormatError, Result};

/// The palette number of 16-bit pictures.
const DIRECT: u16 = 0xFFFF;
const PALETTE_SIZE: usize = 256;
const IMAGE_SIZE: usize = 16;
/// OEM entries lack the palette number: every picture is 16-bit.
const OEM_IMAGE_SIZE: usize = 12;

/// A picture: its sprite id and its pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Its id: the slot it fills in the game's sprite table, before any base.
    pub id: u16,
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// The pixels, row by row.
    pub pixels: Vec<[u8; 3]>,
}

/// Parses a file of pictures.
pub fn parse(bytes: &[u8], edition: Edition) -> Result<Vec<Picture>> {
    let mut r = Reader::new(bytes);
    let entry_size = match edition {
        Edition::Oem => OEM_IMAGE_SIZE,
        Edition::Retail => IMAGE_SIZE,
    };
    let count = r.count(entry_size)?;
    let data_size = usize::try_from(r.i32()?).map_err(|_| FormatError::invalid("data size", -1))?;
    let palette_count = match edition {
        Edition::Oem => 0,
        Edition::Retail => r.count(PALETTE_SIZE * 2)?,
    };

    let headers = (0..count)
        .map(|_| {
            let width = usize::from(r.u16()?);
            let height = usize::from(r.u16()?);
            let id = r.u16()?;
            r.skip(2)?;
            let offset = usize::try_from(r.i32()?)
                .map_err(|_| FormatError::invalid("picture offset", -1))?;
            let palette = match edition {
                Edition::Oem => DIRECT,
                Edition::Retail => {
                    let palette = r.u16()?;
                    r.skip(2)?;
                    palette
                }
            };
            Ok((width, height, id, offset, palette))
        })
        .collect::<Result<Vec<_>>>()?;
    let palettes = (0..palette_count)
        .map(|_| {
            (0..PALETTE_SIZE)
                .map(|_| r.u16().map(rgb555))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let data = r.take(data_size)?;

    headers
        .into_iter()
        .map(|(width, height, id, offset, palette)| {
            let pixels = if palette == DIRECT {
                let bytes = data
                    .get(offset..offset + width * height * 2)
                    .ok_or_else(|| FormatError::invalid("picture data", id))?;
                bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&c| rgb555(u16::from_le_bytes(c)))
                    .collect()
            } else {
                let colors = palettes
                    .get(usize::from(palette))
                    .ok_or_else(|| FormatError::invalid("picture palette", palette))?;
                data.get(offset..offset + width * height)
                    .ok_or_else(|| FormatError::invalid("picture data", id))?
                    .iter()
                    .map(|&index| colors[usize::from(index)])
                    .collect()
            };
            Ok(Picture {
                id,
                width,
                height,
                pixels,
            })
        })
        .collect()
}

/// A 15-bit colour as 8 bits a channel, the low bits repeating the high ones.
pub fn rgb555(color: u16) -> [u8; 3] {
    let channel = |shift: u16| {
        let five = ((color >> shift) & 0x1F) as u8;
        (five << 3) | (five >> 2)
    };
    [channel(10), channel(5), channel(0)]
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::Writer;

    use super::*;

    #[test]
    fn reads_palettised_and_direct_pictures() {
        let mut w = Writer::new();
        w.i32(2).i32(2 + 2).i32(1);
        w.u16(2).u16(1).u16(6).u16(0).i32(0).u16(0).u16(0);
        w.u16(1).u16(1).u16(281).u16(0).i32(2).u16(DIRECT).u16(0);
        let mut palette = vec![0u16; PALETTE_SIZE];
        palette[1] = 0x7C00; // red
        for color in palette {
            w.u16(color);
        }
        w.bytes(&[1, 0]).u16(0x03E0); // red, black; green

        let pictures = parse(&w.into_bytes(), Edition::Retail).unwrap();
        assert_eq!(pictures[0].id, 6);
        assert_eq!(pictures[0].pixels, [[255, 0, 0], [0, 0, 0]]);
        assert_eq!((pictures[1].id, pictures[1].pixels[0]), (281, [0, 255, 0]));
    }

    #[test]
    fn reads_oem_pictures() {
        let mut w = Writer::new();
        w.i32(2).i32(2 * 2 + 2);
        w.u16(2).u16(1).u16(6).u16(0).i32(0);
        w.u16(1).u16(1).u16(281).u16(0).i32(4);
        w.u16(0x7C00).u16(0).u16(0x03E0); // red, black; green

        let pictures = parse(&w.into_bytes(), Edition::Oem).unwrap();
        assert_eq!(pictures[0].id, 6);
        assert_eq!(pictures[0].pixels, [[255, 0, 0], [0, 0, 0]]);
        assert_eq!((pictures[1].id, pictures[1].pixels[0]), (281, [0, 255, 0]));
    }
}
