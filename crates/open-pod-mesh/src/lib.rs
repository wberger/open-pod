// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns parsed POD assets into renderer-independent geometry.
//!
//! The output types ([`TriMesh`], [`RgbaImage`], [`VehicleScene`], [`TrackScene`],
//! [`TrackMarkers`]) are plain data in the
//! renderer's coordinate system (Y up, see [`coords`]). A graphics backend only has to upload
//! them. All conversion rules (colour decoding, texture atlas layout, triangulation and
//! winding, part placement) live here, so they can be tested without a window.

mod animation;
mod atlas;
mod car_light;
pub mod chrome;
pub mod color;
pub mod coords;
pub mod glide_flare;
mod headlight;
mod image;
pub mod light;
pub mod light_source;
mod markers;
mod mirror;
pub mod sky;
mod track;
mod trails;
mod trimesh;
mod vehicle;
mod vehicle_pose;
mod wrong_way;

pub use animation::{AnimatedFaces, AnimatedObject};
pub use atlas::TextureAtlas;
pub use car_light::{CarLighting, LightMode, SurfacePoint};
pub use headlight::Headlight;
pub use image::{Rgba, RgbaImage, sample_trilinear};
pub use markers::{MarkerKind, MarkerSet, StartPose, TrackMarkers};
pub use mirror::Mirrors;
pub use track::{LayerKind, MovableObject, TrackLayer, TrackScene};
pub use trails::{trail_mesh, trail_positions, trail_white};
pub use trimesh::{
    DynamicLighting, FaceVertex, KEYED_UNLIT_ALPHA, LitVertex, STIPPLE_ALPHA, TriMesh, UNLIT_ALPHA,
    VertexLighting, build_lit_mesh, build_lit_vertices, build_mesh, build_mirror_mesh,
    build_shadow_mesh, build_tinted_mesh, build_view_lit_mesh,
};
pub use vehicle::{BodyDamage, Chrome, Detail, PartKind, SceneOptions, ScenePart, VehicleScene};
pub use vehicle_pose::{CarPose, CarRig, ShadowPose, WheelPose};
pub use wrong_way::{
    Heading, SignLight, SignPart, SignPlace, SignPlayer, SignTiming, WrongWaySign, sign_frame,
};
