// SPDX-License-Identifier: GPL-3.0-or-later
//! The light of what the game lights at every draw, game objects and cars: what the light
//! shader ([`crate::track::LIT_VS`]) takes besides the vertices.

use glam::{Mat4, Vec3};
use open_pod_formats::car::WHEELS;
use open_pod_formats::common::{LightDiffusion, LightKind};
use open_pod_mesh::light_source::LightSource;
use open_pod_mesh::{CarLighting, Headlight, LightMode};
use raylib::prelude::*;

use crate::convert::{matrix, vec3};
use crate::uniforms::Uniforms;

/// Light sources the shader takes at once: the most that reach a sector of a shipped track.
const MAX_SOURCES: usize = 16;
/// Headlights the shader takes at once: every racer's.
const MAX_LAMPS: usize = 8;

/// How what is lit takes the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpecularView {
    /// Lit without one, as the viewers show it (`ObjectLight::index`).
    Off,
    /// A camera looking along this unit direction: the highlight follows it
    /// (`ObjectLight::highlight`), as in the game.
    Along(Vec3),
}

/// A car's light for its next draws (`CarLighting::index`).
#[derive(Clone, Copy, Debug)]
pub struct CarLight<'a> {
    /// The track's light.
    pub lighting: &'a CarLighting,
    /// In the open or in a tunnel.
    pub mode: LightMode,
    /// The light sources that reach its sector.
    pub sources: &'a [LightSource],
    /// The other cars' headlights.
    pub lamps: &'a [Headlight],
    /// In a repair zone: every vertex on these shading factors, 4 per row, instead
    /// (`light::repair_tint`).
    pub tint: Option<[u32; 3]>,
}

/// Where the light shader takes its light.
pub(crate) struct LitLocations {
    ambient: i32,
    light_direction: i32,
    view_forward: i32,
    view_lit: i32,
    light_mode: i32,
    tunnel_level: i32,
    source_count: i32,
    source_kind: i32,
    source_position: i32,
    source_axes: [i32; 3],
    source_size: i32,
    lamp_count: i32,
    lamp_position: i32,
    lamp_axis: i32,
    lamp_shape: i32,
    tinted: i32,
    tint_factors: i32,
    wheel_matrices: i32,
}

impl LitLocations {
    pub(crate) fn of(shader: &Shader) -> Self {
        let at = |name: &str| shader.get_shader_location(name);
        Self {
            ambient: at("ambient"),
            light_direction: at("lightDirection"),
            view_forward: at("viewForward"),
            view_lit: at("viewLit"),
            light_mode: at("lightMode"),
            tunnel_level: at("tunnelLevel"),
            source_count: at("sourceCount"),
            source_kind: at("sourceKind"),
            source_position: at("sourcePosition"),
            source_axes: [at("sourceAxisX"), at("sourceAxisY"), at("sourceAxisZ")],
            source_size: at("sourceSize"),
            lamp_count: at("vertexLampCount"),
            lamp_position: at("vertexLampPosition"),
            lamp_axis: at("vertexLampAxis"),
            lamp_shape: at("vertexLampShape"),
            tinted: at("tinted"),
            tint_factors: at("tintFactors"),
            wheel_matrices: at("wheelMatrices"),
        }
    }

    /// The ambient light index and the direction the light travels.
    pub(crate) fn set_light(&self, uniforms: &mut Uniforms<'_>, ambient: i32, direction: Vec3) {
        uniforms.set(self.ambient, ambient);
        uniforms.set(self.light_direction, vec3(direction));
    }

    pub(crate) fn set_view(&self, uniforms: &mut Uniforms<'_>, view: SpecularView) {
        match view {
            SpecularView::Off => uniforms.set(self.view_lit, 0i32),
            SpecularView::Along(forward) => {
                uniforms.set(self.view_lit, 1i32);
                uniforms.set(self.view_forward, vec3(forward));
            }
        }
    }

