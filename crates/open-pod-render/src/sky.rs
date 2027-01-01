// SPDX-License-Identifier: GPL-3.0-or-later
use crate::sprite::SPRITE_VS;
use glam::{Mat4, Vec2, Vec3};
use open_pod_mesh::TriMesh;
use open_pod_mesh::glide_flare::{RAY_GREY, RAY_START_ALPHA, Ray, Sprite};
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::{
    FlareTriangle, HORIZON_SIN, HorizonFill, Panorama, PanoramaLayout, SKY_EDGE_FADE, SKY_NEAR,
    SkyPlane, SkyStyle, SkyTint, SkyView, centred_scale,
};
use raylib::prelude::*;

use crate::track::filtering;
use crate::{FillMode, Filtering, GpuModel, GpuTexture, RenderError, convert};

/// A uniform location the shader lacks: raylib skips setting it.
const NO_UNIFORM: i32 = -1;

/// Vertex shader of sky and panorama: passes the world position on.
const SKY_VS: &str = r"#version 330
in vec3 vertexPosition;
uniform mat4 mvp;
uniform mat4 matModel;
out vec3 worldPos;
void main() {
    worldPos = (matModel * vec4(vertexPosition, 1.0)).xyz;
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
";

/// The sky plane (`open_pod_mesh::sky::SkyPlane`), mapped per pixel. Drawn on a box around the eye: each
/// view ray is intersected with the plane here, so the plane has no far limit, as in the game.
/// Renderer axes: POD (x, y) = (x, −z).
const PLANE_FS: &str = r"#version 330
in vec3 worldPos;
uniform sampler2D texture0;
uniform vec3 eye;
uniform int centred;
uniform float texelsPerUnit;
uniform float scroll;
uniform float centredScale;
uniform float shadeStart;
uniform float shadeSlope;
uniform float shadeMin;
uniform float shadeMax;
uniform float skyNear;
uniform float planeHeight;
uniform int whiten;
uniform int glide;
uniform int extended;
uniform float horizonSin;
uniform float edgeFade;
uniform int haze;
out vec4 finalColor;
// Extended centred sky: the page rim, and how fast it blurs with the distance beyond it.
const float RIM = 126.0;
const float RIM_BLUR = 2.0;
const float AVERAGE_LOD = 16.0;
// Tinted rows 192 + k, k = (light >> 7) − 192, factor 128 ± 4k
// (open_pod_mesh::sky::SkyShading::shade).
const float BASE_LIGHT = 24704.0;
const float FIRST_ROW = 192.0;
const float TINT_PER_STEP = 4.0 / 128.0;
// Glide: 8 per step, added or taken from the alpha.
const float GLIDE_PER_STEP = 8.0 / 255.0;
void main() {
    vec3 dir = worldPos - eye;
    float sinElevation = dir.y / length(dir);
    if (extended != 0) {
        // On to the horizon.
        dir.y = max(dir.y, horizonSin * length(dir));
    } else if (dir.y < skyNear * length(dir)) {
        // Clipped below 10.5° elevation (SkyPlane::covers).
        discard;
    }
    vec3 off = dir * (planeHeight - eye.y) / dir.y;
    vec3 hit = eye + off;
    vec2 texel;
    if (centred != 0) {
        texel = vec2(128.0) + vec2(off.x, -off.z) / off.y * centredScale;
        if (extended == 0 && (any(lessThan(texel, vec2(0.0))) || any(greaterThan(texel, vec2(256.0))))) {
            discard;
        }
    } else {
        texel = vec2(hit.x, -hit.z) * texelsPerUnit + vec2(scroll);
    }
    // open_pod_mesh::sky::extended_tint_distance.
    float tintDistance = extended != 0
        ? (planeHeight - eye.y) / max(sinElevation, skyNear)
        : length(off);
    float light = clamp(BASE_LIGHT + max(tintDistance - shadeStart, 0.0) * shadeSlope, shadeMin, shadeMax);
    float step = floor(light / 128.0) - FIRST_ROW;
    // Level 0 only, as PODX3DFX draws it (grTexMipMapMode off): the clouds keep their contrast.
    // The mip chain serves only the explicit levels below.
    vec4 c = textureLod(texture0, texel / 256.0, 0.0);
    if (extended != 0 && centred != 0) {
        // The page ends at 10.5°: below, its rim, blurred more and more.
        vec2 fromCentre = texel - vec2(128.0);
        float radius = length(fromCentre);
        if (radius > RIM) {
            float lod = RIM_BLUR * log2(radius / RIM);
            c = textureLod(texture0, (vec2(128.0) + fromCentre / radius * RIM) / 256.0, lod);
        }
    }
    if (extended != 0) {
        // open_pod_mesh::sky::extended_texture_share: the top mipmap is the page's average. A centred
        // page has no distance tint, so its haze goes to white (as VEITLAND's in BL3).
        vec4 settled = centred != 0 && haze != 0 ? vec4(1.0) : textureLod(texture0, vec2(0.5), AVERAGE_LOD);
        c = mix(settled, c, clamp(sinElevation / skyNear, 0.0, 1.0));
    }
    vec3 rgb;
    // The extended sky takes PODMMX's tint: Glide's added grey oversaturates towards white.
    if (glide != 0 && extended == 0) {
        float k = step * GLIDE_PER_STEP;
        rgb = whiten != 0 ? min(c.rgb + k, 1.0) : c.rgb * (1.0 - k);
    } else {
        float tint = step * TINT_PER_STEP;
        rgb = whiten != 0 ? c.rgb + (1.0 - c.rgb) * tint : c.rgb * (1.0 - tint);
    }
    if (extended != 0) {
        // open_pod_mesh::sky::HorizonFill::brightness.
        rgb *= haze != 0
            ? clamp(1.0 + sinElevation / edgeFade, 0.0, 1.0)
            : clamp(1.0 + (sinElevation - skyNear) / edgeFade, 0.0, 1.0);
    }
    finalColor = vec4(rgb, 1.0);
}
";

/// The background panorama (`open_pod_mesh::sky::Panorama::texel`), in its own colours (light 57344).
const PANORAMA_FS: &str = r"#version 330
in vec3 worldPos;
uniform sampler2D texture0;
uniform vec3 eye;
uniform float tanStart;
uniform float tanEnd;
uniform int strips;
uniform int extended;
out vec4 finalColor;
const float PI = 3.14159265;
const float LAST_ROW = 63.0;
// Extended: band rows over which the image's edges fade into the sky.
const float EDGE_FADE = 6.0;
// Page texel of position p along the horizon and height h, wrapped along the horizon.
// BL3: row p / 4, column p % 4, height along x from the lower edge.
// BL4: strip p / 256, x p % 256, band top at the strip top.
vec4 bandTexel(float p, float h) {
    p = mod(p, 1024.0);
    h = clamp(h, 0.0, LAST_ROW);
    vec2 texel = strips != 0
        ? vec2(mod(p, 256.0), floor(p / 256.0) * 64.0 + LAST_ROW - h)
        : vec2(mod(p, 4.0) * 64.0 + h, floor(p / 4.0));
    return texelFetch(texture0, ivec2(texel), 0);
}
vec4 premultiplied(float p, float h) {
    vec4 c = bandTexel(p, h);
    return vec4(c.rgb * c.a, c.a);
}
void main() {
    vec3 dir = worldPos - eye;
    float t = dir.y / max(length(dir.xz), 1e-4);
    float height = (t - tanStart) / (tanEnd - tanStart) * LAST_ROW;
    // Position (u >> 7) & 1023 along the horizon (open_pod_mesh::sky::Panorama::texel).
    float u = ((atan(-dir.z, dir.x) / PI + 1.0) * 131072.0 + 131072.0) / 2.0 + 512.0;
    float position = u / 128.0;
    if (extended != 0) {
        // Filtered with its transparency, so the skyline is soft. Top and bottom fade out, the
        // bottom just below the band, so its lowest row does not streak.
        if (height > LAST_ROW || height < -EDGE_FADE) {
            discard;
        }
        vec2 at = vec2(position, max(height, 0.0)) - vec2(0.5);
        vec2 base = floor(at);
        vec2 f = at - base;
        vec4 c = mix(
            mix(premultiplied(base.x, base.y), premultiplied(base.x + 1.0, base.y), f.x),
            mix(premultiplied(base.x, base.y + 1.0), premultiplied(base.x + 1.0, base.y + 1.0), f.x),
            f.y);
        if (c.a <= 0.0) {
            discard;
        }
        float top = clamp((LAST_ROW - height) / EDGE_FADE, 0.0, 1.0);
        float bottom = clamp((height + EDGE_FADE) / EDGE_FADE, 0.0, 1.0);
        finalColor = vec4(c.rgb / c.a, c.a * top * bottom);
        return;
    }
    if (t < tanStart || t > tanEnd) {
        discard;
    }
    vec4 c = bandTexel(floor(floor(u) / 128.0), floor(height));
    if (c.a < 0.5) {
        discard;
    }
    finalColor = vec4(c.rgb, 1.0);
}
";

/// The 3dfx flare sprites: `grColorCombine` gives `texel·a + rgb`, and the colour key is on, so
/// black texels add nothing at all.
pub(crate) const GLIDE_FLARE_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
uniform sampler2D texture0;
out vec4 finalColor;
void main() {
    vec4 texel = texture(texture0, fragTexCoord);
    if (max(texel.r, max(texel.g, texel.b)) < 0.5 / 255.0) {
        discard;
    }
    finalColor = vec4(texel.rgb * fragColor.a + fragColor.rgb, 1.0);
}
";

/// Radius of the cylinders around the eye that carry the sky's pixels, and their facets.
const CYLINDER_RADIUS: f32 = 10.0;
const CYLINDER_SEGMENTS: usize = 48;
/// Elevation tangent added beyond a band's edges (about 0.6°): a pixel on the cylinder's edge
/// lies where the shader gives nothing anyway, with MSAA too.
const BAND_MARGIN: f32 = 0.01;
/// Rows the extended panorama fades out below its band (`EDGE_FADE` in its shader).
const PANORAMA_FADE_ROWS: f32 = 6.0;
/// The panorama band's last row (`LAST_ROW` in its shader): its height in rows.
const LAST_PANORAMA_ROW: f32 = 63.0;
/// Distance at which the sun's screen position is projected.
const SUN_DISTANCE: f32 = 1000.0;

struct Pass {
    model: GpuModel,
    shader: Shader,
    eye: i32,
    /// The plane's scroll; [`NO_UNIFORM`] in the panorama.
    scroll: i32,
    _texture: GpuTexture,
}

/// Sky plane, panorama and the 3dfx flare page on the GPU.
pub struct GpuSky {
    plane: Option<(Pass, SkyPlane)>,
    panorama: Option<Pass>,
    /// BL4: the flare page and its shader.
    flare: Option<(GpuTexture, Shader)>,
}

impl GpuSky {
    /// Uploads the sky of a track.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        sky: &SkyView,
        profile: RenderProfile,
        style: SkyStyle,
    ) -> Result<Self, RenderError> {
        let plane = sky
            .plane
            .as_ref()
            .map(|p| {
                upload_plane(rl, thread, p, profile, style, sky.horizon_fill())
                    .map(|pass| (pass, p.clone()))
            })
            .transpose()?;
        let panorama = sky
            .panorama
            .as_ref()
            .map(|p| upload_panorama(rl, thread, p, profile, style))
            .transpose()?;
        // Glide samples it bilinearly (`grTexFilterMode`).
        let flare = sky
            .flare_page
            .as_ref()
            .map(|page| {
                let texture = GpuTexture::upload(rl, thread, page, Filtering::Bilinear)?;
                let shader =
                    rl.load_shader_from_memory(thread, Some(SPRITE_VS), Some(GLIDE_FLARE_FS));
                Ok::<_, RenderError>((texture, shader))
            })
            .transpose()?;
        Ok(Self {
            plane,
            panorama,
            flare,
        })
    }

    /// Whether the track has the 3dfx flare page (BL4).
    pub fn has_flare_page(&self) -> bool {
        self.flare.is_some()
    }

    /// Draws the 3dfx flare (`open_pod_mesh::glide_flare`) over the scene, additively
    /// (`grAlphaBlendFunction(ONE, ONE)`). Sprites go through [`GLIDE_FLARE_FS`]: `rgb`
    /// rides in the vertex colour, `alpha` in the vertex alpha.
    pub fn draw_glide_flare(
        &mut self,
        d: &mut (impl RaylibBlendModeExt + RaylibShaderModeExt + RaylibDraw),
        sprites: &[Sprite],
        rays: &[Ray],
    ) {
        let Some((page, shader)) = &mut self.flare else {
            return;
        };
        let to_u8 = |x: f32| (x * 255.0).round().clamp(0.0, 255.0) as u8;
        let mut d = d.begin_blend_mode(BlendMode::BLEND_ADDITIVE);
        d.rl_draw(DrawMode::Lines, |v| {
            for ray in rays {
                let grey = to_u8(RAY_GREY * RAY_START_ALPHA);
                v.color4ub(Color::new(grey, grey, grey, 255));
                v.vertex2f(ray.from.x, ray.from.y);
                // Additive: black at the tip adds nothing, i.e. alpha 0.
                v.color4ub(Color::new(0, 0, 0, 255));
                v.vertex2f(ray.to.x, ray.to.y);
            }
        });
        let mut d = d.begin_shader_mode(shader);
        d.rl_set_texture(page.raw());
        d.rl_draw(DrawMode::Quads, |v| {
            for s in sprites {
                let [r, g, b] = s.rgb.map(to_u8);
                v.color4ub(Color::new(r, g, b, to_u8(s.alpha)));
                for quad in s.quads() {
                    // Counter-clockwise on screen (y down), so raylib keeps them.
                    for (p, uv) in quad.iter().rev() {
                        v.texcoord2f(uv.x, uv.y);
                        v.vertex2f(p.x, p.y);
                    }
                }
            }
        });
        d.rl_disable_texture();
    }

    /// Draws the sky behind everything: call first inside 3-D mode. Neither part writes depth, so
    /// the world drawn afterwards covers them, as in the game.
    pub fn draw<D: RaylibDraw3D + RaylibDraw>(&mut self, d: &mut D, eye: Vec3, seconds: f32) {
        d.rl_disable_depth_test();
        d.rl_disable_backface_culling();
        if let Some((pass, plane)) = &mut self.plane
            && plane.is_visible_from(eye)
        {
            pass.shader
                .set_shader_value(pass.scroll, seconds * plane.scroll_per_second);
            pass.shader.set_shader_value(pass.eye, convert::vec3(eye));
            pass.model.set_transform(Mat4::from_translation(eye));
            pass.model.draw(d, FillMode::Solid);
        }
        if let Some(pass) = &mut self.panorama {
            pass.shader.set_shader_value(pass.eye, convert::vec3(eye));
            pass.model.set_transform(Mat4::from_translation(eye));
            pass.model.draw(d, FillMode::Solid);
        }
        d.rl_enable_backface_culling();
        d.rl_enable_depth_test();
    }
}

