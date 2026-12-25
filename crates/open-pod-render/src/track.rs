// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Mat4, Vec3};
use open_pod_formats::track::AnimationFrame;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{
    DynamicLighting, Headlight, LayerKind, LitVertex, SignPlace, TrackScene, TriMesh, light,
};
use raylib::prelude::*;

use crate::convert::vec3;
use crate::frustum::{BoundingSphere, Culling};
use crate::gpu::{Switch, set_depth_writes};
use crate::lit::{LitLocations, SpecularView};
use crate::uniforms::UniformCache;
use crate::{FillMode, Filtering, GpuModel, GpuTexture, RenderError};

/// Headlights at once: every racer's.
const MAX_HEADLIGHTS: usize = 8;

/// GLSL of the headlights' light index at a world point, summed (`open_pod_mesh::Headlight::index_at`).
macro_rules! headlights_glsl {
    () => {
        r"#version 330
const int MAX_LAMPS = 8;
uniform int lampCount;
uniform vec3 lampPosition[MAX_LAMPS];
uniform vec3 lampAxis[MAX_LAMPS];
// Length, squared tangent of the half angle, intensity.
uniform vec3 lampShape[MAX_LAMPS];
float headlights(vec3 at) {
    float sum = 0.0;
    for (int i = 0; i < lampCount; i++) {
        vec3 d = at - lampPosition[i];
        float a = dot(d, lampAxis[i]);
        vec3 shape = lampShape[i];
        if (a > 0.0 && a < shape.x) {
            float across = (dot(d, d) - a * a) / (a * a * shape.y);
            float along = 1.0 - a / shape.x;
            sum += shape.z * max(1.0 - across, 0.0) * along * along;
        }
    }
    return sum;
}
"
    };
}

/// Vertex shader of track geometry: raylib's inputs plus the view depth for the game view
/// and the place in the world for the headlights. For Glide it splits the vertex's light `s`
/// (the doubled colour) into the α and the grey PODX3DFX gives a vertex, which Glide then
/// interpolates each on its own: across a face whose vertices lie on both sides of the plain
/// light, `texel·α + grey` is not the split of the interpolated `s`.
///
/// View and projection apply one after the other, here and in the other 3-D shaders: far from the
/// origin, one combined matrix rounds depth and `w` apart, and the road swallowed the car's shadow.
pub(crate) const TRACK_VS: &str = r"#version 330
in vec3 vertexPosition;
in vec2 vertexTexCoord;
in vec4 vertexColor;
uniform mat4 matProjection;
uniform mat4 matView;
uniform mat4 matModel;
centroid out vec2 fragTexCoord;
out vec4 fragColor;
out vec3 fragAlpha;
out vec3 fragGrey;
out float fragDepth;
out vec3 fragWorld;
void main() {
    vec4 world = matModel * vec4(vertexPosition, 1.0);
    fragTexCoord = vertexTexCoord;
    fragColor = vertexColor;
    fragAlpha = min(2.0 * vertexColor.rgb, 1.0);
    fragGrey = max(2.0 * vertexColor.rgb - 1.0, 0.0);
    fragWorld = world.xyz;
    fragDepth = -(matView * world).z;
    gl_Position = matProjection * (matView * world);
}
";

