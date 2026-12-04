// SPDX-License-Identifier: GPL-3.0-or-later
use thiserror::Error;

/// Errors raised while reading primitive values from a byte buffer.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The buffer ended before a value could be read.
    #[error("unexpected end of data at offset {offset:#x}: need {needed} bytes, {available} left")]
    UnexpectedEof {
        /// Position of the failed read.
        offset: usize,
        /// Bytes requested.
        needed: usize,
        /// Bytes still available.
        available: usize,
    },
    /// A seek targeted a position outside the buffer.
    #[error("seek to {target:#x} is outside the buffer of {len:#x} bytes")]
    SeekOutOfRange {
        /// Requested position.
        target: usize,
        /// Buffer length.
        len: usize,
    },
}

/// Errors raised while decoding a PBDF container.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PbdfError {
    /// The file is too short or not a multiple of the block size.
    #[error("file size {size:#x} is not a positive multiple of the block size {block_size:#x}")]
    BadSize {
        /// Total file size.
        size: usize,
        /// Block size used.
        block_size: usize,
    },
    /// No block size could be found for which the first checksum matches.
    #[error("cannot determine the PBDF block size (wrong key or not a PBDF file)")]
    UnknownBlockSize,
    /// The block size is not a positive multiple of 4.
    #[error("invalid block size {0:#x}")]
    InvalidBlockSize(usize),
    /// A block checksum did not match its payload.
    #[error("checksum mismatch in block {block}")]
    Checksum {
        /// Index of the failing block.
        block: usize,
    },
    /// The decrypted header or offset table is inconsistent.
    #[error("invalid PBDF header: {0}")]
    BadHeader(&'static str),
    /// Reading the header failed.
    #[error(transparent)]
    Read(#[from] ReadError),
}
