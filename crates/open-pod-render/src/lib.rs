// SPDX-License-Identifier: GPL-3.0-or-later
//! raylib adapter for the POD tools.
//!
//! This is the only library crate that knows about raylib. It uploads the renderer-agnostic
//! output of [`open_pod_mesh`] to the GPU ([`GpuScene`], [`GpuTrack`], [`GpuModel`],
//! [`GpuTexture`]) and provides an [`OrbitCamera`], a [`FlyCamera`] and a few debug-drawing
//! helpers. Applications combine these with their
//! own window loop; nothing here owns the window.

mod audio;
mod camera;
pub mod convert;
pub mod draw;
mod error;
mod flare;
mod fly_camera;
mod gpu;
mod hud;
mod menu;
mod projection;
mod sky;
mod track;
mod viewport;

pub use audio::AudioOutput;
pub use camera::OrbitCamera;
pub use error::RenderError;
pub use flare::{FlareView, LensFlare, Occluders};
pub use fly_camera::FlyCamera;
pub use gpu::{
    CarLook, CrossFadePass, Fill, Filtering, GpuModel, GpuScene, GpuSkidMarks, GpuSmoke, GpuTexture,
};
pub use hud::{GpuHud, layout_scale};
pub use menu::{GpuMenu, menu_viewport};
pub use projection::game_fov_degrees;
pub use sky::{GpuSky, draw_flare, sun_on_screen};
pub use track::{GpuTrack, TrackView};
pub use viewport::{Viewport, views};
