// SPDX-License-Identifier: GPL-3.0-or-later
//! CD images read without mounting them: a cue sheet and its BIN files.
//!
//! The cue sheet tells where each track lies; the data track holds an ISO 9660 file system, an
//! audio track raw CD audio (16-bit little-endian stereo at 44.1 kHz).

mod cue;
mod error;

pub use cue::{CueSheet, SectorSize, Track, TrackKind, bin_file};
pub use error::DiscError;
