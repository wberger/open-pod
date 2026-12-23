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
    /// The film's sound failed.
    #[error("sound: {0}")]
    Sound(#[from] open_pod_music::MusicError),
}
