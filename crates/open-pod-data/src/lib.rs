// SPDX-License-Identifier: GPL-3.0-or-later
//! Access to the game's `DATA` directory.
//!
//! Callers depend on the [`AssetSource`] abstraction, not on `std::fs`. [`DirSource`]
//! serves a real installation, with case-insensitive look-up, because the CD uses upper-case
//! names while the code and tools often use other spellings. [`MemorySource`] serves tests.
//! [`GameData`] is the facade that knows where each asset type lives.

mod error;
mod features;
mod game_data;
mod ghosts;
mod glyph_stripes;
mod locate;
mod oem;
mod recording;
mod source;
mod track_ref;

pub use error::DataError;
pub use features::{
    FOCUS_PLAYER_NAME, Features, Offer, OptionMove, OptionState, ResultsExit, Seats, StatePatch,
};
pub use game_data::{
    CarEntry, FIXED_SOUNDS, GAME_TEXTS, GameData, Language, RecordTable, SETTINGS_FILE, TrackEntry,
};
pub use ghosts::{GHOST_RANKS, OWN_GHOST, OwnGhost, rank_of, ranked_with, run_time};
pub use locate::{
    DATA_DIR_ENV, SAVE_DIR_ENV, data_dir_of, edition_save_dir, locate_data_dir, locate_save_dir,
};
pub use recording::{VECTORS_DIR_ENV, recording};
pub use source::{AssetSource, DirSource, MemorySource};
pub use track_ref::{TrackDirection, TrackRef};
