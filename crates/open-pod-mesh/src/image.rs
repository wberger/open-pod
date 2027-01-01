// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Vec2, Vec3};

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

    /// The image and its mipmaps down to 1 × 1, each the 2 × 2 box average of the one before,
    /// as `glGenerateMipmap` builds them (for square power-of-two images).
    pub fn mip_chain(&self) -> Vec<RgbaImage> {
        let mut chain = vec![self.clone()];
        while let Some(last) = chain
            .last()
            .filter(|image| image.width > 1 && image.height > 1)
        {
            let (width, height) = (last.width / 2, last.height / 2);
            let mut next = Self::filled(width, height, [0; 4]);
            for y in 0..height {
                for (x, texel) in next.row_mut(y).iter_mut().enumerate() {
                    let mut sum = [0u32; 4];
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let source = last.get(2 * x + dx, 2 * y + dy);
                        for (total, channel) in sum.iter_mut().zip(source) {
                            *total += u32::from(channel);
                        }
                    }
                    *texel = sum.map(|total| ((total + 2) / 4) as u8);
                }
            }
            chain.push(next);
        }
        chain
    }
}

/// Colour (0…1) of a [`RgbaImage::mip_chain`] at texture coordinates `uv` and level of detail
/// `lod`, filtered trilinearly and wrapped, as the GPU samples it (`GL_LINEAR_MIPMAP_LINEAR`,
/// `GL_REPEAT`).
pub fn sample_trilinear(mips: &[RgbaImage], uv: Vec2, lod: f32) -> Vec3 {
    let last = mips.len().saturating_sub(1);
    let lod = lod.clamp(0.0, last as f32);
    let level = (lod.floor() as usize).min(last);
    let finer = sample_bilinear(&mips[level], uv);
    match mips.get(level + 1) {
        Some(coarser) => finer.lerp(sample_bilinear(coarser, uv), lod - level as f32),
        None => finer,
    }
}

/// Colour (0…1) of `image` at `uv`, filtered bilinearly between texel centres and wrapped.
fn sample_bilinear(image: &RgbaImage, uv: Vec2) -> Vec3 {
    let size = Vec2::new(image.width as f32, image.height as f32);
    let at = uv * size - 0.5;
    let base = at.floor();
    let weight = at - base;
    let texel = |dx: i64, dy: i64| {
        let column = (base.x as i64 + dx).rem_euclid(image.width as i64) as usize;
        let row = (base.y as i64 + dy).rem_euclid(image.height as i64) as usize;
        let [red, green, blue, _] = image.get(column, row);
        Vec3::new(red.into(), green.into(), blue.into()) / f32::from(u8::MAX)
    };
    let upper = texel(0, 0).lerp(texel(1, 0), weight.x);
    let lower = texel(0, 1).lerp(texel(1, 1), weight.x);
    upper.lerp(lower, weight.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 × 2 image: black and white on top, red and blue below.
    fn checker() -> RgbaImage {
        let mut image = RgbaImage::filled(2, 2, [0, 0, 0, 255]);
        image.row_mut(0)[1] = [255, 255, 255, 255];
        image
            .row_mut(1)
            .copy_from_slice(&[[255, 0, 0, 255], [0, 0, 255, 255]]);
        image
    }

    #[test]
    fn mipmaps_average_two_by_two() {
        let chain = checker().mip_chain();
        assert_eq!(chain.len(), 2);
        assert_eq!(chain[1].get(0, 0), [128, 64, 128, 255]);
    }

    #[test]
    fn sampling_filters_between_centres_and_levels() {
        let chain = checker().mip_chain();
        let close = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-3), "{a} against {b}");

        // A texel centre gives the texel; halfway between centres, their mean.
        close(
            sample_trilinear(&chain, Vec2::new(0.75, 0.25), 0.0),
            Vec3::ONE,
        );
        close(
            sample_trilinear(&chain, Vec2::new(0.5, 0.25), 0.0),
            Vec3::splat(0.5),
        );

        // Wrapped: the left edge mixes with the right column.
        close(
            sample_trilinear(&chain, Vec2::new(0.0, 0.75), 0.0),
            Vec3::new(0.5, 0.0, 0.5),
        );

        // Half a level: halfway to the average; past the last level, the average.
        let average = Vec3::new(128.0, 64.0, 128.0) / 255.0;
        close(
            sample_trilinear(&chain, Vec2::new(0.75, 0.25), 0.5),
            Vec3::ONE.lerp(average, 0.5),
        );
        close(
            sample_trilinear(&chain, Vec2::new(0.75, 0.25), 9.0),
            average,
        );
    }
}