/// Vertex shader of what the game lights at every draw: game objects (decorations, animated
/// objects) and cars (`open_pod_mesh::LitVertex`). Its outputs are those of [`TRACK_VS`].
///
/// The light index of a vertex (`open_pod_mesh::CarLighting::index`):
/// * in the open, the ambient plus the highlight of the light direction (with `viewLit`, the
///   view reflected about the normal: `ObjectLight::highlight`; without, the normal:
///   `ObjectLight::index`), plus the local light sources;
/// * in a tunnel (`lightMode` 1), the local light sources, or the tunnel level without any;
///
/// plus the vertex's fixed light (`vertexTexCoord2.x`: an object's light sources) and the other
/// cars' headlights. Its table row (`light::table_row`), or a repair tint's factors, gives the
/// colour as `VertexMaterial::color` does, by how the vertex takes the light (`vertexTexCoord2.y`:
/// `open_pod_mesh::VertexLighting`).
///
/// A car's wheels turn within its mesh: `vertexTexCoord2.y` also names a vertex's wheel, whose
/// matrix comes before the body's.
pub(crate) const LIT_VS: &str = r"#version 330
in vec3 vertexPosition;
in vec2 vertexTexCoord;
in vec4 vertexColor;
in vec3 vertexNormal;
in vec2 vertexTexCoord2;
uniform mat4 matProjection;
uniform mat4 matView;
uniform mat4 matModel;
uniform int glide;
uniform int ambient;
// The direction the light travels and the camera's, unit length; with viewLit 0 no view.
uniform vec3 lightDirection;
uniform vec3 viewForward;
uniform int viewLit;
uniform int lightMode;
uniform int tunnelLevel;
// open_pod_mesh::light_source::LightSource: kind and diffusion; radius, intensity, tan²θ.
const int MAX_SOURCES = 16;
uniform int sourceCount;
uniform ivec2 sourceKind[MAX_SOURCES];
uniform vec3 sourcePosition[MAX_SOURCES];
uniform vec3 sourceAxisX[MAX_SOURCES];
uniform vec3 sourceAxisY[MAX_SOURCES];
uniform vec3 sourceAxisZ[MAX_SOURCES];
uniform vec3 sourceSize[MAX_SOURCES];
// open_pod_mesh::Headlight, per vertex: position, axis; radius, tan²θ, intensity.
const int MAX_LAMPS = 8;
uniform int vertexLampCount;
uniform vec3 vertexLampPosition[MAX_LAMPS];
uniform vec3 vertexLampAxis[MAX_LAMPS];
uniform vec3 vertexLampShape[MAX_LAMPS];
// A car in a repair zone: every vertex on these factors instead of its light.
uniform int tinted;
uniform ivec3 tintFactors;
// A car's wheels within its body, in the order of CarPart::WHEELS.
const int WHEELS = 4;
uniform mat4 wheelMatrices[WHEELS];
centroid out vec2 fragTexCoord;
out vec4 fragColor;
out vec3 fragAlpha;
out vec3 fragGrey;
out float fragDepth;
out vec3 fragWorld;
// vertexTexCoord2.y (gpu::vertex_code): the lighting in the low bits, above them the wheel,
// 1 up; 0 is the body.
const int LIGHTING_BITS = 2;
const int LIGHTING_MASK = 3;
// open_pod_mesh::VertexLighting.
const int LIGHT_TEXTURE = 1;
const int LIGHT_COLOR = 2;
const int TUNNEL = 1;
const int SPHERE = 0;
const int CYLINDER = 1;
const int CONE = 2;
const int LINEAR = 1;
const int SQUARE = 2;
const float DIRECTIONAL_WEIGHT = 5000.0;
const int MAX_LIGHT = 16382;
const int ROW_SHIFT = 8;
const int PLAIN_ROW = 32;
const int FACTOR_PER_ROW = 4;
const int PLAIN_FACTOR = 128;
// light::shade_glide: 8/255 per row below the plain row, 4 grey per row above.
const int ROW_STEP = 8;
const int GLIDE_GREY_STEP = 4;

// Rounded half away from zero, as Rust's f32::round.
int rounded(float v) {
    return int(sign(v) * floor(abs(v) + 0.5));
}

// The sphere's and the cylinder's fall-off at q = distance² / radius², inside.
float falloff(float q, int diffusion) {
    if (diffusion == LINEAR) {
        return 1.0 - (1.5 - 0.5 * q) * q;
    }
    return diffusion == SQUARE ? 1.0 - q : 1.0;
}

// LightSource::index_at.
int sourceAt(int i, vec3 p) {
    vec3 d = p - sourcePosition[i];
    float radius = sourceSize[i].x;
    float r2 = radius * radius;
    if (r2 <= 0.0) {
        return 0;
    }
    float x = dot(sourceAxisX[i], d);
    float y = dot(sourceAxisY[i], d);
    float a = dot(sourceAxisZ[i], d);
    int kind = sourceKind[i].x;
    int diffusion = sourceKind[i].y;
    float f;
    if (kind == SPHERE || kind == CYLINDER) {
        float q = (kind == SPHERE ? dot(d, d) : x * x + y * y) / r2;
        if (q >= 1.0) {
            return 0;
        }
        f = falloff(q, diffusion);
    } else if (kind == CONE) {
        float tan2 = sourceSize[i].z;
        if (a <= 0.0 || a >= radius || tan2 <= 0.0) {
            return 0;
        }
        float w = a * a * tan2 - x * x - y * y;
        if (w <= 0.0) {
            return 0;
        }
        f = w / (r2 * tan2);
        if (diffusion == LINEAR) {
            f *= 1.0 - a / radius;
        } else if (diffusion == SQUARE) {
            f *= 1.0 - a * a / r2;
        }
    } else {
        return 0;
    }
    return rounded(sourceSize[i].y * f);
}

// Headlight::index_at, summed.
int lampsAt(vec3 p) {
    int sum = 0;
    for (int i = 0; i < vertexLampCount; i++) {
        vec3 d = p - vertexLampPosition[i];
        float a = dot(vertexLampAxis[i], d);
        vec3 shape = vertexLampShape[i];
        if (a > 0.0 && a < shape.x) {
            float across = (dot(d, d) - a * a) / (a * a * shape.y);
            float along = 1.0 - a / shape.x;
            sum += int(shape.z * max(1.0 - across, 0.0) * along * along);
        }
    }
    return sum;
}

