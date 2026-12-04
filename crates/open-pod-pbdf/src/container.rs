// SPDX-License-Identifier: GPL-3.0-or-later
use crate::cipher::{self, BlockSize, PbdfKey};
use crate::{PbdfError, Reader};

/// A decrypted PBDF file.
///
/// The decrypted stream keeps everything except the per-block checksums, including the
/// header and the trailing padding. The padding is stale writer-buffer content, not zeros,
/// so it must be preserved for a byte-exact [`PbdfFile::encrypt`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PbdfFile {
    key: PbdfKey,
    block_size: BlockSize,
    data: Vec<u8>,
    sections: Vec<Option<usize>>,
}

impl PbdfFile {
    /// Decrypts a file, detecting key and block size from the data.
    pub fn decrypt(file: &[u8]) -> Result<Self, PbdfError> {
        let key =
            cipher::detect_key(file).ok_or(PbdfError::BadHeader("file shorter than 4 bytes"))?;
        let block_size = cipher::detect_block_size(file, key)?;
        Self::decrypt_with(file, key, block_size)
    }

    /// Decrypts a file with a known key and block size, as the game does
    /// (the values differ per file type).
    pub fn decrypt_with(
        file: &[u8],
        key: PbdfKey,
        block_size: BlockSize,
    ) -> Result<Self, PbdfError> {
        let bs = block_size.get();
        if file.is_empty() || !file.len().is_multiple_of(bs) {
            return Err(PbdfError::BadSize {
                size: file.len(),
                block_size: bs,
            });
        }
        let mut data = Vec::with_capacity(file.len() / bs * block_size.payload());
        for (index, block) in file.chunks_exact(bs).enumerate() {
            cipher::decrypt_block(block, &mut data, key, index)?;
        }
        let sections = Self::parse_header(&data, file.len(), block_size)?;
        Ok(Self {
            key,
            block_size,
            data,
            sections,
        })
    }

    fn parse_header(
        data: &[u8],
        file_len: usize,
        block_size: BlockSize,
    ) -> Result<Vec<Option<usize>>, PbdfError> {
        let mut r = Reader::new(data);
        if r.u32()? as usize != file_len {
            return Err(PbdfError::BadHeader("stored file size does not match"));
        }
        let count = r.u32()? as usize;
        if count > data.len() / 4 {
            return Err(PbdfError::BadHeader("offset count exceeds file size"));
        }
        // Offsets are positions in the *encrypted* file (checksum dwords included). A zero
        // entry marks an unused slot (it shows up as the key in the encrypted bytes).
        (0..count)
            .map(|_| {
                let offset = r.u32()? as usize;
                if offset == 0 {
                    return Ok(None);
                }
                let plain = block_size.file_to_plain(offset);
                if plain > data.len() {
                    return Err(PbdfError::BadHeader("offset points outside the file"));
                }
                Ok(Some(plain))
            })
            .collect()
    }

    /// Key used by the file.
    pub fn key(&self) -> PbdfKey {
        self.key
    }

    /// Block size used by the file.
    pub fn block_size(&self) -> BlockSize {
        self.block_size
    }

    /// The decrypted stream including header and padding.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Number of entries in the offset table (used and unused).
    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// Start of offset-table entry `index` in the decrypted stream, if that entry is used.
    pub fn section_offset(&self, index: usize) -> Option<usize> {
        self.sections.get(index).copied().flatten()
    }

    /// A reader positioned at the start of offset-table entry `index`.
    pub fn section(&self, index: usize) -> Option<Reader<'_>> {
        let offset = self.section_offset(index)?;
        let mut reader = Reader::new(&self.data);
        reader.seek(offset).ok()?;
        Some(reader)
    }

    /// Re-encrypts the file. For files produced by [`PbdfFile::decrypt`] the output is
    /// byte-identical to the input.
    pub fn encrypt(&self) -> Vec<u8> {
        let payload = self.block_size.payload();
        let mut out = Vec::with_capacity(self.data.len() / payload * self.block_size.get());
        for (index, chunk) in self.data.chunks(payload).enumerate() {
            if chunk.len() == payload {
                cipher::encrypt_block(chunk, &mut out, self.key, index);
            } else {
                let mut padded = chunk.to_vec();
                padded.resize(payload, 0);
                cipher::encrypt_block(&padded, &mut out, self.key, index);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PbdfBuilder;

    fn sample() -> Vec<u8> {
        PbdfBuilder::new(PbdfKey(0x0F7E), BlockSize::new(0x20).unwrap())
            .section(vec![1, 2, 3, 4])
            .unused_section()
            .section((0u8..60).collect())
            .build()
    }

    #[test]
    fn detects_key_and_block_size() {
        let file = PbdfFile::decrypt(&sample()).unwrap();
        assert_eq!(file.key(), PbdfKey(0x0F7E));
        assert_eq!(file.block_size().get(), 0x20);
        assert_eq!(file.section_count(), 3);
    }

    #[test]
    fn sections_point_at_their_payload() {
        let file = PbdfFile::decrypt(&sample()).unwrap();
        assert_eq!(file.section(0).unwrap().bytes(4).unwrap(), [1, 2, 3, 4]);
        assert!(file.section(1).is_none());
        let third = file.section(2).unwrap().bytes(60).unwrap();
        assert_eq!(third, (0u8..60).collect::<Vec<_>>());
    }

    #[test]
    fn encrypt_round_trips_byte_exactly() {
        let bytes = sample();
        assert_eq!(PbdfFile::decrypt(&bytes).unwrap().encrypt(), bytes);
    }

    #[test]
    fn rejects_wrong_sizes_and_keys() {
        let bytes = sample();
        assert!(matches!(
            PbdfFile::decrypt_with(
                &bytes[..bytes.len() - 4],
                PbdfKey(0x0F7E),
                BlockSize::new(0x20).unwrap()
            ),
            Err(PbdfError::BadSize { .. })
        ));
        assert!(
            PbdfFile::decrypt_with(&bytes, PbdfKey(0x1234), BlockSize::new(0x20).unwrap()).is_err()
        );
    }
}
