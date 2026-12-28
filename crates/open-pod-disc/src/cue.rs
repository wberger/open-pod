// SPDX-License-Identifier: GPL-3.0-or-later
//! The cue sheet: which BIN file holds each track, and where in it.
//!
//! ```text
//! FILE "POD (Track 1).bin" BINARY      one file per track …
//!   TRACK 01 MODE1/2352
//!     INDEX 01 00:00:00
//! FILE "POD (Track 2).bin" BINARY
//!   TRACK 02 AUDIO
//!     INDEX 00 00:00:00                pregap: 2 s of silence in the file
//!     INDEX 01 00:02:00                the track starts here
//!
//! FILE "POD.bin" BINARY                … or all in one: a track ends where the next one's
//!   TRACK 01 MODE1/2352                first index is
//!     INDEX 01 00:00:00
//!   TRACK 02 AUDIO
//!     PREGAP 00:02:00                  not in the file
//!     INDEX 01 51:22:30
//! ```
//!
//! Times are minutes, seconds and frames (sectors) of 1/75 s. Within a file all tracks are taken
//! to have the same sector size, as a CD's raw sectors do.

use std::path::{Path, PathBuf};

use crate::{DiscError, SECTOR};

/// Sectors a second.
const FRAMES_PER_SECOND: u64 = 75;
/// A raw sector: CD audio, or a data sector with its header and error correction.
pub(crate) const RAW_SECTOR: u64 = 2352;
/// A data sector's user data only.
const COOKED_SECTOR: u64 = SECTOR as u64;
/// Where the user data starts in a raw mode 1 sector: after the sync pattern and header.
pub(crate) const RAW_DATA_OFFSET: u64 = 16;

/// The index at which a track starts; index 0 is its pregap.
const TRACK_START_INDEX: u8 = 1;

/// How a mode 1 data track is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectorSize {
    /// `MODE1/2352`: whole sectors, the user data after a 16-byte header.
    Raw,
    /// `MODE1/2048`: the user data only, as an ISO file.
    Cooked,
}

impl SectorSize {
    /// Bytes a sector takes in the file.
    pub fn bytes(self) -> u64 {
        match self {
            Self::Raw => RAW_SECTOR,
            Self::Cooked => COOKED_SECTOR,
        }
    }

    /// Where a sector's 2048 bytes of user data start.
    pub fn data_offset(self) -> u64 {
        match self {
            Self::Raw => RAW_DATA_OFFSET,
            Self::Cooked => 0,
        }
    }
}

/// What a track holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    /// Mode 1 data: a file system.
    Data(SectorSize),
    /// CD audio: 16-bit little-endian stereo at 44.1 kHz.
    Audio,
    /// Any other mode (mode 2, CD+G): not read.
    Other,
}

/// A track's place in its BIN file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// The track number.
    pub number: u8,
    /// What the track holds.
    pub kind: TrackKind,
    /// The BIN file, as the cue sheet names it.
    pub file: String,
    /// The byte where the track starts (index 1), after any pregap.
    pub start: u64,
    /// The byte where the next track in the same file starts; `None`: at the file's end.
    pub end: Option<u64>,
}

/// A parsed cue sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CueSheet {
    tracks: Vec<Track>,
}

/// A track while its lines are read.
struct Pending {
    number: u8,
    kind: TrackKind,
    file: String,
    sector: u64,
    /// The first index's frame: where the track's part of the file begins.
    first: Option<u64>,
    /// Index 1's frame.
    start: Option<u64>,
}