int lightIndex(vec3 p, vec3 normal) {
    int local = 0;
    for (int i = 0; i < sourceCount; i++) {
        local += sourceAt(i, p);
    }
    if (lightMode == TUNNEL) {
        return local == 0 ? tunnelLevel : local;
    }
    vec3 towards = viewLit != 0 ? viewForward - 2.0 * dot(normal, viewForward) * normal : normal;
    float facing = max(-dot(towards, lightDirection), 0.0);
    return ambient + int(facing * DIRECTIONAL_WEIGHT) + local;
}

// A channel on a shading factor, halved and rounded up: the fragment shader doubles it.
int shaded(int c, int factor) {
    int s;
    if (glide != 0) {
        int row = factor / FACTOR_PER_ROW;
        s = row < PLAIN_ROW ? c * ROW_STEP * row / 255 : c + GLIDE_GREY_STEP * (row - PLAIN_ROW);
    } else {
        s = factor < PLAIN_FACTOR ? (c * factor) >> 7
                                  : c + (((255 - c) * (factor - PLAIN_FACTOR)) >> 7);
    }
    return (min(s, 255) + 1) / 2;
}

vec4 lit(vec4 color, vec3 p, vec3 normal, int light) {
    if (light != LIGHT_TEXTURE && light != LIGHT_COLOR) {
        return color;
    }
    ivec3 factors = tintFactors;
    if (tinted == 0) {
        int index = lightIndex(p, normal) + int(round(vertexTexCoord2.x)) + lampsAt(p);
        factors = ivec3(FACTOR_PER_ROW * (clamp(index, 0, MAX_LIGHT) >> ROW_SHIFT));
    }
    if (light == LIGHT_TEXTURE) {
        return vec4(vec3((255 * factors + PLAIN_FACTOR) / 256) / 255.0, color.a);
    }
    ivec3 c = ivec3(round(color.rgb * 255.0));
    ivec3 s = ivec3(shaded(c.r, factors.r), shaded(c.g, factors.g), shaded(c.b, factors.b));
    return vec4(vec3(s) / 255.0, color.a);
}

void main() {
    int code = int(vertexTexCoord2.y + 0.5);
    int wheel = code >> LIGHTING_BITS;
    vec4 position = vec4(vertexPosition, 1.0);
    vec3 normal = vertexNormal;
    if (wheel > 0) {
        position = wheelMatrices[wheel - 1] * position;
        normal = mat3(wheelMatrices[wheel - 1]) * normal;
    }
    vec4 world = matModel * position;
    normal = mat3(matModel) * normal;
    normal = dot(normal, normal) > 0.0 ? normalize(normal) : vec3(0.0);
    vec4 color = lit(vertexColor, world.xyz, normal, code & LIGHTING_MASK);
    fragTexCoord = vertexTexCoord;
    fragColor = color;
    fragAlpha = min(2.0 * color.rgb, 1.0);
    fragGrey = max(2.0 * color.rgb - 1.0, 0.0);
    fragWorld = world.xyz;
    fragDepth = -(matView * world).z;
    gl_Position = matProjection * (matView * world);
}
";

/// Fragment shader of track geometry: the 16-bit shading tables (`open_pod_mesh::build_lit_mesh`).
/// The doubled vertex colour `s` scales the texel up to 1 and whitens it above. Colour-keyed
/// faces drop their black texels; vertex alpha is that flag, so the output is opaque.
/// Other alpha values mark unlit faces (`open_pod_mesh::UNLIT_ALPHA`), which the fog skips, and
/// stippled ones (`open_pod_mesh::STIPPLE_ALPHA`).
///
/// In the game view the race fog darkens towards black from 10 units before the race
/// set-up's far plane, and the track's far plane clips (`open_pod_mesh::light`). The fog term is added to `s` *(exact for textured
/// faces, whose vertex colour is a grey light value)*.
///
/// The headlights add to `s` likewise, per pixel *(port: the game lights the vertices, which is
/// coarse on the road's large faces)*; in Glide to the α up to 1, the rest to the grey.
pub(crate) const TRACK_FS: &str = concat!(
    headlights_glsl!(),
    r"
centroid in vec2 fragTexCoord;
in vec4 fragColor;
in vec3 fragAlpha;
in vec3 fragGrey;
in float fragDepth;
in vec3 fragWorld;
uniform sampler2D texture0;
uniform vec4 colDiffuse;
uniform int gameView;
uniform float fogStart;
uniform float fogRate;
uniform float drawDistance;
uniform int glide;
// Added in Glide: a car's repair flash (open_pod_mesh::light::repair_emissive).
uniform vec3 emissive;
out vec4 finalColor;
// Glide (PODX3DFX): above the plain colour the light adds grey, 4 per row of 1/32.
const float GLIDE_GREY = 128.0 / 255.0;
const vec2 STIPPLE_BAND = vec2(0.1, 0.25);
// The light index of the plain colour, `s` = 1, and the brightest `s`.
const float PLAIN_LIGHT = 8192.0;
const float FULL_LIGHT = 2.0;
void main() {
    vec4 texel = texture(texture0, fragTexCoord);
    if (fragColor.a < 0.5 && max(texel.r, max(texel.g, texel.b)) < 0.5 / 255.0) {
        discard;
    }
    // open_pod_mesh::STIPPLE_ALPHA: PODMMX's checkerboard filler writes every other pixel.
    bool stippled = fragColor.a > STIPPLE_BAND.x && fragColor.a < STIPPLE_BAND.y;
    if (stippled && ((int(gl_FragCoord.x) ^ int(gl_FragCoord.y)) & 1) == 0) {
        discard;
    }
    bool unlit = fragColor.a > 0.25 && fragColor.a < 0.75;
    if (gameView != 0 && fragDepth > drawDistance) {
        discard;
    }
    float lamps = lampCount > 0 && !unlit ? headlights(fragWorld) / PLAIN_LIGHT : 0.0;
    vec3 lit;
    if (glide != 0) {
        vec3 alpha = min(fragAlpha + lamps, 1.0);
        vec3 grey = min(fragGrey + (fragAlpha + lamps - alpha), FULL_LIGHT - 1.0);
        lit = min(texel.rgb * alpha + GLIDE_GREY * grey + emissive, 1.0);
    } else {
        vec3 s = min(2.0 * fragColor.rgb + lamps, FULL_LIGHT);
        if (gameView != 0 && !unlit) {
            s = max(s + max(fragDepth - fogStart, 0.0) * fogRate, 0.0);
        }
        vec3 above = max(s - 1.0, 0.0);
        lit = texel.rgb * min(s, 1.0) + (1.0 - texel.rgb) * above;
    }
    finalColor = vec4(lit * colDiffuse.rgb, colDiffuse.a);
}
"
);

