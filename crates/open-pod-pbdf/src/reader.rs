// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedMat3, FixedVec3};

use crate::ReadError;

/// Little-endian cursor over a byte slice with the primitive types of the POD formats.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    /// Creates a reader positioned at the start of `data`.
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    /// Current position.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Bytes left after the current position.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    /// Moves to an absolute position (the end of the buffer is allowed).
    pub fn seek(&mut self, pos: usize) -> Result<(), ReadError> {
        if pos > self.data.len() {
            return Err(ReadError::SeekOutOfRange {
                target: pos,
                len: self.data.len(),
            });
        }
        self.pos = pos;
        Ok(())
    }

    /// Advances by `n` bytes.
    pub fn skip(&mut self, n: usize) -> Result<(), ReadError> {
        self.take(n).map(|_| ())
    }

    /// Borrows the next `n` bytes.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], ReadError> {
        let available = self.remaining();
        if n > available {
            return Err(ReadError::UnexpectedEof {
                offset: self.pos,
                needed: n,
                available,
            });
        }
        let slice = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    /// Copies the next `n` bytes.
    pub fn bytes(&mut self, n: usize) -> Result<Vec<u8>, ReadError> {
        self.take(n).map(<[u8]>::to_vec)
    }

    /// Reads a fixed-size byte array.
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], ReadError> {
        let mut out = [0; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    /// Reads a `u8`.
    pub fn u8(&mut self) -> Result<u8, ReadError> {
        Ok(self.array::<1>()?[0])
    }

    /// Reads a little-endian `u16`.
    pub fn u16(&mut self) -> Result<u16, ReadError> {
        self.array().map(u16::from_le_bytes)
    }

    /// Reads a little-endian `i16`.
    pub fn i16(&mut self) -> Result<i16, ReadError> {
        self.array().map(i16::from_le_bytes)
    }

    /// Reads a little-endian `u32`.
    pub fn u32(&mut self) -> Result<u32, ReadError> {
        self.array().map(u32::from_le_bytes)
    }

    /// Reads a little-endian `i32`.
    pub fn i32(&mut self) -> Result<i32, ReadError> {
        self.array().map(i32::from_le_bytes)
    }

    /// Reads a 32-bit count as `usize`, rejecting negative values and counts that could not
    /// possibly fit into the remaining data (each element needs at least `min_element_size`
    /// bytes). This protects parsers from allocating gigabytes on corrupt input.
    pub fn count(&mut self, min_element_size: usize) -> Result<usize, ReadError> {
        let at = self.pos;
        let raw = self.i32()?;
        let count = usize::try_from(raw).unwrap_or(usize::MAX);
        if count.saturating_mul(min_element_size.max(1)) > self.remaining() {
            return Err(ReadError::UnexpectedEof {
                offset: at,
                needed: count.saturating_mul(min_element_size.max(1)),
                available: self.remaining(),
            });
        }
        Ok(count)
    }

    /// Reads a 16.16 fixed-point value.
    pub fn fixed(&mut self) -> Result<Fixed, ReadError> {
        self.i32().map(Fixed::from_raw)
    }

    /// Reads a fixed-point vector (`x, y, z`).
    pub fn vec3(&mut self) -> Result<FixedVec3, ReadError> {
        Ok(FixedVec3::new(self.fixed()?, self.fixed()?, self.fixed()?))
    }

    /// Reads a row-major 3×3 fixed-point matrix.
    pub fn mat3(&mut self) -> Result<FixedMat3, ReadError> {
        Ok(FixedMat3 {
            rows: [self.vec3()?, self.vec3()?, self.vec3()?],
        })
    }

    /// Reads an obfuscated length-prefixed string: `u8 len`, then `len` characters each combined by
    /// XOR with `!i`. The text ends at the first NUL; bytes are `Latin-1`.
    pub fn pstring(&mut self) -> Result<String, ReadError> {
        let len = usize::from(self.u8()?);
        let raw = self.take(len)?;
        Ok(raw
            .iter()
            .enumerate()
            .map(|(i, &c)| c ^ !(i as u8))
            .take_while(|&c| c != 0)
            .map(char::from)
            .collect())
    }

    /// Reads a NUL-padded fixed-length Latin-1 string.
    pub fn fixed_string(&mut self, len: usize) -> Result<String, ReadError> {
        Ok(crate::c_string(self.take(len)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Writer;

    #[test]
    fn reads_little_endian_primitives() {
        let mut r = Reader::new(&[1, 0, 0xFE, 0xFF, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(r.u16().unwrap(), 1);
        assert_eq!(r.i16().unwrap(), -2);
        assert_eq!(r.u32().unwrap(), 0x1234_5678);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn eof_is_reported_with_position() {
        let mut r = Reader::new(&[0; 3]);
        r.skip(1).unwrap();
        assert_eq!(
            r.u32(),
            Err(ReadError::UnexpectedEof {
                offset: 1,
                needed: 4,
                available: 2
            })
        );
    }

    #[test]
    fn pstring_round_trip_and_nul_trimming() {
        let mut w = Writer::new();
        w.pstring("ALIEN");
        w.pstring("");
        let bytes = w.into_bytes();
        // The terminating NUL is part of the encoded length, as in the game files.
        assert_eq!(bytes[0], 6);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.pstring().unwrap(), "ALIEN");
        assert_eq!(r.pstring().unwrap(), "");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn count_rejects_absurd_values() {
        let mut w = Writer::new();
        w.i32(-1);
        w.i32(1000);
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert!(r.count(4).is_err());
        let mut r = Reader::new(&bytes[4..]);
        assert!(r.count(4).is_err());
    }

    #[test]
    fn fixed_vectors_and_strings() {
        let mut w = Writer::new();
        w.i32(0x1_0000);
        w.i32(-0x8000);
        w.i32(0);
        w.bytes(b"sky.tga\0\0\0");
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.vec3().unwrap().to_f32_array(), [1.0, -0.5, 0.0]);
        assert_eq!(r.fixed_string(10).unwrap(), "sky.tga");
    }

    #[test]
    fn seek_bounds() {
        let mut r = Reader::new(&[0; 4]);
        assert!(r.seek(4).is_ok());
        assert!(r.seek(5).is_err());
    }
}
