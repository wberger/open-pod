// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};

/// Little-endian byte writer, the counterpart of [`crate::Reader`].
///
/// Used to build test fixtures today and to write game files (records, saves) later.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    /// Creates an empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of bytes written so far.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// Returns `true` if nothing has been written.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Finishes writing and returns the bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// Appends raw bytes.
    pub fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(bytes);
        self
    }

    /// Appends `text` as a NUL-padded Latin-1 field of `size` bytes ([`crate::put_c_string`]).
    pub fn fixed_string(&mut self, text: &str, size: usize) -> &mut Self {
        let mut field = vec![0; size];
        crate::put_c_string(&mut field, text);
        self.bytes(&field)
    }

    /// Appends a `u8`.
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.bytes(&[v])
    }

    /// Appends a little-endian `u16`.
    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a little-endian `u32`.
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a little-endian `i32`.
    pub fn i32(&mut self, v: i32) -> &mut Self {
        self.bytes(&v.to_le_bytes())
    }

    /// Appends a 16.16 fixed-point value.
    pub fn fixed(&mut self, v: Fixed) -> &mut Self {
        self.i32(v.raw())
    }

    /// Appends a fixed-point vector.
    pub fn vec3(&mut self, v: FixedVec3) -> &mut Self {
        self.fixed(v.x).fixed(v.y).fixed(v.z)
    }

    /// Appends an obfuscated length-prefixed string including its NUL terminator.
    ///
    /// # Panics
    /// Panics if the string (plus terminator) is longer than 255 bytes or contains
    /// characters outside Latin-1.
    pub fn pstring(&mut self, s: &str) -> &mut Self {
        let mut raw: Vec<u8> = s
            .chars()
            .map(|c| u8::try_from(u32::from(c)).expect("pstring characters must be Latin-1"))
            .collect();
        raw.push(0);
        let len = u8::try_from(raw.len()).expect("pstring longer than 255 bytes");
        self.u8(len);
        let encoded: Vec<u8> = raw
            .iter()
            .enumerate()
            .map(|(i, &c)| c ^ !(i as u8))
            .collect();
        self.bytes(&encoded)
    }
}
