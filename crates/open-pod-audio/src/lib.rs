// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's sounds: what it plays when, and a mixer built so that the original's clicks and
//! dropouts cannot happen.
//!
//! ```text
//!  game thread                         audio thread
//!  Car events ─► Director ─ Command ─► Mixer ─► samples ─► device
//! ```
//!
//! The two sides share nothing but the command channel, so neither can hold up the other. No window
//! or device is needed: tests render to memory.

mod director;
mod echo;
mod mixer;
mod ramp;
mod sample;
mod spatial;
mod surround;

pub use director::{Director, Listener, Music, Source, SourceId};
pub use mixer::{Command, Mixer, VoiceId, VoiceParams};
pub use sample::Sample;
pub use spatial::{doppler, gain_of, pan_of, rear_of, stereo_gains};
pub use surround::Surround;
