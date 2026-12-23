// SPDX-License-Identifier: GPL-3.0-or-later
//! CD images read without mounting them: a cue sheet and its BIN files.
//!
//! The cue sheet tells where each track lies; the data track holds an ISO 9660 file system, an
//! audio track raw CD audio (16-bit little-endian stereo at 44.1 kHz).

mod audio;
mod cue;
mod disc;
mod error;
mod iso9660;

pub use audio::AudioTrack;
pub use cue::{CueSheet, SectorSize, Track, TrackKind, bin_file};
pub use disc::Disc;
pub use error::DiscError;
pub use iso9660::{Entry, EntryKind, Extent, Iso9660, SECTOR};
