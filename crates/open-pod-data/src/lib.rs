// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the game's `DATA` directory.
//!
//! Callers depend on the [`AssetSource`] abstraction, not on `std::fs`. [`DirSource`]
//! serves a real installation, with case-insensitive look-up, because the CD uses upper-case
//! names while the code and tools often use other spellings. [`MemorySource`] serves tests.
//! [`GameData`] is the facade that knows where each asset type lives.

mod error;
mod game_data;
mod ghosts;
mod glyph_stripes;
mod locate;
mod recording;
mod source;
mod track_ref;

pub use error::DataError;
pub use game_data::{
    CarEntry, FIXED_SOUNDS, FLAC_MUSIC_FILE, GAME_TEXTS, GameData, Language, MP3_MUSIC_FILE,
    RecordTable, SETTINGS_FILE, TrackEntry, WAVE_MUSIC_FILE,
};
pub use ghosts::{GHOST_RANKS, OWN_GHOST, OwnGhost, rank_of, ranked_with, run_time};
pub use locate::{
    BINARY_DIR, DATA_DIR_ENV, DATA_DIR_NAME, GOG_DIR_ENV, IMAGES_DIR_ENV, INSTALLERS_DIR_ENV,
    SAVE_DIR_ENV, data_dir_of, locate_data_dir, locate_save_dir, program_dir,
};
pub use recording::{VECTORS_DIR_ENV, recording};
pub use source::{AssetSource, DirSource, MemorySource};
pub use track_ref::{TrackDirection, TrackRef};
