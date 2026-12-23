// SPDX-License-Identifier: GPL-3.0-or-later
use thiserror::Error;

/// Errors raised while decoding or encoding sound.
#[derive(Debug, Error)]
pub enum MusicError {
    /// `FFmpeg` failed.
    #[error("FFmpeg: {0}")]
    Ffmpeg(#[from] ffmpeg_next::Error),
    /// Reading the input failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The file has no sound stream.
    #[error("no sound in the file")]
    NoSound,
}
