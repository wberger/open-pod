// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Mat4, Vec3};
use open_pod_formats::track::AnimationFrame;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{Headlight, LayerKind, Rgba, SignPlace, TrackScene, TriMesh, light};
use raylib::prelude::*;

use crate::convert::vec3;
use crate::gpu::Switch;
use crate::{Fill, Filtering, GpuModel, GpuTexture, RenderError};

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
/// and the place in the world for the headlights. For Glide it splits the corner's light `s`
/// (the doubled colour) into the α and the grey PODX3DFX gives a vertex, which Glide then
/// interpolates each on its own: across a face whose corners lie on both sides of the plain
/// light, `texel·α + grey` is not the split of the interpolated `s`.
pub(crate) const TRACK_VS: &str = r"#version 330
in vec3 vertexPosition;
in vec2 vertexTexCoord;
in vec4 vertexColor;
uniform mat4 mvp;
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
    gl_Position = mvp * vec4(vertexPosition, 1.0);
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
// Added in Glide: a car's repair flash (open_pod_mesh::light::repair_glow).
uniform vec3 glow;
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
        lit = min(texel.rgb * alpha + GLIDE_GREY * grey + glow, 1.0);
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
uniform mat4 mvp;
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
    int vertex = min(int(clamp(light, 0.0, MAX_LIGHT)) >> 1, 0x1FFF) & 0x7F80;
    int grey = vertex < 0x1000 ? vertex >> 6 : ((vertex >> 6) & 0x3F) + 32;
    fragColor = vec4(vec3(float(grey) / 255.0), vertexColor.a);
    gl_Position = mvp * vec4(vertexPosition, 1.0);
}
"
);

/// Fragment shader of the 3dfx mirror faces: `texel·α + grey`, blended with α over black. The
/// game's blend sees only black and the reflected cars there, and the viewer has no cars, so the
/// result is opaque.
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
    finalColor = vec4(lit * alpha, 1.0);
}
";

/// Fragment shader of the wrong-way sign, PODX3DFX's pass 0xB (`open_pod_mesh::light::sign_color`):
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

/// A [`TrackScene`] uploaded to the GPU: one texture per atlas, each layer split into models
/// small enough for 16-bit indices, the animated objects and every variant of the animated
/// faces.
pub struct GpuTrack {
    /// Per model: its layer's kind and sector.
    layers: Vec<(LayerKind, usize, GpuModel)>,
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
    /// What [`Self::relight`] recolours: per decoration layer its scene index and its models'
    /// vertex sources (indices into `layers` from its first model on); per animated object and
    /// per decoration that moves, its models' sources and its current transform.
    relit: Relit,
    locations: Locations,
    // Materials only borrow these; declared last so they are dropped last.
    _textures: Vec<GpuTexture>,
    shader: Shader,
    _sign_shader: Shader,
    mirror_shader: Shader,
    mirror_game_view: i32,
    lamps: LampLocations,
    mirror_lamps: LampLocations,
}

/// A model's vertices as indices into the scene mesh it was split from.
type Sources = Vec<usize>;

/// The colours of a split piece, from those of its whole mesh.
fn piece_colors(sources: &[usize], colors: &[Rgba]) -> Vec<Rgba> {
    sources.iter().map(|&i| colors[i]).collect()
}

#[derive(Default)]
struct Relit {
    layers: Vec<(usize, usize, Vec<Sources>)>,
    objects: Vec<(Vec<Sources>, Mat4)>,
    movable: Vec<(Vec<Sources>, Mat4)>,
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
        let (shader, locations) = load_track_shader(rl, thread, scene.draw_distance, profile);

        let (mirror_shader, mirror_game_view) = load_mirror_shader(rl, thread, scene.draw_distance);

