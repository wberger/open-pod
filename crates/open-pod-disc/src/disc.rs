// SPDX-License-Identifier: GPL-3.0-or-later
//! A CD image opened by its cue sheet.

use std::path::{Path, PathBuf};

use crate::{AudioTrack, CueSheet, DiscError, Iso9660, bin_file};

/// A cue sheet and the folder its BIN files are in.
pub struct Disc {
    sheet: CueSheet,
    folder: PathBuf,
}

impl Disc {
    /// Reads the cue sheet at `cue`.
    pub fn open(cue: &Path) -> Result<Self, DiscError> {
        let sheet = CueSheet::parse(&std::fs::read_to_string(cue)?)?;
        let folder = cue.parent().unwrap_or(Path::new(".")).to_path_buf();
        Ok(Self { sheet, folder })
    }

    /// The cue sheet.
    pub fn sheet(&self) -> &CueSheet {
        &self.sheet
    }

    /// The data track's file system.
    pub fn file_system(&self) -> Result<Iso9660, DiscError> {
        let track = self.sheet.data_track().ok_or(DiscError::NotIso9660)?;
        Iso9660::open(&bin_file(&self.folder, &track.file)?, track)
    }

    /// The first audio track; `None` on a disc without one.
    pub fn audio(&self) -> Result<Option<AudioTrack>, DiscError> {
        let Some(track) = self.sheet.audio_track() else {
            return Ok(None);
        };
        AudioTrack::open(&bin_file(&self.folder, &track.file)?, track).map(Some)
    }
}
