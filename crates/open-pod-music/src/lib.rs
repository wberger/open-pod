// SPDX-License-Identifier: GPL-3.0-or-later
//! Sound through `FFmpeg`: any sound stream decoded to stereo float at the output's rate, for the
//! race music and the films, and CD audio encoded to FLAC, for a disc image's import.
//!
//! ```text
//!  Track02.mp3/.flac/.wav ─▶ Music ─┐
//!  a film's sound stream ───────────┴▶ Sound ─▶ interleaved stereo f32
//!  CD audio (16-bit PCM) ─▶ encode_flac ─▶ Track02.flac
//! ```

mod error;
mod flac;
mod music;
mod sound;

pub use error::MusicError;
pub use flac::{CD_RATE, encode_flac};
pub use music::Music;
pub use sound::Sound;