        let mut upload_sourced = |mesh: &TriMesh,
                                  texture: &GpuTexture,
                                  shader: &Shader|
         -> Result<(Vec<GpuModel>, Vec<Sources>), RenderError> {
            let mut models = Vec::new();
            let mut sources = Vec::new();
            for (piece, from) in mesh.split_with_sources(MAX_VERTICES) {
                let mut model = GpuModel::upload(rl, thread, &piece, Mat4::IDENTITY)?;
                model.set_material(texture, shader);
                models.push(model);
                sources.push(from);
            }
            Ok((models, sources))
        };
        let mut layers = Vec::new();
        let mut relit = Relit::default();
        for (l, layer) in scene.layers.iter().enumerate() {
            let shader = match layer.kind {
                LayerKind::Mirror => &mirror_shader,
                LayerKind::Road | LayerKind::Decoration => &shader,
            };
            let (models, sources) = upload_sourced(&layer.mesh, &textures[layer.atlas], shader)?;
            if layer.lit.is_some() {
                relit.layers.push((l, layers.len(), sources));
            }
            for model in models {
                layers.push((layer.kind, layer.sector, model));
            }
        }
        let mut upload =
            |mesh: &TriMesh, texture: &GpuTexture| upload_sourced(mesh, texture, &shader);
        let mut objects = Vec::new();
        for object in &scene.animated_objects {
            let (models, sources) = upload(&object.mesh, &textures[object.atlas])?;
            objects.push((models, true, object.sector));
            relit.objects.push((sources, Mat4::IDENTITY));
        }
        let mut movable = Vec::new();
        for object in &scene.movable_objects {
            let (mut models, sources) = upload(&object.mesh, &textures[object.atlas])?;
            for model in &mut models {
                model.set_transform(object.placed);
            }
            movable.push((models, true, None));
            relit.movable.push((sources, object.placed));
        }
        let faces = scene
            .animated_faces
            .iter()
            .map(|f| {
                let variants = f
                    .variants
                    .iter()
                    .map(|v| upload(v, &textures[f.atlas]).map(|(models, _)| models));
                Ok((f.sector, variants.collect::<Result<Vec<_>, _>>()?))
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
        // Whole, so that its colours follow the part's vertices.
        let sign_shader = rl.load_shader_from_memory(thread, Some(TRACK_VS), Some(SIGN_FS));
        let sign = scene
            .wrong_way
            .iter()
            .flat_map(|sign| &sign.parts)
            .map(|part| {
                let mut model = GpuModel::upload(rl, thread, &part.mesh, Mat4::IDENTITY)?;
                model.set_material(&textures[part.atlas], &sign_shader);
                Ok(model)
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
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
            relit,
            locations,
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
        let objects = self.objects.iter_mut().zip(&mut self.relit.objects);
        for (((models, drawn, _), (_, now)), object) in objects.zip(&scene.animated_objects) {
            let pose = shown(object.placement).map(|at| object.pose(at));
            *drawn = pose.is_some();
            *now = pose.unwrap_or(Mat4::IDENTITY);
            for model in models.iter_mut() {
                model.set_transform(*now);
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
                if let Some((_, now)) = self.relit.movable.get_mut(k) {
                    *now = transform;
                }
            }
        }
    }

    /// Relights the objects for a camera looking along the unit `view`, as the game does at every
    /// draw: decorations and animated objects in their current place (`open_pod_mesh::ViewLit`).
    pub fn relight(&mut self, scene: &TrackScene, view: Vec3) {
        let light = scene.object_light;
        let recolor = |models: &mut [GpuModel], sources: &[Sources], colors: &[Rgba]| {
            for (model, from) in models.iter_mut().zip(sources) {
                model.set_colors(&piece_colors(from, colors));
            }
        };
        for (l, first, sources) in &self.relit.layers {
            let layer = &scene.layers[*l];
            let Some(lit) = &layer.lit else { continue };
            let colors = lit.colors(&layer.mesh, Mat4::IDENTITY, light, view);
            for ((_, _, model), from) in self.layers[*first..].iter_mut().zip(sources) {
                model.set_colors(&piece_colors(from, &colors));
            }
        }
        let objects = self.objects.iter_mut().zip(&self.relit.objects);
        for (((models, drawn, _), (sources, now)), object) in objects.zip(&scene.animated_objects) {
            if *drawn {
                recolor(
                    models,
                    sources,
                    &object.lit.colors(&object.mesh, *now, light, view),
                );
            }
        }
        let movable = self.movable.iter_mut().zip(&self.relit.movable);
        for (((models, shown, _), (sources, now)), object) in movable.zip(&scene.movable_objects) {
            if *shown {
                recolor(
                    models,
                    sources,
                    &object.lit.colors(&object.mesh, *now, light, view),
                );
            }
        }
    }

    /// Switches the game's view: race fog and the far plane.
    pub fn set_view(&mut self, view: TrackView) {
        let game = i32::from(view == TrackView::Game);
        self.shader.set_shader_value(self.locations.game_view, game);
        self.mirror_shader
            .set_shader_value(self.mirror_game_view, game);
    }

    /// The headlights burning now, in the world.
    pub fn set_headlights(&mut self, lamps: &[Headlight]) {
        self.lamps.set(&mut self.shader, lamps);
        self.mirror_lamps.set(&mut self.mirror_shader, lamps);
    }

    /// Draws the layers of the kinds `shows` and the route sectors `sectors` accepts. Animated
    /// faces belong to the road toggle, animated objects and moving decorations to the
    /// decoration toggle; each is drawn with its sector.
    pub fn draw(
        &self,
        d: &mut impl RaylibDraw3D,
        shows: impl Fn(LayerKind) -> bool,
        sectors: impl Fn(usize) -> bool,
        fill: Fill,
    ) {
        let drawn = self
            .layers
            .iter()
            .filter(|(kind, sector, _)| shows(*kind) && sectors(*sector));
        for (_, _, model) in drawn {
            model.draw(d, fill);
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
    }
}

impl GpuTrack {
    /// Draws frame `frame` of the wrong-way sign through `to_world` (`open_pod_mesh::sign_frame`) over
    /// everything drawn before, as PODX3DFX's pass 0xB: no depth test, the parts and their faces in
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
            model.draw(d, Fill::Solid);
        }
        set_depth_test(Switch::On);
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

/// The shader of the track's road and objects, set for `profile`, outside the game view.
fn load_track_shader(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    draw_distance: f32,
    profile: RenderProfile,
) -> (Shader, Locations) {
    let mut shader = rl.load_shader_from_memory(thread, Some(TRACK_VS), Some(TRACK_FS));
    let locations = Locations {
        game_view: shader.get_shader_location("gameView"),
        fog_start: shader.get_shader_location("fogStart"),
        fog_rate: shader.get_shader_location("fogRate"),
        draw_distance: shader.get_shader_location("drawDistance"),
    };
    shader.set_shader_value(locations.fog_start, light::FOG_START);
    // Light index per unit → `s` per unit (`s` = 1 at the plain colour, index 0x2000).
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
