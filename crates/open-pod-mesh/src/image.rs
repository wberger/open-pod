// SPDX-License-Identifier: GPL-3.0-or-later
/// One RGBA pixel, 8 bits per channel.
pub type Rgba = [u8; 4];

/// An RGBA image stored row by row, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    width: usize,
    height: usize,
    pixels: Vec<Rgba>,
}

impl RgbaImage {
    /// Creates an image filled with `color`.
    pub fn filled(width: usize, height: usize, color: Rgba) -> Self {
        Self {
            width,
            height,
            pixels: vec![color; width * height],
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Pixel at `(x, y)`.
    pub fn get(&self, x: usize, y: usize) -> Rgba {
        self.pixels[y * self.width + x]
    }

    /// Mutable access to one row.
    pub fn row_mut(&mut self, y: usize) -> &mut [Rgba] {
        &mut self.pixels[y * self.width..(y + 1) * self.width]
    }

    /// The pixels as a flat `RGBA8` byte slice (what GPU uploads expect).
    pub fn as_bytes(&self) -> &[u8] {
        self.pixels.as_flattened()
    }
}