    pub(crate) fn set_car(&self, uniforms: &mut Uniforms<'_>, car: &CarLight<'_>) {
        let lighting = car.lighting;
        self.set_light(uniforms, lighting.ambient(), lighting.direction());
        let tunnel = i32::from(car.mode == LightMode::Tunnel);
        uniforms.set(self.light_mode, tunnel);
        uniforms.set(self.tunnel_level, lighting.tunnel_level());
        self.set_sources(uniforms, car.sources);
        self.set_lamps(uniforms, car.lamps);
        uniforms.set(self.tinted, i32::from(car.tint.is_some()));
        if let Some(factors) = car.tint {
            uniforms.set_v(self.tint_factors, &[factors.map(|f| f as i32)]);
        }
    }

    /// The wheels' transforms within the body.
    pub(crate) fn set_wheels(&self, uniforms: &mut Uniforms<'_>, wheels: &[Mat4; WHEELS]) {
        uniforms.set_matrices(self.wheel_matrices, &wheels.map(matrix));
    }

    fn set_sources(&self, uniforms: &mut Uniforms<'_>, sources: &[LightSource]) {
        let sources: Vec<&LightSource> = (sources.iter())
            .filter(|source| shape_code(source.kind()).is_some())
            .collect();
        if sources.len() > MAX_SOURCES {
            log::warn!(
                "{} light sources reach a car: {MAX_SOURCES} lit",
                sources.len()
            );
        }
        let sources = &sources[..sources.len().min(MAX_SOURCES)];
        uniforms.set(self.source_count, sources.len() as i32);
        if sources.is_empty() {
            return;
        }
        let kinds: Vec<[i32; 2]> = (sources.iter())
            .map(|s| [shape_code(s.kind()).unwrap_or(0), fade_code(s.diffusion())])
            .collect();
        uniforms.set_v(self.source_kind, &kinds);
        let all = |of: &dyn Fn(&LightSource) -> Vec3| -> Vec<Vector3> {
            sources.iter().map(|&source| vec3(of(source))).collect()
        };
        uniforms.set_v(self.source_position, &all(&LightSource::position));
        for (axis, &location) in self.source_axes.iter().enumerate() {
            uniforms.set_v(location, &all(&|source| source.axes()[axis]));
        }
        let size = |s: &LightSource| Vec3::new(s.radius(), s.intensity(), s.tan2());
        uniforms.set_v(self.source_size, &all(&size));
    }

    fn set_lamps(&self, uniforms: &mut Uniforms<'_>, lamps: &[Headlight]) {
        let lamps = &lamps[..lamps.len().min(MAX_LAMPS)];
        uniforms.set(self.lamp_count, lamps.len() as i32);
        if lamps.is_empty() {
            return;
        }
        let all = |of: fn(&Headlight) -> Vec3| -> Vec<Vector3> {
            lamps.iter().map(|lamp| vec3(of(lamp))).collect()
        };
        uniforms.set_v(self.lamp_position, &all(|lamp| lamp.position));
        uniforms.set_v(self.lamp_axis, &all(|lamp| lamp.axis));
        let shape = all(|lamp| Vec3::new(lamp.radius, lamp.tan2, lamp.intensity));
        uniforms.set_v(self.lamp_shape, &shape);
    }
}

/// `LIT_VS`'s code of a light's shape; `None` for one the game does not light with.
fn shape_code(kind: LightKind) -> Option<i32> {
    match kind {
        LightKind::Sphere => Some(0),
        LightKind::Cylinder => Some(1),
        LightKind::Cone => Some(2),
        LightKind::Unknown(_) => None,
    }
}

/// `LIT_VS`'s code of how a light fades: an unknown one does not, as `None`.
fn fade_code(diffusion: LightDiffusion) -> i32 {
    match diffusion {
        LightDiffusion::None | LightDiffusion::Unknown(_) => 0,
        LightDiffusion::Linear => 1,
        LightDiffusion::Square => 2,
    }
}
