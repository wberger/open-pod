// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_pbdf::{PbdfError, ReadError};
use thiserror::Error;

/// Result alias of this crate.
pub type Result<T, E = FormatError> = std::result::Result<T, E>;

/// Errors raised while parsing a POD data file.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// The PBDF container could not be decoded.
    #[error("invalid PBDF container: {0}")]
    Pbdf(#[from] PbdfError),
    /// The data ended early or a seek failed.
    #[error(transparent)]
    Read(#[from] ReadError),
    /// A required offset-table entry is missing.
    #[error("offset table entry {0} is missing")]
    MissingSection(usize),
    /// A value is outside its documented range.
    #[error("invalid {what}: {detail}")]
    Invalid {
        /// Which field is affected.
        what: &'static str,
        /// What was found.
        detail: String,
    },
}

impl FormatError {
    pub(crate) fn invalid(what: &'static str, detail: impl std::fmt::Display) -> Self {
        Self::Invalid {
            what,
            detail: detail.to_string(),
        }
    }
}