fn upload_plane(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    plane: &SkyPlane,
    profile: RenderProfile,
    style: SkyStyle,
    fill: HorizonFill,
) -> Result<Pass, RenderError> {
    let sampling = match style {
        SkyStyle::Original => filtering(profile),
        SkyStyle::Extended => Filtering::Trilinear,
    };
    let texture = GpuTexture::upload(rl, thread, &plane.image, sampling)?;
    let mut shader = rl.load_shader_from_memory(thread, Some(SKY_VS), Some(PLANE_FS));
    let s = plane.shading;
    let mut set = |name: &str, value: f32| {
        let loc = shader.get_shader_location(name);
        shader.set_shader_value(loc, value);
    };
    set("texelsPerUnit", plane.texels_per_unit);
    set("centredScale", centred_scale());
    set("skyNear", SKY_NEAR);
    set("horizonSin", HORIZON_SIN);
    set("edgeFade", SKY_EDGE_FADE);
    set("planeHeight", plane.height);
    set("shadeStart", s.start);
    set("shadeSlope", s.slope);
    set("shadeMin", s.min);
    set("shadeMax", s.max);
    let loc = shader.get_shader_location("extended");
    shader.set_shader_value(loc, i32::from(style == SkyStyle::Extended));
    let loc = shader.get_shader_location("haze");
    shader.set_shader_value(loc, i32::from(fill == HorizonFill::Haze));
    let loc = shader.get_shader_location("centred");
    shader.set_shader_value(loc, i32::from(plane.centred));
    let loc = shader.get_shader_location("glide");
    shader.set_shader_value(loc, i32::from(profile == RenderProfile::Glide));
    let loc = shader.get_shader_location("whiten");
    shader.set_shader_value(loc, i32::from(s.tint == SkyTint::Whiten));
    // Down to where the shader last gives colour: the original stops at 10.5°, the extended one
    // fades to black (the clear colour) 2° below that, or 2° below the horizon with a haze.
    let lowest = match (style, fill) {
        (SkyStyle::Original, _) => SKY_NEAR,
        (SkyStyle::Extended, HorizonFill::Dark) => SKY_NEAR - SKY_EDGE_FADE,
        (SkyStyle::Extended, HorizonFill::Haze) => -SKY_EDGE_FADE,
    };
    let mut mesh = band_cylinder(tan_of_sin(lowest) - BAND_MARGIN, Top::Closed);
    mesh.append(&top_cap(), Mat4::IDENTITY);
    let mut model = GpuModel::upload(rl, thread, &mesh, Mat4::IDENTITY)?;
    model.set_material(&texture, &shader);
    Ok(Pass {
        model,
        eye: shader.get_shader_location("eye"),
        scroll: shader.get_shader_location("scroll"),
        shader,
        _texture: texture,
    })
}

