// SPDX-License-Identifier: GPL-3.0-or-later
use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Errors raised while reading a CD image.
#[derive(Debug, Error)]
pub enum DiscError {
    /// A cue sheet line the reader does not understand.
    #[error("cue sheet line {line}: {problem}")]
    Cue {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        problem: String,
    },
    /// A track without index 1, where it starts.
    #[error("cue sheet: track {0} has no INDEX 01")]
    NoTrackStart(u8),
    /// No data track, or no ISO 9660 file system in it.
    #[error("no ISO 9660 file system")]
    NotIso9660,
    /// A BIN file the cue sheet names is missing.
    #[error("{0} not found")]
    MissingFile(PathBuf),
    /// Reading a file failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}