impl CueSheet {
    /// Reads a cue sheet's text.
    pub fn parse(text: &str) -> Result<Self, DiscError> {
        let mut pending: Vec<Pending> = Vec::new();
        let mut file: Option<String> = None;

        for (number, line) in text.lines().enumerate() {
            let error = |problem: &str| DiscError::Cue {
                line: number + 1,
                problem: problem.to_owned(),
            };
            let line = line.trim();
            let (keyword, rest) = line.split_once(' ').unwrap_or((line, ""));
            let rest = rest.trim();

            match keyword.to_ascii_uppercase().as_str() {
                "FILE" => file = Some(file_name(rest).ok_or_else(|| error("bad FILE"))?),
                "TRACK" => {
                    let file = file.clone().ok_or_else(|| error("TRACK before FILE"))?;
                    let (number, mode) = rest.split_once(' ').ok_or_else(|| error("bad TRACK"))?;
                    let number = number.parse().map_err(|_| error("bad track number"))?;
                    let (kind, sector) = track_kind(mode.trim());
                    pending.push(Pending {
                        number,
                        kind,
                        file,
                        sector,
                        first: None,
                        start: None,
                    });
                }
                "INDEX" => {
                    let track = pending
                        .last_mut()
                        .ok_or_else(|| error("INDEX before TRACK"))?;
                    let (index, time) = rest.split_once(' ').ok_or_else(|| error("bad INDEX"))?;
                    let index: u8 = index.parse().map_err(|_| error("bad index number"))?;
                    let frame = frames(time.trim()).ok_or_else(|| error("bad time"))?;
                    track.first.get_or_insert(frame);
                    if index == TRACK_START_INDEX {
                        track.start = Some(frame);
                    }
                }
                // PREGAP and POSTGAP are not in the file; REM, TITLE, FLAGS and the like say
                // nothing about where the data is.
                _ => {}
            }
        }

        Self::from_pending(&pending)
    }

    /// The tracks' byte ranges: each ends where the next one in its file begins.
    fn from_pending(pending: &[Pending]) -> Result<Self, DiscError> {
        let mut tracks = Vec::with_capacity(pending.len());
        for (i, track) in pending.iter().enumerate() {
            let start = track.start.ok_or(DiscError::NoTrackStart(track.number))?;
            let end = pending
                .get(i + 1)
                .filter(|next| next.file == track.file)
                .and_then(|next| next.first)
                .map(|frame| frame * track.sector);
            tracks.push(Track {
                number: track.number,
                kind: track.kind,
                file: track.file.clone(),
                start: start * track.sector,
                end,
            });
        }
        Ok(Self { tracks })
    }

    /// All tracks, in the sheet's order.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The first mode 1 data track.
    pub fn data_track(&self) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| matches!(track.kind, TrackKind::Data(_)))
    }

    /// The first audio track.
    pub fn audio_track(&self) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
    }
}

/// The file name of a `FILE` line's rest: quoted or one word, then the file type.
fn file_name(rest: &str) -> Option<String> {
    let name = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => rest.split_whitespace().next()?,
    };
    (!name.is_empty()).then(|| name.to_owned())
}

/// A track's kind and its sector size in the file.
fn track_kind(mode: &str) -> (TrackKind, u64) {
    match mode.to_ascii_uppercase().as_str() {
        "MODE1/2352" => (TrackKind::Data(SectorSize::Raw), RAW_SECTOR),
        "MODE1/2048" => (TrackKind::Data(SectorSize::Cooked), COOKED_SECTOR),
        "AUDIO" => (TrackKind::Audio, RAW_SECTOR),
        other => {
            let sector = other
                .split_once('/')
                .and_then(|(_, size)| size.parse().ok())
                .unwrap_or(RAW_SECTOR);
            (TrackKind::Other, sector)
        }
    }
}

/// `mm:ss:ff` in frames.
fn frames(time: &str) -> Option<u64> {
    let mut parts = time.split(':').map(str::parse::<u64>);
    let (minutes, seconds, frames) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    if parts.next().is_some() || seconds >= 60 || frames >= FRAMES_PER_SECOND {
        return None;
    }
    Some((minutes * 60 + seconds) * FRAMES_PER_SECOND + frames)
}

/// The BIN file `name` beside the cue sheet in `folder`. Its case is ignored: sheets made on
/// Windows often spell it differently from the file.
pub fn bin_file(folder: &Path, name: &str) -> Result<PathBuf, DiscError> {
    let exact = folder.join(name);
    if exact.is_file() {
        return Ok(exact);
    }

    let wanted = Path::new(name).file_name().unwrap_or(name.as_ref());
    std::fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|file| file.eq_ignore_ascii_case(wanted))
        })
        .ok_or(DiscError::MissingFile(exact))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One file per track, the audio with a pregap in its file: as the POD discs' images.
    const SPLIT: &str = r#"FILE "POD (Track 1).bin" BINARY
  TRACK 01 MODE1/2352
    INDEX 01 00:00:00
