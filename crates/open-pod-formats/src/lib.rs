// SPDX-License-Identifier: GPL-3.0-or-later
//! Parsers for the POD data formats.
//!
//! The crate is pure: it turns byte slices into typed data and never touches the file
//! system or a renderer.
//!
//! The same code reads the software-renderer assets (`.BV3`/`.BL3`) and the 3dfx assets
//! (`.BV4`/`.BL4`). The [`AssetVariant`] in the [`ParseContext`] selects the differences
//! (texture depth, page size and a few extra fields).

pub mod car;
pub mod car_list;
pub mod championship_save;
pub mod chrome;
pub mod common;
pub mod compose;
mod context;
pub mod dictionary;
mod error;
pub mod ghost_pack;
pub mod hud;
pub mod menu;
pub mod picture;
pub mod records;
pub mod sequence;
pub mod setup_slots;
pub mod sound;
pub mod still;
pub mod track;
pub mod track_list;
mod xor_records;

#[cfg(test)]
mod fixtures;

pub use context::{AssetVariant, Edition, Parse, ParseContext};
pub use error::{FormatError, Result};
