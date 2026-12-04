// SPDX-License-Identifier: GPL-3.0-or-later
//! Structures shared by several formats.

mod decor;
mod light;
mod mesh;
mod prism;
mod sound;
mod texture;

pub use decor::{Contact, Decor};
pub use light::{Light, LightDiffusion, LightKind};
pub use mesh::{Face, FaceFill, FaceIndices, FaceProperty, Mesh, MeshFlags, Shading};
pub use prism::Prism;
pub use sound::SoundId;
pub use texture::{ColorFormat, Palette, TextureChapter, TextureRegion};
