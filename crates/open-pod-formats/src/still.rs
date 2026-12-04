// SPDX-License-Identifier: GPL-3.0-or-later
//! The films' still pictures (§6): a `.BBM` still and the credits' pages in `CREDITS.BVB`, both
//! Windows DIBs in a PBDF file.
//!
//! ```text
//! .BBM: u32 milliseconds, u8 background, DIB
//! .BVB: u32 count, count × { pstring name, DIB unless name = "NEANT", u32 end frame }
//! DIB:  u32 size, BITMAPINFOHEADER, palette (8-bit), rows bottom-up, each padded to 4 bytes
//! ```

use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey, Reader};

use crate::{FormatError, Result};

const KEY: PbdfKey = PbdfKey(0x0F3A);
const BLOCK_SIZE: usize = 0x2000;
/// A page without a picture.
const NO_PICTURE: &str = "NEANT";
const HEADER_SIZE: usize = 40;
/// `biClrUsed` in the header.
const COLOURS_USED: usize = 32;
/// A page without a picture: its name and end frame.
const SMALLEST_PAGE: usize = 5;
const FULL_PALETTE: usize = 256;
const ROW_ALIGN: usize = 4;

/// A DIB's pixels, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bitmap {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// The pixels, row by row.
    pub pixels: Vec<[u8; 3]>,
}

/// A `.BBM` still.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Still {
    /// How long it shows.
    pub milliseconds: u32,
    /// The flag choosing a white or a black background *(which is which: not traced)*.
    pub background: u8,
    /// The picture.
    pub bitmap: Bitmap,
}

/// A credits page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreditPage {
    /// Its picture, if any.
    pub bitmap: Option<Bitmap>,
    /// The film frame that ends it when the film has sound.
    pub end_frame: u32,
}

/// Parses a `.BBM` file.
pub fn parse_still(bytes: &[u8]) -> Result<Still> {
    let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
    let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
    Ok(Still {
        milliseconds: r.u32()?,
        background: r.u8()?,
        bitmap: dib(&mut r)?,
    })
}

/// Parses `CREDITS.BVB`.
pub fn parse_credit_pages(bytes: &[u8]) -> Result<Vec<CreditPage>> {
    let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
    let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
    let count = r.count(SMALLEST_PAGE)?;
    (0..count)
        .map(|_| {
            let bitmap = if r.pstring()? == NO_PICTURE {
                None
            } else {
                Some(dib(&mut r)?)
            };
            Ok(CreditPage {
                bitmap,
                end_frame: r.u32()?,
            })
        })
        .collect()
}

/// A DIB of 8 or 24 bits.
fn dib(r: &mut Reader<'_>) -> Result<Bitmap> {
    let size = r.count(1)?;
    let mut d = Reader::new(r.take(size)?);
    let _header_size = d.u32()?;
    let width = usize::try_from(d.i32()?).map_err(|_| FormatError::invalid("DIB width", -1))?;
    let rows = d.i32()?;
    let height = rows.unsigned_abs() as usize;
    let _planes = d.u16()?;
    let bits = d.u16()?;
    d.seek(COLOURS_USED)?;
    let colours = d.u32()? as usize;
    d.seek(HEADER_SIZE)?;

    let palette: Vec<[u8; 3]> = match bits {
        8 => {
            let count = if colours == 0 { FULL_PALETTE } else { colours };
            (0..count)
                .map(|_| {
                    let [b, g, r, _] = d.array::<4>()?;
                    Ok([r, g, b])
                })
                .collect::<Result<_>>()?
        }
        24 => Vec::new(),
        other => return Err(FormatError::invalid("DIB depth", other)),
    };

    let bytes_per_pixel = usize::from(bits / 8);
    let stride = (width * bytes_per_pixel).next_multiple_of(ROW_ALIGN);
    let data = d.take(stride * height)?;
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        // Positive heights are stored bottom-up.
        let row = if rows > 0 { height - 1 - y } else { y };
        let row = &data[row * stride..][..width * bytes_per_pixel];
        if bits == 8 {
            for &index in row {
                let colour = palette
                    .get(usize::from(index))
                    .ok_or_else(|| FormatError::invalid("DIB colour", index))?;
                pixels.push(*colour);
            }
        } else {
            pixels.extend(row.as_chunks::<3>().0.iter().map(|&[b, g, r]| [r, g, b]));
        }
    }
    Ok(Bitmap {
        width,
        height,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::{PbdfBuilder, Writer};

    use super::*;

    /// A 2×2 DIB, 8-bit with two colours or 24-bit, stored bottom-up.
    fn dib_bytes(bits: u16) -> Vec<u8> {
        let mut w = Writer::new();
        let (palette, rows): (Vec<u8>, Vec<u8>) = if bits == 8 {
            // Blue, then red, as BGRA.
            (
                vec![255, 0, 0, 0, 0, 0, 255, 0],
                vec![1, 0, 0, 0, 0, 1, 0, 0],
            )
        } else {
            (
                Vec::new(),
                vec![0, 0, 255, 255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0],
            )
        };
        let size = HEADER_SIZE + palette.len() + rows.len();
        w.u32(size as u32)
            .u32(HEADER_SIZE as u32)
            .i32(2)
            .i32(2)
            .u16(1)
            .u16(bits)
            .bytes(&[0; 16])
            .u32(if bits == 8 { 2 } else { 0 })
            .u32(0)
            .bytes(&palette)
            .bytes(&rows);
        w.into_bytes()
    }

    fn file(payload: Vec<u8>) -> Vec<u8> {
        PbdfBuilder::new(KEY, BlockSize::new(BLOCK_SIZE).unwrap())
            .section(payload)
            .build()
    }

    const RED: [u8; 3] = [255, 0, 0];
    const BLUE: [u8; 3] = [0, 0, 255];

    /// The bottom row comes first in the file; both depths give the same picture.
    #[test]
    fn a_still_reads_top_row_first() {
        for bits in [8, 24] {
            let mut payload = Writer::new();
            payload.u32(3000).u8(1).bytes(&dib_bytes(bits));
            let still = parse_still(&file(payload.into_bytes())).unwrap();

            assert_eq!(still.milliseconds, 3000);
            assert_eq!(still.background, 1);
            assert_eq!(
                still.bitmap,
                Bitmap {
                    width: 2,
                    height: 2,
                    pixels: vec![BLUE, RED, RED, BLUE],
                }
            );
        }
    }

    /// "NEANT" pages have no picture.
    #[test]
    fn credit_pages_may_have_no_picture() {
        let mut payload = Writer::new();
        payload.u32(2);
        payload.u8(5).bytes(&pstring("NEANT")).u32(10);
        payload
            .u8(5)
            .bytes(&pstring("a.bmp"))
            .bytes(&dib_bytes(24))
            .u32(20);
        let pages = parse_credit_pages(&file(payload.into_bytes())).unwrap();

        assert_eq!(pages[0].bitmap, None);
        assert_eq!(pages[0].end_frame, 10);
        assert_eq!(pages[1].bitmap.as_ref().unwrap().width, 2);
        assert_eq!(pages[1].end_frame, 20);
    }

    /// The obfuscation `Reader::pstring` undoes.
    fn pstring(text: &str) -> Vec<u8> {
        text.bytes()
            .enumerate()
            .map(|(i, c)| c ^ !(i as u8))
            .collect()
    }
}