fn upload_panorama(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    panorama: &Panorama,
    profile: RenderProfile,
    style: SkyStyle,
) -> Result<Pass, RenderError> {
    let texture = GpuTexture::upload(rl, thread, &panorama.image, filtering(profile))?;
    let mut shader = rl.load_shader_from_memory(thread, Some(SKY_VS), Some(PANORAMA_FS));
    for (name, value) in [
        ("tanStart", panorama.tan_start),
        ("tanEnd", panorama.tan_end),
    ] {
        let loc = shader.get_shader_location(name);
        shader.set_shader_value(loc, value);
    }
    let loc = shader.get_shader_location("extended");
    shader.set_shader_value(loc, i32::from(style == SkyStyle::Extended));
    let loc = shader.get_shader_location("strips");
    shader.set_shader_value(loc, i32::from(panorama.layout == PanoramaLayout::Strips));
    // The band only, and the rows the extended style fades out below it.
    let (start, end) = (panorama.tan_start, panorama.tan_end);
    let below = match style {
        SkyStyle::Original => 0.0,
        SkyStyle::Extended => PANORAMA_FADE_ROWS / LAST_PANORAMA_ROW * (end - start),
    };
    let mesh = band_cylinder(start - below - BAND_MARGIN, Top::Open(end + BAND_MARGIN));
    let mut model = GpuModel::upload(rl, thread, &mesh, Mat4::IDENTITY)?;
    model.set_material(&texture, &shader);
    Ok(Pass {
        model,
        eye: shader.get_shader_location("eye"),
        scroll: NO_UNIFORM,
        shader,
        _texture: texture,
    })
}

