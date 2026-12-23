// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's films: AVI files with Indeo 4.1 pictures and MS-ADPCM or PCM sound, decoded through
//! `FFmpeg`.
//!
//! ```text
//!  .AVI ─► Film ─┬─ Picture ─► Reel ─ due at the clock ─► screen, placed by the Stage
//!                └─ Sound ───► the speakers, whose played frames are the clock
//! ```
//!
//! No window or device is needed: the player around it is the game's.

mod clock;
mod error;
mod film;
mod flac;
mod music;
mod reel;
mod reorder;
mod stage;

pub use clock::Clock;
pub use error::VideoError;
pub use film::{Decoded, Film};
pub use flac::{CD_RATE, encode_flac};
pub use music::Music;
pub use reel::{Picture, Reel};
pub use stage::{Rect, Stage};
