// SPDX-License-Identifier: GPL-3.0-or-later
//! The in-race HUD of POD, without a renderer.
//!
//! The game draws its HUD as text: each element is a font and a string, where characters stand for
//! pictures (a dial, a digit, a car on the radar). [`Hud::frame`] gives those draws on the game's
//! 640×480 layout; a renderer places their glyphs with [`HudFonts::place`].

mod fonts;
mod hud;
mod map;
mod message;
mod state;
pub mod time;

pub use fonts::{FontId, HudFont, HudFonts, PlacedGlyph, TextSize};
pub use hud::{
    Anchor, DebugKeys, Edge, GapRequests, Hud, HudFrame, HudSetup, HudTexts, LAYOUT_HEIGHT,
    LAYOUT_WIDTH, LapMessage, MapMode, ModeWord, OPAQUE, Seat, SpeedUnit, TextDraw, Visibility,
};
pub use map::{LineDraw, MapPlayer, TrackMap};
pub use state::{
    CarState, Countdown, DamageMark, DrivingLines, HudState, OtherRacer, Players, REVERSE,
    RaceState, Racer, RacerGap, Run,
};