/// The upper end of a [`band_cylinder`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Top {
    /// At this elevation tangent.
    Open(f32),
    /// At 45°, to meet [`top_cap`].
    Closed,
}

/// A cylinder of flat facets around the eye, covering every direction from elevation tangent
/// `low` up to its top. A facet's middle lies nearer the axis than its edges, so its elevation
/// there is steeper: the ends are placed so that the whole facet covers the band.
///
/// ```text
///   edge ─── middle ─── edge     a rim at height y: tangent y/r at the edges, y/(r·cos) in
///      r    r·cos(π/n)    r      the middle; the lower rim takes the larger, the upper the smaller
/// ```
fn band_cylinder(low: f32, top: Top) -> TriMesh {
    let inner = (std::f32::consts::PI / CYLINDER_SEGMENTS as f32).cos();
    let r = CYLINDER_RADIUS;
    let bottom = if low > 0.0 { low * r * inner } else { low * r };
    let top = match top {
        Top::Open(high) if high > 0.0 => high * r,
        Top::Open(high) => high * r * inner,
        Top::Closed => r,
    };
    let mut mesh = TriMesh::default();
    for k in 0..CYLINDER_SEGMENTS {
        let (p, q) = (rim_point(k), rim_point(k + 1));
        mesh.append(
            &flat_mesh(&[
                Vec3::new(p.x, bottom, p.y),
                Vec3::new(q.x, bottom, q.y),
                Vec3::new(q.x, top, q.y),
                Vec3::new(p.x, top, p.y),
            ]),
            Mat4::IDENTITY,
        );
    }
    mesh
}