FILE "POD (Track 2).bin" BINARY
  TRACK 02 AUDIO
    INDEX 00 00:00:00
    INDEX 01 00:02:00
"#;

    /// Both tracks in one file, the pregap not stored.
    const SINGLE: &str = "FILE \"POD2_0.BIN\" BINARY\r
  TRACK 01 MODE1/2352\r
    INDEX 01 00:00:00\r
  TRACK 02 AUDIO\r
    PREGAP 00:02:00\r
    INDEX 01 51:22:30\r
";

    #[test]
    fn one_file_per_track() {
        let sheet = CueSheet::parse(SPLIT).unwrap();
        let data = sheet.data_track().unwrap();
        assert_eq!(data.kind, TrackKind::Data(SectorSize::Raw));
        assert_eq!(
            (data.file.as_str(), data.start, data.end),
            ("POD (Track 1).bin", 0, None)
        );

        let audio = sheet.audio_track().unwrap();
        assert_eq!(audio.number, 2);
        assert_eq!(audio.file, "POD (Track 2).bin");
        assert_eq!((audio.start, audio.end), (2 * 75 * 2352, None));
    }

    #[test]
    fn all_in_one_file() {
        let sheet = CueSheet::parse(SINGLE).unwrap();
        let audio_start = ((51 * 60 + 22) * 75 + 30) * 2352;
        assert_eq!(sheet.data_track().unwrap().end, Some(audio_start));
        let audio = sheet.audio_track().unwrap();
        assert_eq!((audio.start, audio.end), (audio_start, None));
    }

    #[test]
    fn data_track_ends_at_next_pregap() {
        let sheet = CueSheet::parse(
            "FILE x.bin BINARY\nTRACK 01 MODE1/2048\nINDEX 01 00:00:00\n\
             TRACK 02 AUDIO\nINDEX 00 00:10:00\nINDEX 01 00:12:00\n",
        )
        .unwrap();
        let data = sheet.data_track().unwrap();
        assert_eq!(data.kind, TrackKind::Data(SectorSize::Cooked));
        assert_eq!(data.end, Some(10 * 75 * 2048));
    }

    #[test]
    fn disc_without_audio() {
        let sheet =
            CueSheet::parse("FILE x.iso BINARY\nTRACK 01 MODE1/2048\nINDEX 01 00:00:00\n").unwrap();
        assert!(sheet.data_track().is_some());
        assert_eq!(sheet.audio_track(), None);
    }

    #[test]
    fn other_modes_are_not_data() {
        let sheet =
            CueSheet::parse("FILE x.bin BINARY\nTRACK 01 MODE2/2336\nINDEX 01 00:00:01\n").unwrap();
        assert_eq!(sheet.tracks()[0].kind, TrackKind::Other);
        assert_eq!(sheet.tracks()[0].start, 2336);
        assert_eq!(sheet.data_track(), None);
    }

    #[test]
    fn broken_sheets() {
        for text in [
            "TRACK 01 AUDIO\n",
            "FILE x.bin BINARY\nINDEX 01 00:00:00\n",
            "FILE x.bin BINARY\nTRACK 01 AUDIO\nINDEX 01 00:60:00\n",
            "FILE x.bin BINARY\nTRACK 01 AUDIO\nINDEX 00 00:00:00\n",
            "FILE \"\" BINARY\n",
        ] {
            assert!(CueSheet::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn bin_file_case_is_ignored() {
        let folder = std::env::temp_dir().join(format!("open-pod-cue-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("POD.BIN"), []).unwrap();

        // Windows and macOS find `pod.bin` as it is spelt, Linux by the search: either way the
        // file itself.
        let found = bin_file(&folder, "pod.bin").unwrap();
        assert_eq!(found.parent(), Some(folder.as_path()));
        assert!(found.file_name().unwrap().eq_ignore_ascii_case("POD.BIN"));
        assert!(found.is_file());
        assert!(matches!(
            bin_file(&folder, "other.bin"),
            Err(DiscError::MissingFile(_))
        ));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
