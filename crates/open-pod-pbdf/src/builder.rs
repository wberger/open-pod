// SPDX-License-Identifier: GPL-3.0-or-later
use crate::Writer;
use crate::cipher::{self, BlockSize, PbdfKey};

/// Builds a PBDF file from sections, the way the game's writer lays them out.
///
/// Each section becomes one offset-table entry pointing at its first byte. Unused entries
/// (as found at the end of `.BL3` tables) can be added with [`PbdfBuilder::unused_section`].
#[derive(Clone, Debug)]
pub struct PbdfBuilder {
    key: PbdfKey,
    block_size: BlockSize,
    sections: Vec<Option<Vec<u8>>>,
}

impl PbdfBuilder {
    /// Starts a new file.
    pub fn new(key: PbdfKey, block_size: BlockSize) -> Self {
        Self {
            key,
            block_size,
            sections: Vec::new(),
        }
    }

    /// Appends a section.
    #[must_use]
    pub fn section(mut self, bytes: Vec<u8>) -> Self {
        self.sections.push(Some(bytes));
        self
    }

    /// Appends an unused (zero) offset-table entry.
    #[must_use]
    pub fn unused_section(mut self) -> Self {
        self.sections.push(None);
        self
    }

    /// Lays out header, offset table and sections, pads with zeros and encrypts.
    pub fn build(&self) -> Vec<u8> {
        let header_len = 8 + 4 * self.sections.len();
        let body_len: usize = self.sections.iter().flatten().map(Vec::len).sum();
        let payload = self.block_size.payload();
        let blocks = (header_len + body_len).div_ceil(payload).max(1);
        let file_len = blocks * self.block_size.get();

        let mut w = Writer::new();
        w.u32(u32::try_from(file_len).expect("PBDF file larger than 4 GiB"));
        w.u32(self.sections.len() as u32);
        let mut plain_pos = header_len;
        for section in &self.sections {
            match section {
                Some(bytes) => {
                    w.u32(self.block_size.plain_to_file(plain_pos) as u32);
                    plain_pos += bytes.len();
                }
                None => {
                    w.u32(0);
                }
            }
        }
        for bytes in self.sections.iter().flatten() {
            w.bytes(bytes);
        }
        let mut plain = w.into_bytes();
        plain.resize(blocks * payload, 0);

        let mut out = Vec::with_capacity(file_len);
        for (index, chunk) in plain.chunks_exact(payload).enumerate() {
            cipher::encrypt_block(chunk, &mut out, self.key, index);
        }
        out
    }
}
