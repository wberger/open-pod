// SPDX-License-Identifier: GPL-3.0-or-later
//! raylib adapter for the POD tools.
//!
//! With `open-pod-device`, the only library crates that know about raylib. It uploads the renderer-agnostic
//! output of [`open_pod_mesh`] to the GPU ([`GpuScene`], [`GpuTrack`], [`GpuModel`],
//! [`GpuTexture`]) and provides an [`OrbitCamera`], a [`FlyCamera`] and a few debug-drawing
//! helpers. Applications combine these with their
//! own window loop; nothing here owns the window.

mod camera;
pub mod convert;
pub mod draw;
mod error;
mod flare;
mod fly_camera;
mod frustum;
mod gpu;
mod hud;
mod lit;
mod menu;
mod msaa;
mod projection;
mod render_target;
mod sky;
mod sprite;
mod submesh;
mod track;
mod uniforms;
mod viewport;

pub use camera::OrbitCamera;
pub use error::RenderError;
pub use flare::{FlareView, LensFlare, Occluders};
pub use fly_camera::FlyCamera;
pub use frustum::{Culling, Frustum};
pub use gpu::{
    CarLook, CrossFadePass, FillMode, Filtering, GpuModel, GpuScene, GpuSkidMarks, GpuSmoke,
    GpuTexture, PartLight,
};
pub use hud::{GpuHud, layout_scale};
pub use lit::{CarLight, SpecularView};
pub use menu::{GpuMenu, menu_viewport};
pub use projection::game_fov_degrees;
pub use render_target::{Antialiasing, RenderTarget, picture_area};
pub use sky::{GpuSky, draw_flare, sun_on_screen};
pub use sprite::SpriteShader;
pub use track::{GpuTrack, TrackView};
pub use viewport::{ClipPlanes, Viewport, views};

#[cfg(test)]
mod tests {
    use crate::{gpu, sky, sprite, track};

    /// The shaders that pass texture coordinates from vertex to fragment.
    const TEXTURED: [(&str, &str); 9] = [
        ("TRACK_VS", track::TRACK_VS),
        ("TRACK_FS", track::TRACK_FS),
        ("MIRROR_VS", track::MIRROR_VS),
        ("MIRROR_FS", track::MIRROR_FS),
        ("SIGN_FS", track::SIGN_FS),
        ("GHOST_FS", gpu::GHOST_FS),
        ("GLIDE_FLARE_FS", sky::GLIDE_FLARE_FS),
        ("SPRITE_VS", sprite::SPRITE_VS),
        ("SPRITE_FS", sprite::SPRITE_FS),
    ];

    /// Under MSAA a pixel the face only partly covers is shaded at its centre, which may lie
    /// outside: its texture coordinate then reaches the neighbouring texels (a glyph's
    /// neighbour, the flare page's next quarter). `centroid` samples inside the face.
    #[test]
    fn texture_coordinates_are_sampled_inside_the_face() {
        for (name, source) in TEXTURED {
            let declarations: Vec<&str> = source
                .lines()
                .filter(|line| line.trim_end().ends_with("vec2 fragTexCoord;"))
                .collect();
            assert!(
                !declarations.is_empty(),
                "{name} passes no texture coordinate"
            );
            for line in declarations {
                assert!(line.starts_with("centroid "), "{name}: {line}");
            }
        }
    }
}
