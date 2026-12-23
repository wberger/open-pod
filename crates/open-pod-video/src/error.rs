// SPDX-License-Identifier: GPL-3.0-or-later
use thiserror::Error;

/// Errors raised while decoding a film.
#[derive(Debug, Error)]
pub enum VideoError {
    /// `FFmpeg` failed.
    #[error("FFmpeg: {0}")]
    Ffmpeg(#[from] ffmpeg_next::Error),
    /// The file has no video stream.
    #[error("no pictures in the film")]
    NoPictures,
    /// Reading the input failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The file has no sound stream.
    #[error("no sound in the file")]
    NoSound,
}
