// SPDX-License-Identifier: GPL-3.0-or-later
//! The players' controls, without a window.
//!
//! Each player binds one source to each driving action, as the original's controls screen does. A
//! [`Snapshot`] of the devices turns the bindings into the player's [`Command`] for the physics.
//!
//! ```text
//!  devices ─▶ Snapshot ─▶ Bindings (player, action → source) ─▶ Command ─▶ InputLatch
//! ```

mod action;
mod bindings;
mod config;
mod key;
mod pad;
mod shaping;

pub use action::Action;
pub use bindings::{Bindings, Command, PadControl, Player, Snapshot, Source};
pub use config::ConfigError;
pub use key::Key;
pub use pad::{Direction, Pad, PadAxis, PadButton, Way};
