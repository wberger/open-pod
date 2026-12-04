// SPDX-License-Identifier: GPL-3.0-or-later
//! Colour decoding rules of the POD data.

use crate::Rgba;

/// Decodes a little-endian RGB565 texel (3dfx textures).
pub fn rgb565(value: u16) -> Rgba {
    let r = (value >> 11) & 0x1F;
    let g = (value >> 5) & 0x3F;
    let b = value & 0x1F;
    [expand(r, 5), expand(g, 6), expand(b, 5), 255]
}

/// Decodes the colour of a `FLAT` / `GOURAUD` face: 8-bit components, `0x00RRGGBB`.
///
/// *(Inferred from the data.)* Shipped car colours such as `0x392931` exceed 5 bits per
/// component, and the dark values (`0x181818` on tyres and shadows) fit the models. The
/// material name (`G_200_200_200_*`) is not the colour. The red/blue order is an assumption.
pub fn face_color(raw: u32) -> Rgba {
    let [b, g, r, _] = raw.to_le_bytes();
    [r, g, b, 255]
}

/// Scales an n-bit value to 8 bits (`v · 255 / max`, rounded).
fn expand(value: u16, bits: u32) -> u8 {
    let max = (1u32 << bits) - 1;
    ((u32::from(value) * 255 + max / 2) / max) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb565_extremes() {
        assert_eq!(rgb565(0xFFFF), [255, 255, 255, 255]);
        assert_eq!(rgb565(0xF800), [255, 0, 0, 255]);
        assert_eq!(rgb565(0x07E0), [0, 255, 0, 255]);
        assert_eq!(rgb565(0x001F), [0, 0, 255, 255]);
    }

    #[test]
    fn face_color_is_0x00rrggbb() {
        assert_eq!(face_color(0x0039_2931), [0x39, 0x29, 0x31, 255]);
        // The top byte is ignored.
        assert_eq!(face_color(0xFF00_0000), [0, 0, 0, 255]);
    }
}