/// Vertex shader of the 3dfx mirror faces: the vertex light (`light::mirror_light`), in the game
/// view fogged by its depth, gives the grey (`light::mirror_grey`), interpolated as Glide does. The
/// fog only takes the grey: the texel stays.
pub(crate) const MIRROR_VS: &str = concat!(
    headlights_glsl!(),
    r"
in vec3 vertexPosition;
in vec2 vertexTexCoord;
in vec4 vertexColor;
uniform mat4 matProjection;
uniform mat4 matView;
uniform mat4 matModel;
uniform int gameView;
uniform float fogStart;
uniform float fogRate;
uniform float lightStep;
centroid out vec2 fragTexCoord;
out vec4 fragColor;
out float fragDepth;
const float MAX_LIGHT = 16382.0;
void main() {
    fragTexCoord = vertexTexCoord;
    vec4 world = matModel * vec4(vertexPosition, 1.0);
    fragDepth = -(matView * world).z;
    float light = vertexColor.g * 255.0 * lightStep + headlights(world.xyz);
    if (gameView != 0) {
        light += max(fragDepth - fogStart, 0.0) * fogRate;
    }
    int vertex = min(int(clamp(light, 0.0, MAX_LIGHT)) >> 1, 8191) & 32640;
    int grey = vertex < 4096 ? vertex >> 6 : ((vertex >> 6) & 63) + 32;
    fragColor = vec4(vec3(float(grey) / 255.0), vertexColor.a);
    gl_Position = matProjection * (matView * world);
}
"
);

/// Fragment shader of the 3dfx mirror faces: `texel·α + grey`, blended with α over the reflected
/// cars ([`GpuTrack::draw_mirrors`]).
pub(crate) const MIRROR_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
in float fragDepth;
uniform sampler2D texture0;
uniform int gameView;
uniform float drawDistance;
uniform float alpha;
out vec4 finalColor;
void main() {
    if (gameView != 0 && fragDepth > drawDistance) {
        discard;
    }
    vec3 lit = min(texture(texture0, fragTexCoord).rgb * alpha + fragColor.rgb, 1.0);
    finalColor = vec4(lit, alpha);
}
";

/// Fragment shader of the wrong-way sign, PODX3DFX's pass 11 (`open_pod_mesh::light::sign_color`):
/// `texel·α + rgb`, blended over the view by α.
pub(crate) const SIGN_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
uniform sampler2D texture0;
out vec4 finalColor;
void main() {
    vec3 texel = texture(texture0, fragTexCoord).rgb;
    finalColor = vec4(min(texel * fragColor.a + fragColor.rgb, 1.0), fragColor.a);
}
";

/// raylib meshes index vertices with `u16`.
const MAX_VERTICES: usize = u16::MAX as usize;

/// A track layer on the GPU, or a piece of it.
struct TrackLayer {
    kind: LayerKind,
    sector: usize,
    /// Around the whole layer, in world space: layers do not move.
    bounds: BoundingSphere,
    model: GpuModel,
}

