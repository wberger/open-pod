// SPDX-License-Identifier: GPL-3.0-or-later
use std::io;

use open_pod_formats::FormatError;
use thiserror::Error;

/// Errors raised while accessing game data.
#[derive(Debug, Error)]
pub enum DataError {
    /// Reading from the asset source failed.
    #[error("cannot read `{path}`: {source}")]
    Io {
        /// Asset path relative to the data root.
        path: String,
        /// Underlying error.
        #[source]
        source: io::Error,
    },
    /// The file was read but could not be parsed.
    #[error("cannot parse `{path}`: {source}")]
    Format {
        /// Asset path relative to the data root.
        path: String,
        /// Underlying error.
        #[source]
        source: FormatError,
    },
}
