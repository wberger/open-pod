// SPDX-License-Identifier: GPL-3.0-or-later
//! The lens flare of a frame, shared by the viewer and the game.

use glam::{Vec2, Vec3};
use open_pod_mesh::TrackScene;
use open_pod_mesh::glide_flare::{self, Ray, Sprite};
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::{self, FlareTriangle};
use raylib::prelude::*;

use crate::{GpuSky, convert, draw_flare, sun_on_screen};

/// What may hide the sun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occluders {
    /// The track's static geometry.
    Track,
    /// Nothing: the road is not drawn.
    Nothing,
}

/// The view a flare is looked for in.
#[derive(Clone, Copy)]
pub struct FlareView {
    /// The camera looking.
    pub camera: Camera3D,
    /// The view's size in pixels: the flare is in them.
    pub size: (i32, i32),
    /// Where it looks.
    pub forward: Vec3,
}

/// The lens flare of the active profile.
pub enum LensFlare {
    /// PODMMX: white triangles (`open_pod_mesh::sky::flare`).
    Software(Vec<FlareTriangle>),
    /// PODX3DFX: textured sprites and rays (`open_pod_mesh::glide_flare`).
    Glide(Vec<Sprite>, Vec<Ray>),
}

impl LensFlare {
    /// The flare, if the sun is in view. PODMMX draws it when no static geometry covers the
    /// sun (its marker pixel); the 3dfx build sizes it by how many of 17 samples around the
    /// sun are free (its depth samples). A CPU ray test against the track stands in for both.
    /// Without the BL4 flare page, the PODMMX flare is drawn in either profile.
    pub fn find(
        rl: &RaylibHandle,
        flare_view: FlareView,
        scene: &TrackScene,
        gpu_sky: &GpuSky,
        profile: RenderProfile,
        occluders: Occluders,
    ) -> Option<Self> {
        let FlareView {
            camera,
            size: view,
            forward,
        } = flare_view;
        let eye = convert::vec3_from(camera.position);
        let sun = scene.sky.sun_in_view(forward)?;
        let centre = sun_on_screen(rl, camera, view, eye, sun)?;
        let screen = Vec2::new(view.0 as f32, view.1 as f32);
        let free =
            |direction: Vec3| occluders == Occluders::Nothing || !scene.occludes(eye, direction);

        if profile == RenderProfile::Glide && gpu_sky.has_flare_page() {
            let (coverage, at) = glide_flare::coverage(centre, |offset| {
                let at = convert::vec2(centre + offset);
                let ray = rl.get_screen_to_world_ray_ex(at, camera, view.0, view.1);
                free(convert::vec3_from(ray.direction))
            })?;
            let (sprites, rays) = glide_flare::flare(at, coverage, screen);
            return Some(Self::Glide(sprites, rays));
        }
        free(sun).then(|| Self::Software(sky::flare(centre, screen)))
    }

    /// Draws it over the scene.
    pub fn draw(
        &self,
        d: &mut (impl RaylibBlendModeExt + RaylibShaderModeExt + RaylibDraw),
        gpu_sky: &mut GpuSky,
    ) {
        match self {
            Self::Software(triangles) => draw_flare(d, triangles),
            Self::Glide(sprites, rays) => gpu_sky.draw_glide_flare(d, sprites, rays),
        }
    }
}