/// A [`TrackScene`] uploaded to the GPU: one texture per atlas, each layer split into models
/// small enough for 16-bit indices, the animated objects and every variant of the animated
/// faces.
pub struct GpuTrack {
    layers: Vec<TrackLayer>,
    /// Per animated object, its pieces, whether it is drawn (a single play can end) and the
    /// sector it is drawn with (`None`: any).
    objects: Vec<(Vec<GpuModel>, bool, Option<usize>)>,
    /// Per decoration that moves, its pieces, whether it is still on the track, and the sector
    /// it is drawn with (`None`: any).
    movable: Vec<(Vec<GpuModel>, bool, Option<usize>)>,
    /// Per animated face group, its sector and per variant its pieces.
    faces: Vec<(usize, Vec<Vec<GpuModel>>)>,
    /// Variant currently shown per face group.
    face_variant: Vec<usize>,
    /// The wrong-way sign's parts, a model each.
    sign: Vec<GpuModel>,
    locations: Locations,
    /// The objects' shader ([`LIT_VS`]): decorations, animated objects and decorations that
    /// move, lit at every draw.
    objects_lit: ObjectShader,
    // Materials only borrow these; declared last so they are dropped last.
    _textures: Vec<GpuTexture>,
    shader: Shader,
    _sign_shader: Shader,
    mirror_shader: Shader,
    mirror_game_view: i32,
    lamps: LampLocations,
    mirror_lamps: LampLocations,
}

/// The objects' shader and where it takes what the track's shader does not.
struct ObjectShader {
    shader: Shader,
    locations: Locations,
    lamps: LampLocations,
    lit: LitLocations,
    /// The light's uniforms last set.
    uniforms: UniformCache,
}

impl ObjectShader {
    fn load(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        scene: &TrackScene,
        profile: RenderProfile,
    ) -> Self {
        let (shader, locations) =
            load_track_shader(rl, thread, LIT_VS, scene.draw_distance, profile);
        let lit = LitLocations::of(&shader);
        let light = scene.object_light;
        let mut cache = UniformCache::default();
        let mut uniforms = cache.bind(&shader);
        lit.set_light(&mut uniforms, light.ambient(), light.direction());
        lit.set_view(&mut uniforms, SpecularView::Off);
        Self {
            lamps: LampLocations::of(&shader),
            lit,
            uniforms: cache,
            shader,
            locations,
        }
    }
}

struct Locations {
    game_view: i32,
    fog_start: i32,
    fog_rate: i32,
    draw_distance: i32,
}

/// Where a shader takes the headlights (`headlights_glsl`).
struct LampLocations {
    count: i32,
    position: i32,
    axis: i32,
    shape: i32,
}

impl LampLocations {
    fn of(shader: &Shader) -> Self {
        Self {
            count: shader.get_shader_location("lampCount"),
            position: shader.get_shader_location("lampPosition"),
            axis: shader.get_shader_location("lampAxis"),
            shape: shader.get_shader_location("lampShape"),
        }
    }

    fn set(&self, shader: &mut Shader, lamps: &[Headlight]) {
        let lamps = &lamps[..lamps.len().min(MAX_HEADLIGHTS)];
        shader.set_shader_value(self.count, lamps.len() as i32);
        if lamps.is_empty() {
            return;
        }
        let all = |of: fn(&Headlight) -> Vec3| -> Vec<Vector3> {
            lamps.iter().map(|lamp| vec3(of(lamp))).collect()
        };
        shader.set_shader_value_v(self.position, &all(|lamp| lamp.position));
        shader.set_shader_value_v(self.axis, &all(|lamp| lamp.axis));
        let shapes = all(|lamp| Vec3::new(lamp.radius, lamp.tan2, lamp.intensity));
        shader.set_shader_value_v(self.shape, &shapes);
    }
}

/// A mesh uploaded in pieces the GPU takes.
fn upload_pieces(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    mesh: &TriMesh,
    texture: &GpuTexture,
    shader: &Shader,
) -> Result<Vec<GpuModel>, RenderError> {
    mesh.split(MAX_VERTICES)
        .iter()
        .map(|piece| {
            let mut model = GpuModel::upload(rl, thread, piece, Mat4::IDENTITY)?;
            model.set_material(texture, shader);
            Ok(model)
        })
        .collect()
}

/// A game object's mesh uploaded in pieces for the objects' shader, each vertex with its
/// vertex of `lit`.
fn upload_lit_pieces(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    (mesh, lit): (&TriMesh, &DynamicLighting),
    texture: &GpuTexture,
    shader: &Shader,
) -> Result<Vec<GpuModel>, RenderError> {
    let vertices = lit.lit_vertices();
    mesh.split_with_sources(MAX_VERTICES)
        .iter()
        .map(|(piece, from)| {
            let piece_vertices: Vec<LitVertex> = from.iter().map(|&i| vertices[i]).collect();
            let mut model =
                GpuModel::upload_lit(rl, thread, piece, &piece_vertices, Mat4::IDENTITY)?;
            model.set_material(texture, shader);
            Ok(model)
        })
        .collect()
}

