// SPDX-License-Identifier: GPL-3.0-or-later
//! An audio track's samples: raw CD audio in its BIN file, 16-bit little-endian stereo at
//! 44.1 kHz, from index 1 to the next track or the file's end.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Take};
use std::path::Path;

use crate::{DiscError, Track};

/// An audio track's bytes in its BIN file.
pub struct AudioTrack {
    file: File,
    start: u64,
    length: u64,
}

impl AudioTrack {
    /// Opens `track`, stored in `path`.
    pub fn open(path: &Path, track: &Track) -> Result<Self, DiscError> {
        let file = File::open(path)?;
        let end = match track.end {
            Some(end) => end,
            None => file.metadata()?.len(),
        };
        Ok(Self {
            file,
            start: track.start,
            length: end.saturating_sub(track.start),
        })
    }

    /// The samples' bytes.
    pub fn len(&self) -> u64 {
        self.length
    }

    /// No samples.
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// A reader of the samples' bytes.
    pub fn samples(mut self) -> Result<Take<File>, DiscError> {
        self.file.seek(SeekFrom::Start(self.start))?;
        Ok(self.file.take(self.length))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TrackKind;

    #[test]
    fn from_index_1_to_the_end() {
        let path = std::env::temp_dir().join(format!("open-pod-audio-{}", std::process::id()));
        std::fs::write(&path, [0, 0, 1, 2, 3, 4, 9, 9]).unwrap();
        let track = |end| Track {
            number: 2,
            kind: TrackKind::Audio,
            file: String::new(),
            start: 2,
            end,
        };

        let mut bytes = Vec::new();
        let audio = AudioTrack::open(&path, &track(Some(6))).unwrap();
        assert_eq!(audio.len(), 4);
        audio.samples().unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1, 2, 3, 4]);

        assert_eq!(AudioTrack::open(&path, &track(None)).unwrap().len(), 6);
        std::fs::remove_file(path).unwrap();
    }
}