/// The lid of a closed [`band_cylinder`]: a fan over its upper rim.
fn top_cap() -> TriMesh {
    let r = CYLINDER_RADIUS;
    let mut positions = vec![Vec3::new(0.0, r, 0.0)];
    positions.extend((0..CYLINDER_SEGMENTS).map(|k| {
        let p = rim_point(k);
        Vec3::new(p.x, r, p.y)
    }));
    let n = CYLINDER_SEGMENTS as u32;
    let indices = (0..n).flat_map(|k| [0, 1 + k, 1 + (k + 1) % n]).collect();
    let count = positions.len();
    TriMesh {
        positions,
        normals: vec![Vec3::Y; count],
        uvs: vec![Vec2::ZERO; count],
        colors: vec![[255; 4]; count],
        indices,
    }
}

/// Corner `k` of the cylinders' rims, in the horizontal plane.
fn rim_point(k: usize) -> Vec2 {
    let a = k as f32 / CYLINDER_SEGMENTS as f32 * std::f32::consts::TAU;
    Vec2::from_angle(a) * CYLINDER_RADIUS
}

/// The elevation tangent of a unit-direction height.
fn tan_of_sin(sin: f32) -> f32 {
    sin / (1.0 - sin * sin).sqrt()
}

/// A quad as two triangles; the shaders compute everything from the position.
fn flat_mesh(corners: &[Vec3; 4]) -> TriMesh {
    TriMesh {
        positions: corners.to_vec(),
        normals: vec![Vec3::Y; 4],
        uvs: vec![Vec2::ZERO; 4],
        colors: vec![[255; 4]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// Screen position of the sun for drawing the flare, if the sun is in front of the camera and
/// inside the view of this size with a 1-pixel margin, in its pixels.
pub fn sun_on_screen(
    rl: &RaylibHandle,
    camera: Camera3D,
    (width, height): (i32, i32),
    eye: Vec3,
    sun: Vec3,
) -> Option<Vec2> {
    let at = convert::vec3(eye + sun * SUN_DISTANCE);
    let p = rl.get_world_to_screen_ex(at, camera, width, height);
    let (w, h) = (width as f32, height as f32);
    (p.x >= 1.0 && p.y >= 1.0 && p.x < w - 1.0 && p.y < h - 1.0).then(|| Vec2::new(p.x, p.y))
}

/// Draws the lens flare triangles over the scene: white, alpha-blended with their opacity. The
/// window's anti-aliasing turns sub-pixel rays faint.
pub fn draw_flare(d: &mut impl RaylibDraw, triangles: &[FlareTriangle]) {
    d.rl_draw(DrawMode::Triangles, |v| {
        for t in triangles {
            // raylib culls 2-D triangles that are not counter-clockwise on screen (y down).
            let [a, b, c] = t.points;
            let order = if (b - a).perp_dot(c - a) > 0.0 {
                [0, 2, 1]
            } else {
                [0, 1, 2]
            };
            for k in order {
                let to_u8 = |x: f32| (x * 255.0).round() as u8;
                v.color4ub(Color::new(u8::MAX, u8::MAX, u8::MAX, to_u8(t.opacity[k])));
                v.vertex2f(t.points[k].x, t.points[k].y);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Elevation tangents along a mesh's rims at `y`, facet edge to facet edge.
    fn rim_tangents(mesh: &TriMesh, y: f32) -> Vec<f32> {
        let rim: Vec<Vec3> = mesh
            .positions
            .iter()
            .copied()
            .filter(|p| (p.y - y).abs() < 1e-6)
            .collect();
        rim.chunks(2)
            .flat_map(|edge| {
                (0..=10).map(move |k| {
                    let p = edge[0].lerp(edge[1], k as f32 / 10.0);
                    p.y / Vec2::new(p.x, p.z).length()
                })
            })
            .collect()
    }

    fn heights(mesh: &TriMesh) -> (f32, f32) {
        let ys = mesh.positions.iter().map(|p| p.y);
        (
            ys.clone().fold(f32::MAX, f32::min),
            ys.fold(f32::MIN, f32::max),
        )
    }

    /// Every facet reaches the band's edges, in its middle too, above and below the horizon.
    #[test]
    fn cylinders_cover_their_band() {
        for (low, high) in [(-0.3, 0.25), (0.15, 0.45), (-0.2, -0.05)] {
            let mesh = band_cylinder(low, Top::Open(high));
            let (bottom, top) = heights(&mesh);
            assert!(rim_tangents(&mesh, bottom).iter().all(|&t| t <= low + 1e-6));
            assert!(rim_tangents(&mesh, top).iter().all(|&t| t >= high - 1e-6));
        }
    }

    /// The lid meets the side at 45°.
    #[test]
    fn a_closed_cylinder_meets_its_cap() {
        let (_, top) = heights(&band_cylinder(0.1, Top::Closed));
        let (low, high) = heights(&top_cap());
        assert!((low - top).abs() < 1e-6 && (high - top).abs() < 1e-6);
        assert_eq!(top_cap().indices.len(), 3 * CYLINDER_SEGMENTS);
    }

    #[test]
    fn heights_become_tangents() {
        assert!((tan_of_sin(0.6) - 0.75).abs() < 1e-6);
        assert!((tan_of_sin(-0.6) + 0.75).abs() < 1e-6);
    }
}