/// The wrong-way sign, uploaded whole so that its colours follow the part's vertices.
fn upload_sign(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    scene: &TrackScene,
    textures: &[GpuTexture],
) -> Result<(Shader, Vec<GpuModel>), RenderError> {
    let shader = rl.load_shader_from_memory(thread, Some(TRACK_VS), Some(SIGN_FS));
    let sign = scene
        .wrong_way
        .iter()
        .flat_map(|sign| &sign.parts)
        .map(|part| {
            let mut model = GpuModel::upload(rl, thread, &part.mesh, Mat4::IDENTITY)?;
            model.set_material(&textures[part.atlas], &shader);
            Ok(model)
        })
        .collect::<Result<Vec<_>, RenderError>>()?;
    Ok((shader, sign))
}

/// What a track is drawn for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackView {
    /// The race's look: its fog and far plane.
    Game,
    /// The whole track, unfogged, as the viewer shows it.
    Viewer,
}

impl GpuTrack {
    /// Uploads every layer of `scene`.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        scene: &TrackScene,
        profile: RenderProfile,
    ) -> Result<Self, RenderError> {
        let filtering = filtering(profile);
        let textures = scene
            .atlases
            .iter()
            .map(|atlas| GpuTexture::upload(rl, thread, atlas.image(), filtering))
            .collect::<Result<Vec<_>, _>>()?;
        let (shader, locations) =
            load_track_shader(rl, thread, TRACK_VS, scene.draw_distance, profile);
        let objects_lit = ObjectShader::load(rl, thread, scene, profile);

        let (mirror_shader, mirror_game_view) = load_mirror_shader(rl, thread, scene.draw_distance);

        let mut layers = Vec::new();
        for layer in &scene.layers {
            let texture = &textures[layer.atlas];
            let models = match (&layer.lit, layer.kind) {
                (Some(lit), _) => {
                    let lit_mesh = (&layer.mesh, lit);
                    upload_lit_pieces(rl, thread, lit_mesh, texture, &objects_lit.shader)?
                }
                (None, LayerKind::Mirror) => {
                    upload_pieces(rl, thread, &layer.mesh, texture, &mirror_shader)?
                }
                (None, LayerKind::Road | LayerKind::Decoration) => {
                    upload_pieces(rl, thread, &layer.mesh, texture, &shader)?
                }
            };
            let bounds = BoundingSphere::around(&layer.mesh.positions);
            layers.extend(models.into_iter().map(|model| TrackLayer {
                kind: layer.kind,
                sector: layer.sector,
                bounds,
                model,
            }));
        }
        let mut upload_lit = |mesh: &TriMesh, lit: &DynamicLighting, texture: &GpuTexture| {
            upload_lit_pieces(rl, thread, (mesh, lit), texture, &objects_lit.shader)
        };
        let mut objects = Vec::new();
        for object in &scene.animated_objects {
            let models = upload_lit(&object.mesh, &object.lit, &textures[object.atlas])?;
            objects.push((models, true, object.sector));
        }
        let mut movable = Vec::new();
        for object in &scene.movable_objects {
            let mut models = upload_lit(&object.mesh, &object.lit, &textures[object.atlas])?;
            for model in &mut models {
                model.set_transform(object.placed);
            }
            movable.push((models, true, None));
        }
        let faces = scene
            .animated_faces
            .iter()
            .map(|f| {
                let variants = f
                    .variants
                    .iter()
                    .map(|v| upload_pieces(rl, thread, v, &textures[f.atlas], &shader));
                Ok((f.sector, variants.collect::<Result<Vec<_>, _>>()?))
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
        let (sign_shader, sign) = upload_sign(rl, thread, scene, &textures)?;
        let lamps = LampLocations::of(&shader);
        let mirror_lamps = LampLocations::of(&mirror_shader);
        log::debug!(
            "uploaded {} track models, {} animated objects",
            layers.len(),
            objects.len()
        );
        Ok(Self {
            face_variant: vec![0; faces.len()],
            layers,
            objects,
            movable,
            faces,
            sign,
            locations,
            objects_lit,
            _textures: textures,
            shader,
            _sign_shader: sign_shader,
            mirror_shader,
            mirror_game_view,
            lamps,
            mirror_lamps,
        })
    }

    /// Moves the animated objects to where `shown` puts their placement (by its number; `None`
    /// hides it) and the animated faces to `seconds` after the start (see
    /// `open_pod_mesh::animation`).
    pub fn animate(
        &mut self,
        scene: &TrackScene,
        shown: impl Fn(usize) -> Option<AnimationFrame>,
        seconds: f32,
    ) {
        for ((models, drawn, _), object) in self.objects.iter_mut().zip(&scene.animated_objects) {
            let pose = shown(object.placement).map(|at| object.pose(at));
            *drawn = pose.is_some();
            for model in models.iter_mut() {
                model.set_transform(pose.unwrap_or(Mat4::IDENTITY));
            }
        }
        for (variant, faces) in self.face_variant.iter_mut().zip(&scene.animated_faces) {
            *variant = faces.variant_at(seconds);
        }
    }

    /// Puts decoration `k` of [`TrackScene::movable_objects`] where it is now, in `sector`;
    /// `None` takes it off the track.
    pub fn place_object(&mut self, k: usize, at: Option<Mat4>, sector: Option<usize>) {
        if let Some((models, shown, drawn_with)) = self.movable.get_mut(k) {
            *shown = at.is_some();
            *drawn_with = sector;
            if let Some(transform) = at {
                for model in models {
                    model.set_transform(transform);
                }
            }
        }
    }

    /// How the objects take the view, for the next draws: the game relights them at every
    /// draw for the camera's direction.
    pub fn set_object_view(&mut self, view: SpecularView) {
        let objects = &mut self.objects_lit;
        let mut uniforms = objects.uniforms.bind(&objects.shader);
        objects.lit.set_view(&mut uniforms, view);
    }

    /// Switches the game's view: race fog and the far plane.
    pub fn set_view(&mut self, view: TrackView) {
        let game = i32::from(view == TrackView::Game);
        self.shader.set_shader_value(self.locations.game_view, game);
        let objects = &mut self.objects_lit;
        objects
            .shader
            .set_shader_value(objects.locations.game_view, game);
        self.mirror_shader
            .set_shader_value(self.mirror_game_view, game);
    }

    /// The headlights burning now, in the world.
    pub fn set_headlights(&mut self, lamps: &[Headlight]) {
        self.lamps.set(&mut self.shader, lamps);
        let objects = &mut self.objects_lit;
        objects.lamps.set(&mut objects.shader, lamps);
        self.mirror_lamps.set(&mut self.mirror_shader, lamps);
    }

    /// Draws the layers of the kinds `shows` and the route sectors `sectors` accepts. Animated
    /// faces belong to the road toggle, animated objects and moving decorations to the
    /// decoration toggle; each is drawn with its sector. `culling` leaves out layers only: the
    /// rest are few.
    pub fn draw(
        &self,
        d: &mut impl RaylibDraw3D,
        shows: impl Fn(LayerKind) -> bool,
        sectors: impl Fn(usize) -> bool,
        fill: FillMode,
        culling: Culling<'_>,
    ) {
        let drawn = (self.layers.iter())
            .filter(|layer| layer.kind != LayerKind::Mirror)
            .filter(|layer| shows(layer.kind) && sectors(layer.sector))
            .filter(|layer| culling.keeps(layer.bounds));
        for layer in drawn {
            layer.model.draw(d, fill);
        }
        if shows(LayerKind::Road) {
            let faces = self.faces.iter().zip(&self.face_variant);
            for ((_, variants), &v) in faces.filter(|((sector, _), _)| sectors(*sector)) {
                for model in &variants[v] {
                    model.draw(d, fill);
                }
            }
        }
        if shows(LayerKind::Decoration) {
            // Each with its sector, as `drawSector` does (§8.2).
            let drawn = |&&(_, shown, sector): &&(Vec<GpuModel>, bool, Option<usize>)| {
                shown && sector.is_none_or(&sectors)
            };
            for (models, _, _) in self.objects.iter().chain(&self.movable).filter(drawn) {
                for model in models {
                    model.draw(d, fill);
                }
            }
        }
        if shows(LayerKind::Mirror) {
            self.draw_mirrors(d, sectors, fill, culling, |_| {});
        }
    }

    /// Draws the mirror faces of the route sectors `sectors` accepts, over what `reflected`
    /// draws; after the rest of the track, whose depth hides both. Nothing without such a face.
    ///
    /// ```text
    /// 1. the faces in black, no depth   nothing else may show through, such as the sky
    /// 2. the reflected cars             behind the faces, so the faces' depth would hide them
    /// 3. the faces, blended by α
    /// ```
    pub fn draw_mirrors<D: RaylibDraw3D>(
        &self,
        d: &mut D,
        sectors: impl Fn(usize) -> bool,
        fill: FillMode,
        culling: Culling<'_>,
        reflected: impl FnOnce(&mut D),
    ) {
        let faces: Vec<&GpuModel> = (self.layers.iter())
            .filter(|layer| layer.kind == LayerKind::Mirror && sectors(layer.sector))
            .filter(|layer| culling.keeps(layer.bounds))
            .map(|layer| &layer.model)
            .collect();
        if faces.is_empty() {
            return;
        }

        set_depth_writes(Switch::Off);
        set_black_out(Switch::On);
        for model in &faces {
            model.draw(d, fill);
        }
        set_black_out(Switch::Off);
        set_depth_writes(Switch::On);

        reflected(d);

        for model in &faces {
            model.draw(d, fill);
        }
    }
}

impl GpuTrack {
    /// Draws frame `frame` of the wrong-way sign through `to_world` (`open_pod_mesh::sign_frame`) over
    /// everything drawn before, as PODX3DFX's pass 11: no depth test, the parts and their faces in
    /// the file's order, back faces culled, each blended by its α and relit in its pose
    /// (`open_pod_mesh::WrongWaySign::colors`).
    pub fn draw_wrong_way(
        &mut self,
        d: &mut impl RaylibDraw3D,
        scene: &TrackScene,
        place: SignPlace,
        (to_world, frame): (Mat4, usize),
    ) {
        let Some(sign) = &scene.wrong_way else {
            return;
        };
        set_depth_test(Switch::Off);
        for (k, (model, part)) in self.sign.iter_mut().zip(&sign.parts).enumerate() {
            let Some(&pose) = part.poses.get(frame) else {
                continue;
            };
            model.set_transform(to_world * pose);
            model.set_colors(&sign.colors(k, frame, place));
            model.draw(d, FillMode::Solid);
        }
        set_depth_test(Switch::On);
    }
}

/// Switches between drawing everything black, by the blend factors (`ZERO, ZERO`), and the usual
/// alpha blending.
fn set_black_out(switch: Switch) {
    use raylib::ffi::rlBlendMode::{RL_BLEND_ALPHA, RL_BLEND_CUSTOM};
    use raylib::ffi::{RL_FUNC_ADD, RL_ZERO};
    let mode = match switch {
        Switch::On => RL_BLEND_CUSTOM,
        Switch::Off => RL_BLEND_ALPHA,
    };
    // SAFETY: these only change GL state; the window exists while a scene is being drawn.
    #[allow(unsafe_code)]
    unsafe {
        raylib::ffi::rlDrawRenderBatchActive();
        raylib::ffi::rlSetBlendFactors(RL_ZERO as i32, RL_ZERO as i32, RL_FUNC_ADD as i32);
        raylib::ffi::rlSetBlendMode(mode as i32);
    }
}

/// Switches the depth test after drawing what is queued.
fn set_depth_test(switch: Switch) {
    // SAFETY: these only change GL state; the window exists while a scene is being drawn.
    #[allow(unsafe_code)]
    unsafe {
        raylib::ffi::rlDrawRenderBatchActive();
        if switch == Switch::On {
            raylib::ffi::rlEnableDepthTest();
        } else {
            raylib::ffi::rlDisableDepthTest();
        }
    }
}

/// The shader of the track's road (`vertex_shader` [`TRACK_VS`]) or objects ([`LIT_VS`]), set
/// for `profile`, outside the game view.
fn load_track_shader(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    vertex_shader: &str,
    draw_distance: f32,
    profile: RenderProfile,
) -> (Shader, Locations) {
    let mut shader = rl.load_shader_from_memory(thread, Some(vertex_shader), Some(TRACK_FS));
    let locations = Locations {
        game_view: shader.get_shader_location("gameView"),
        fog_start: shader.get_shader_location("fogStart"),
        fog_rate: shader.get_shader_location("fogRate"),
        draw_distance: shader.get_shader_location("drawDistance"),
    };
    shader.set_shader_value(locations.fog_start, light::FOG_START);
    // Light index per unit → `s` per unit (`s` = 1 at the plain colour, index 8192).
    let fog_rate = light::fog_rate(profile) / light::PLAIN_LIGHT;
    shader.set_shader_value(locations.fog_rate, fog_rate);
    shader.set_shader_value(locations.draw_distance, draw_distance);
    shader.set_shader_value(locations.game_view, 0i32);
    let glide = shader.get_shader_location("glide");
    shader.set_shader_value(glide, i32::from(profile == RenderProfile::Glide));
    (shader, locations)
}
/// The shader of the mirror faces, and the location of its game view switch.
fn load_mirror_shader(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    draw_distance: f32,
) -> (Shader, i32) {
    let mut shader = rl.load_shader_from_memory(thread, Some(MIRROR_VS), Some(MIRROR_FS));
    let game_view = shader.get_shader_location("gameView");
    let distance = shader.get_shader_location("drawDistance");
    let alpha = shader.get_shader_location("alpha");
    shader.set_shader_value(game_view, 0i32);
    // The fog in light index units: none, as the 3dfx build has none.
    let fog_start = shader.get_shader_location("fogStart");
    let fog_rate = shader.get_shader_location("fogRate");
    let light_step = shader.get_shader_location("lightStep");
    shader.set_shader_value(fog_start, light::FOG_START);
    shader.set_shader_value(fog_rate, light::fog_rate(RenderProfile::Glide));
    shader.set_shader_value(light_step, light::MIRROR_LIGHT_STEP as f32);
    shader.set_shader_value(distance, draw_distance);
    shader.set_shader_value(alpha, light::MIRROR_ALPHA);
    (shader, game_view)
}

/// Texture sampling of a render profile.
pub(crate) fn filtering(profile: RenderProfile) -> Filtering {
    match profile {
        RenderProfile::Software => Filtering::Nearest,
        RenderProfile::Glide => Filtering::Bilinear,
    }
}
