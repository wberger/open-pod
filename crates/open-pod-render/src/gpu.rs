// SPDX-License-Identifier: GPL-3.0-or-later
use glam::{Mat4, Vec2, Vec3};
use open_pod_formats::car::{CarPart, WHEELS};
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{
    Detail, LitVertex, PartKind, Rgba, RgbaImage, SceneOptions, ScenePart, TriMesh, VehicleScene,
    VertexLighting,
};
use raylib::prelude::*;

use crate::frustum::Culling;
use crate::lit::{CarLight, LitLocations, SpecularView};
use crate::submesh::SubMeshes;
use crate::track::{LIT_VS, TRACK_FS, TRACK_VS, filtering};
use crate::uniforms::UniformCache;
use crate::{RenderError, convert};

/// How a model is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillMode {
    /// Its faces.
    Solid,
    /// Only its edges.
    Wireframe,
}

/// A GL state switched on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    On,
    Off,
}

/// Texture sampling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filtering {
    /// Nearest texel, as the software renderer draws.
    Nearest,
    /// Bilinear, as the 3dfx build sets it (`grTexFilterMode(…, 1, 1)`). Atlas pages are
    /// packed without gutters, so texels at a page edge blend with the next page.
    Bilinear,
    /// Trilinear with generated mipmaps, for a sky plane seen down to the horizon.
    Trilinear,
}

/// Texture in GPU memory, freed on drop.
pub struct GpuTexture(Texture2D);

impl GpuTexture {
    /// Uploads an RGBA image with the given sampling.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        image: &RgbaImage,
        filtering: Filtering,
    ) -> Result<Self, RenderError> {
        let blank =
            Image::gen_image_color(image.width() as i32, image.height() as i32, Color::BLANK);
        let mut texture = rl.load_texture_from_image(thread, &blank)?;
        texture.update_texture(image.as_bytes())?;
        let filter = match filtering {
            Filtering::Nearest => TextureFilter::TEXTURE_FILTER_POINT,
            Filtering::Bilinear => TextureFilter::TEXTURE_FILTER_BILINEAR,
            Filtering::Trilinear => {
                texture.gen_texture_mipmaps();
                TextureFilter::TEXTURE_FILTER_TRILINEAR
            }
        };
        texture.set_texture_filter(thread, filter);
        Ok(Self(texture))
    }

    /// The raylib texture.
    pub fn raw(&self) -> &Texture2D {
        &self.0
    }
}

/// What a vertex moves with, besides its model's transform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mount {
    Body,
    /// A wheel, by its place in [`CarPart::WHEELS`].
    Wheel(usize),
}

impl Mount {
    fn of(kind: PartKind) -> Self {
        let PartKind::Wheel(part) = kind else {
            return Self::Body;
        };
        (CarPart::WHEELS.iter().position(|&wheel| wheel == part)).map_or(Self::Body, Self::Wheel)
    }
}

/// `LIT_VS`'s code of how a vertex takes the light and what it moves with.
fn vertex_code(light: VertexLighting, mount: Mount) -> f32 {
    const LIGHTING_BITS: usize = 2;

    let lighting = match light {
        VertexLighting::Fixed => 0,
        VertexLighting::Texture => 1,
        VertexLighting::Color => 2,
    };
    let wheel = match mount {
        Mount::Body => 0,
        Mount::Wheel(k) => k + 1,
    };
    (lighting | wheel << LIGHTING_BITS) as f32
}

/// Single-material model in GPU memory, freed on drop.
pub struct GpuModel(Model);

impl GpuModel {
    /// Uploads a triangle mesh with a fixed transform.
    ///
    /// raylib's mesh type uses 16-bit indices; larger meshes are rejected (no POD car mesh
    /// comes close).
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        mesh: &TriMesh,
        transform: Mat4,
    ) -> Result<Self, RenderError> {
        let colors: Vec<_> = mesh.colors.iter().copied().map(convert::color).collect();
        Self::upload_with(rl, thread, mesh, &colors, None, transform)
    }

    /// Uploads a game object's mesh for the object shader, which lights it: `vertices` hold
    /// each vertex's colour, fixed light and how it takes the light (`LIT_VS`).
    pub fn upload_lit(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        mesh: &TriMesh,
        vertices: &[LitVertex],
        transform: Mat4,
    ) -> Result<Self, RenderError> {
        let vertices: Vec<_> = vertices.iter().map(|&v| (v, Mount::Body)).collect();
        Self::upload_mounted(rl, thread, mesh, &vertices, transform)
    }

    /// As [`Self::upload_lit`], each vertex with what it moves with.
    fn upload_mounted(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        mesh: &TriMesh,
        vertices: &[(LitVertex, Mount)],
        transform: Mat4,
    ) -> Result<Self, RenderError> {
        let colors: Vec<_> = (vertices.iter())
            .map(|(vertex, _)| convert::color(vertex.color))
            .collect();
        let lights: Vec<_> = (vertices.iter())
            .map(|&(vertex, mount)| {
                Vector2::new(vertex.fixed as f32, vertex_code(vertex.light, mount))
            })
            .collect();
        Self::upload_with(rl, thread, mesh, &colors, Some(&lights), transform)
    }

    fn upload_with(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        mesh: &TriMesh,
        colors: &[Color],
        texcoords2: Option<&[Vector2]>,
        transform: Mat4,
    ) -> Result<Self, RenderError> {
        let too_many = || RenderError::TooManyVertices(mesh.vertex_count());
        u16::try_from(mesh.vertex_count()).map_err(|_| too_many())?;
        let indices = mesh
            .indices
            .iter()
            .map(|&i| u16::try_from(i).map_err(|_| too_many()))
            .collect::<Result<Vec<_>, _>>()?;
        let positions: Vec<_> = mesh.positions.iter().copied().map(convert::vec3).collect();
        let normals: Vec<_> = mesh.normals.iter().copied().map(convert::vec3).collect();
        let uvs: Vec<_> = mesh.uvs.iter().copied().map(convert::vec2).collect();

        let mut builder = Mesh::gen_mesh(&positions, &uvs);
        builder.normals(&normals).colors(colors).indices(&indices);
        if let Some(texcoords2) = texcoords2 {
            builder.texcoords2(texcoords2);
        }
        let gpu_mesh = builder.build(thread)?;
        // SAFETY: `LoadModelFromMesh` takes ownership of the mesh: the returned `Model`
        // unloads it in its own `Drop`. Making the mesh weak prevents a second unload, and the
        // weak handle is not used afterwards.
        #[allow(unsafe_code)]
        let weak = unsafe { gpu_mesh.make_weak() };
        let mut model = rl.load_model_from_mesh(thread, weak)?;
        model.set_transform(&convert::matrix(transform));
        Ok(Self(model))
    }

    /// Replaces the model's transform (for animated objects).
    pub fn set_transform(&mut self, transform: Mat4) {
        self.0.set_transform(&convert::matrix(transform));
    }

    /// Replaces the vertex colours; `colors` holds one entry per vertex of the first mesh.
    pub fn set_colors(&mut self, colors: &[Rgba]) {
        /// raylib's vertex buffer of mesh colours.
        const COLOR_BUFFER: i32 = 3;

        let bytes: Vec<u8> = colors.iter().flatten().copied().collect();
        // SAFETY: the model owns its uploaded meshes for its whole life, and the buffer sizes
        // match: the vertex count comes from the same `TriMesh` build as the upload.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::UpdateMeshBuffer(
                *self.0.meshes,
                COLOR_BUFFER,
                bytes.as_ptr().cast(),
                bytes.len() as i32,
                0,
            );
        }
    }

    /// Replaces the texture coordinates of the first mesh's vertices from `first` on.
    pub fn set_uvs(&mut self, first: usize, uvs: &[Vec2]) {
        /// raylib's vertex buffer of texture coordinates.
        const TEXCOORD_BUFFER: i32 = 1;

        // SAFETY: as in `set_colors`. `Vec2` is two packed floats, as the buffer holds them.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::UpdateMeshBuffer(
                *self.0.meshes,
                TEXCOORD_BUFFER,
                uvs.as_ptr().cast(),
                std::mem::size_of_val(uvs) as i32,
                (first * size_of::<Vec2>()) as i32,
            );
        }
    }

    /// Replaces the first mesh's triangles; never more than it was uploaded with.
    pub(crate) fn set_indices(&mut self, indices: &[u32]) {
        /// raylib's vertex buffer of indices.
        const INDEX_BUFFER: i32 = 6;

        // Every vertex number fits: `upload` rejects larger meshes.
        let indices: Vec<u16> = indices.iter().map(|&i| i as u16).collect();
        // SAFETY: as in `set_colors`; the buffer holds the indices of every triangle uploaded.
        #[allow(unsafe_code)]
        unsafe {
            let mesh = &mut *self.0.meshes;
            mesh.triangleCount = (indices.len() / 3) as i32;
            raylib::ffi::UpdateMeshBuffer(
                *mesh,
                INDEX_BUFFER,
                indices.as_ptr().cast(),
                size_of_val(indices.as_slice()) as i32,
                0,
            );
        }
    }

    /// Replaces the vertex positions; `positions` holds one entry per vertex of the first mesh.
    pub fn set_positions(&mut self, positions: &[Vec3]) {
        /// raylib's vertex buffer of mesh positions.
        const POSITION_BUFFER: i32 = 0;

        // SAFETY: as in `set_colors`. `Vec3` is three packed floats, as the buffer holds them.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::UpdateMeshBuffer(
                *self.0.meshes,
                POSITION_BUFFER,
                positions.as_ptr().cast(),
                std::mem::size_of_val(positions) as i32,
                0,
            );
        }
    }

    /// Binds `texture` as the albedo map and `shader` as the material shader. raylib frees
    /// neither together with the model; both must only outlive the draw calls.
    pub fn set_material(&mut self, texture: &GpuTexture, shader: &Shader) {
        if let Some(material) = self.0.materials_mut().first_mut() {
            material.set_material_texture(MaterialMapIndex::MATERIAL_MAP_ALBEDO, texture.raw());
            material.set_shader(shader);
        }
    }

    /// Draws the model, filled, alpha-blended by `opacity` (255: opaque).
    pub fn draw_blended(&self, d: &mut impl RaylibDraw3D, opacity: u8) {
        d.draw_model(
            &self.0,
            Vector3::zero(),
            1.0,
            Color::new(255, 255, 255, opacity),
        );
    }

    /// Draws the model, filled or as wireframe.
    pub fn draw(&self, d: &mut impl RaylibDraw3D, fill: FillMode) {
        match fill {
            FillMode::Wireframe => d.draw_model_wires(&self.0, Vector3::zero(), 1.0, Color::WHITE),
            FillMode::Solid => d.draw_model(&self.0, Vector3::zero(), 1.0, Color::WHITE),
        }
    }
}

/// Fragment shader of car shadows. PODX3DFX darkens every face by `screen · 127/255`. PODMMX
/// stipples the marked faces in a checkerboard, and draws the rest solid in their doubled vertex
/// colour.
const SHADOW_FS: &str = r"#version 330
in vec4 fragColor;
uniform int glide;
out vec4 finalColor;
const float GLIDE_DARKEN = 128.0 / 255.0;
// open_pod_mesh::STIPPLE_ALPHA is below this, the solid faces' alpha above.
const float STIPPLE_LIMIT = 0.25;
void main() {
    if (glide != 0) {
        finalColor = vec4(0.0, 0.0, 0.0, GLIDE_DARKEN);
    } else if (fragColor.a < STIPPLE_LIMIT) {
        ivec2 pixel = ivec2(gl_FragCoord.xy);
        if (((pixel.x ^ pixel.y) & 1) == 0) {
            discard;
        }
        finalColor = vec4(0.0, 0.0, 0.0, 1.0);
    } else {
        finalColor = vec4(2.0 * fragColor.rgb, 1.0);
    }
}
";

/// The skid marks on the GPU, darkened into the road like the shadows: PODX3DFX draws them in the
/// same pass.
pub struct GpuSkidMarks {
    model: GpuModel,
    /// Only kept alive for the material.
    _shader: Shader,
}

impl GpuSkidMarks {
    /// Uploads the mesh; [`Self::set_positions`] then moves its vertices.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        mesh: &TriMesh,
    ) -> Result<Self, RenderError> {
        let mut shader = rl.load_shader_from_memory(thread, Some(TRACK_VS), Some(SHADOW_FS));
        let loc = shader.get_shader_location("glide");
        shader.set_shader_value(loc, 1i32);

        let mut model = GpuModel::upload(rl, thread, mesh, Mat4::IDENTITY)?;
        if let Some(material) = model.0.materials_mut().first_mut() {
            material.set_shader(&shader);
        }
        Ok(Self {
            model,
            _shader: shader,
        })
    }

    /// Replaces the vertices.
    pub fn set_positions(&mut self, positions: &[Vec3]) {
        self.model.set_positions(positions);
    }

    /// Draws them without depth writes, over the track and under the cars.
    pub fn draw(&self, d: &mut impl RaylibDraw3D) {
        set_depth_writes(Switch::Off);
        self.model.draw(d, FillMode::Solid);
        set_depth_writes(Switch::On);
    }
}

/// Fragment shader of tyre smoke: white, what the vertex alpha lets through.
const SMOKE_FS: &str = r"#version 330
in vec4 fragColor;
out vec4 finalColor;
void main() {
    finalColor = vec4(1.0, 1.0, 1.0, fragColor.a);
}
";

/// The tyre smoke on the GPU, added to the screen as PODX3DFX does after the cars
/// (`SRC_ALPHA, ONE`). Its quads show from both sides and write depth.
pub struct GpuSmoke {
    model: GpuModel,
    /// Only kept alive for the material.
    _shader: Shader,
}

impl GpuSmoke {
    /// Uploads the mesh; [`Self::update`] then moves its vertices and sets their alpha.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        mesh: &TriMesh,
    ) -> Result<Self, RenderError> {
        let shader = rl.load_shader_from_memory(thread, Some(TRACK_VS), Some(SMOKE_FS));
        let mut model = GpuModel::upload(rl, thread, mesh, Mat4::IDENTITY)?;
        if let Some(material) = model.0.materials_mut().first_mut() {
            material.set_shader(&shader);
        }
        Ok(Self {
            model,
            _shader: shader,
        })
    }

    /// Replaces the vertices.
    pub fn update(&mut self, positions: &[Vec3], colors: &[Rgba]) {
        self.model.set_positions(positions);
        self.model.set_colors(colors);
    }

    /// Draws the smoke.
    pub fn draw(&self, d: &mut impl RaylibDraw3D) {
        // SAFETY: these only change GL state; the window exists while a scene is being drawn.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlSetBlendMode(raylib::ffi::rlBlendMode::RL_BLEND_ADDITIVE as i32);
            raylib::ffi::rlDisableBackfaceCulling();
        }
        self.model.draw(d, FillMode::Solid);
        // SAFETY: as above.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlEnableBackfaceCulling();
            raylib::ffi::rlSetBlendMode(raylib::ffi::rlBlendMode::RL_BLEND_ALPHA as i32);
        }
    }
}

/// How a car's faces are lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarLook {
    /// As every car.
    Solid,
    /// As a ghost: [`GHOST_FS`].
    Ghost,
}

/// The two cars of the car menu's cross-fade, as PODX3DFX blends them with Glide, at the incoming
/// car's α:
///
/// ```text
/// Outgoing  ONE_MINUS_SRC_ALPHA, ZERO   (1 − α)·old         darkens to black
/// Incoming  SRC_ALPHA, SRC_ALPHA        α·(new + screen)    black at first, half blended halfway
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossFadePass {
    /// The car shown, drawn first.
    Outgoing,
    /// The car chosen, over it.
    Incoming,
}

/// Fragment shader of ghosts: mode 6 combines `texel·α + grey` with the ghost's α, then blends with
/// it. Car vertices carry `+8192` (16-bit light, object type 2), which the face routine's
/// repeating bands ignore but mode 6 does not: dark light adds a flat 64 instead of darkening,
/// bright light 64 + 8 per row of 1/32. So a ghost is pale.
pub(crate) const GHOST_FS: &str = r"#version 330
centroid in vec2 fragTexCoord;
in vec4 fragColor;
// The grey per vertex, interpolated as Glide does (crate::track::TRACK_VS).
in vec3 fragGrey;
uniform sampler2D texture0;
uniform vec4 colDiffuse;
out vec4 finalColor;
const float GHOST_BASE = 64.0 / 255.0;
const float GHOST_GREY = 256.0 / 255.0;
void main() {
    vec4 texel = texture(texture0, fragTexCoord);
    if (fragColor.a < 0.5 && max(texel.r, max(texel.g, texel.b)) < 0.5 / 255.0) {
        discard;
    }
    float alpha = colDiffuse.a;
    vec3 grey = min(GHOST_BASE + GHOST_GREY * fragGrey, 1.0);
    finalColor = vec4(min(texel.rgb * alpha + grey, 1.0), alpha);
}
";

/// How a car's parts are lit.
#[derive(Clone, Copy, Debug)]
pub enum PartLight<'c> {
    /// By their vertex colours, as built: the viewers and the menus.
    Baked,
    /// By the light shader at every draw ([`GpuScene::set_light`]): these parts' vertices, in
    /// their meshes' vertex order (`open_pod_mesh::build_lit_vertices`). The race.
    Shader(&'c [(PartKind, Vec<LitVertex>)]),
}

/// Parts that share shader and depth state and move together, so one draw call takes them all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MergeGroup {
    /// The chassis pieces in every damage state; with the light shader, which turns them, the
    /// wheels too.
    Body,
    /// A wheel lit as built.
    Wheel(CarPart),
    /// Both shadow halves, intact and damaged.
    Shadow,
    Lod(Detail),
}

impl MergeGroup {
    fn of(kind: PartKind, light: PartLight<'_>) -> Self {
        match (kind, light) {
            (PartKind::Chassis { .. }, _) | (PartKind::Wheel(_), PartLight::Shader(_)) => {
                Self::Body
            }
            (PartKind::Wheel(part), PartLight::Baked) => Self::Wheel(part),
            (PartKind::Shadow { .. }, _) => Self::Shadow,
            (PartKind::Lod(detail), _) => Self::Lod(detail),
        }
    }

    fn pass(self) -> Pass {
        match self {
            Self::Shadow => Pass::Shadows,
            Self::Body | Self::Wheel(_) | Self::Lod(_) => Pass::Faces,
        }
    }

    /// The non-empty parts of `scene` by group, both in the scene's order.
    fn split<'s>(scene: &'s VehicleScene, light: PartLight<'_>) -> Vec<(Self, Vec<&'s ScenePart>)> {
        let mut groups: Vec<(Self, Vec<&'s ScenePart>)> = Vec::new();
        for part in scene.parts.iter().filter(|p| !p.mesh.is_empty()) {
            let group = Self::of(part.kind, light);
            match groups.iter_mut().find(|(of, _)| *of == group) {
                Some((_, parts)) => parts.push(part),
                None => groups.push((group, vec![part])),
            }
        }
        groups
    }
}

/// The passes a car is drawn in: the shadows write no depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Shadows,
    Faces,
}

/// The vertices of `part` as the light shader takes them, from `lit`; with their own colours if it
/// has none, as the simplified models.
fn lit_vertices(part: &ScenePart, lit: &[(PartKind, Vec<LitVertex>)]) -> Vec<LitVertex> {
    let own = lit.iter().find(|(kind, _)| *kind == part.kind);
    match own {
        Some((_, vertices)) if vertices.len() == part.mesh.vertex_count() => vertices.clone(),
        _ => {
            if own.is_some() {
                log::warn!("{:?}: its vertices do not match its mesh: baked", part.kind);
            }
            let fixed = |&color: &Rgba| LitVertex {
                color,
                fixed: 0,
                light: VertexLighting::Fixed,
            };
            part.mesh.colors.iter().map(fixed).collect()
        }
    }
}

/// A group's merged mesh on the GPU.
struct MergedModel {
    group: MergeGroup,
    /// Its first part, which places the model.
    kind: PartKind,
    model: GpuModel,
    submeshes: SubMeshes,
}

/// A [`VehicleScene`] uploaded to the GPU: one model per [`MergeGroup`], all sharing the
/// atlas texture and shader.
pub struct GpuScene {
    models: Vec<MergedModel>,
    /// With [`PartLight::Shader`], where its faces' shader takes the light.
    lit: Option<LitLocations>,
    /// Where the faces' shader takes the emissive colour.
    emissive: i32,
    /// The faces' shader's uniforms last set.
    uniforms: UniformCache,
    // raylib does not free material textures or shaders together with a model, so these
    // only have to outlive the draw calls; declaring them last drops them last anyway.
    atlas: GpuTexture,
    /// The faces' ([`FACES`]) and the shadows'; the faces' takes the emissive colour.
    shaders: [Shader; 2],
}

/// The faces' shader in [`GpuScene`]'s shaders.
const FACES: usize = 0;

impl GpuScene {
    /// Uploads every part of `scene`, which was built for `profile`, lit as `look` and `light`.
    pub fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        scene: &VehicleScene,
        (profile, look): (RenderProfile, CarLook),
        light: PartLight<'_>,
    ) -> Result<Self, RenderError> {
        let atlas = GpuTexture::upload(rl, thread, scene.atlas.image(), filtering(profile))?;
        let glide = i32::from(profile == RenderProfile::Glide);

        let faces_fs = match look {
            CarLook::Solid => TRACK_FS,
            CarLook::Ghost => GHOST_FS,
        };
        let vertex_shader = match light {
            PartLight::Baked => TRACK_VS,
            PartLight::Shader(_) => LIT_VS,
        };
        let mut faces = rl.load_shader_from_memory(thread, Some(vertex_shader), Some(faces_fs));
        let lit = matches!(light, PartLight::Shader(_)).then(|| LitLocations::of(&faces));
        let emissive = faces.get_shader_location("emissive");
        let loc = faces.get_shader_location("glide");
        faces.set_shader_value(loc, glide);
        let loc = faces.get_shader_location("gameView");
        faces.set_shader_value(loc, 0i32);

        let mut shadows = rl.load_shader_from_memory(thread, Some(TRACK_VS), Some(SHADOW_FS));
        let loc = shadows.get_shader_location("glide");
        shadows.set_shader_value(loc, glide);

        let mut models = Vec::new();
        for (group, parts) in MergeGroup::split(scene, light) {
            let (mesh, submeshes) = SubMeshes::merge(&parts);
            let transform = parts[0].transform;
            let mut model = match light {
                PartLight::Shader(lit) if group != MergeGroup::Shadow => {
                    let vertices: Vec<(LitVertex, Mount)> = (parts.iter())
                        .flat_map(|part| {
                            let mount = Mount::of(part.kind);
                            (lit_vertices(part, lit).into_iter()).map(move |v| (v, mount))
                        })
                        .collect();
                    GpuModel::upload_mounted(rl, thread, &mesh, &vertices, transform)?
                }
                _ => GpuModel::upload(rl, thread, &mesh, transform)?,
            };
            let shader = match group {
                MergeGroup::Shadow => &shadows,
                _ => &faces,
            };
            model.set_material(&atlas, shader);
            models.push(MergedModel {
                group,
                kind: parts[0].kind,
                model,
                submeshes,
            });
        }
        log::debug!("uploaded {} models", models.len());
        Ok(Self {
            models,
            lit,
            emissive,
            uniforms: UniformCache::default(),
            atlas,
            shaders: [faces, shadows],
        })
    }

    /// Shows the parts `options` selects, for the next draws.
    fn select(&mut self, options: &SceneOptions) {
        for merged in &mut self.models {
            if let Some(indices) = merged.submeshes.select(|kind| options.shows(kind)) {
                merged.model.set_indices(&indices);
            }
        }
    }

    /// The models of `pass` with a part shown that `culling` keeps.
    fn visible(&self, pass: Pass, culling: Culling<'_>) -> impl Iterator<Item = &GpuModel> {
        (self.models.iter())
            .filter(move |merged| merged.group.pass() == pass)
            .filter(move |merged| merged.submeshes.visible(culling))
            .map(|merged| &merged.model)
    }

    /// Draws the parts selected by `options` that `culling` keeps: the shadows first and without depth
    /// writes, as PODX3DFX does, so what they overlap blends and the car covers them.
    pub fn draw(
        &mut self,
        d: &mut impl RaylibDraw3D,
        options: &SceneOptions,
        fill: FillMode,
        culling: Culling<'_>,
    ) {
        self.select(options);

        set_depth_writes(Switch::Off);
        for model in self.visible(Pass::Shadows, culling) {
            model.draw(d, fill);
        }
        set_depth_writes(Switch::On);

        for model in self.visible(Pass::Faces, culling) {
            model.draw(d, fill);
        }
    }

    /// Draws the car placed by a reflection: its faces, no shadow. A reflection reverses their
    /// winding, so the front faces are culled. Only the parts `culling` keeps.
    pub fn draw_reflected(
        &mut self,
        d: &mut impl RaylibDraw3D,
        options: &SceneOptions,
        culling: Culling<'_>,
    ) {
        use raylib::ffi::rlCullMode::{RL_CULL_FACE_BACK, RL_CULL_FACE_FRONT};
        self.select(options);
        set_culled_faces(RL_CULL_FACE_FRONT);
        for model in self.visible(Pass::Faces, culling) {
            model.draw(d, FillMode::Solid);
        }
        set_culled_faces(RL_CULL_FACE_BACK);
    }

    /// Draws a ghost: its faces blended by `opacity` (`SRC_ALPHA, ONE_MINUS_SRC_ALPHA`), no shadow.
    /// Only the parts `culling` keeps.
    pub fn draw_ghost(
        &mut self,
        d: &mut impl RaylibDraw3D,
        options: &SceneOptions,
        opacity: u8,
        culling: Culling<'_>,
    ) {
        self.select(options);
        for model in self.visible(Pass::Faces, culling) {
            model.draw_blended(d, opacity);
        }
    }

    /// Draws one side of the car menu's cross-fade: its faces, without a depth test, blended by
    /// `alpha` as `pass` says. No shadow.
    pub fn draw_cross_fade(
        &mut self,
        d: &mut impl RaylibDraw3D,
        options: &SceneOptions,
        pass: CrossFadePass,
        alpha: u8,
    ) {
        use raylib::ffi::{RL_FUNC_ADD, RL_ONE_MINUS_SRC_ALPHA, RL_SRC_ALPHA, RL_ZERO};
        let (source, destination) = match pass {
            CrossFadePass::Outgoing => (RL_ONE_MINUS_SRC_ALPHA, RL_ZERO),
            CrossFadePass::Incoming => (RL_SRC_ALPHA, RL_SRC_ALPHA),
        };

        self.select(options);
        // SAFETY: these only change GL state; the window exists while a scene is being drawn.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlDisableDepthTest();
            raylib::ffi::rlSetBlendFactors(source as i32, destination as i32, RL_FUNC_ADD as i32);
            raylib::ffi::rlSetBlendMode(raylib::ffi::rlBlendMode::RL_BLEND_CUSTOM as i32);
        }
        for model in self.visible(Pass::Faces, Culling::Off) {
            model.draw_blended(d, alpha);
        }
        // SAFETY: as above.
        #[allow(unsafe_code)]
        unsafe {
            raylib::ffi::rlDrawRenderBatchActive();
            raylib::ffi::rlSetBlendMode(raylib::ffi::rlBlendMode::RL_BLEND_ALPHA as i32);
            raylib::ffi::rlEnableDepthTest();
        }
    }

    /// Moves the parts: `place` gives each one's transform, the same for all chassis pieces and
    /// for all shadows. With [`PartLight::Shader`], [`Self::set_wheels`] moves the wheels.
    pub fn place(&mut self, place: impl Fn(PartKind) -> Mat4) {
        for merged in &mut self.models {
            merged.model.set_transform(place(merged.kind));
            merged.submeshes.place(&place);
        }
    }

    /// The wheels' transforms within the body, in the order of [`CarPart::WHEELS`], for the next
    /// draws; only with [`PartLight::Shader`].
    pub fn set_wheels(&mut self, wheels: &[Mat4; WHEELS]) {
        if let Some(lit) = &self.lit {
            lit.set_wheels(&mut self.uniforms.bind(&self.shaders[FACES]), wheels);
        }
    }

    /// The colour the faces add, 0 to 1 per channel: a 3dfx car flashing in a repair zone
    /// (`open_pod_mesh::light::repair_emissive`).
    pub fn set_emissive(&mut self, emissive: [f32; 3]) {
        let emissive = Vector3::new(emissive[0], emissive[1], emissive[2]);
        (self.uniforms.bind(&self.shaders[FACES])).set(self.emissive, emissive);
    }

    /// The car's light for its next draws; only with [`PartLight::Shader`].
    pub fn set_light(&mut self, light: &CarLight<'_>) {
        if let Some(lit) = &self.lit {
            lit.set_car(&mut self.uniforms.bind(&self.shaders[FACES]), light);
        }
    }

    /// How the car takes the view for its next draws; only with [`PartLight::Shader`].
    pub fn set_view(&mut self, view: SpecularView) {
        if let Some(lit) = &self.lit {
            lit.set_view(&mut self.uniforms.bind(&self.shaders[FACES]), view);
        }
    }

    /// Replaces the texture coordinates of a part: `DURAL`'s chrome.
    pub fn set_uvs(&mut self, kind: PartKind, uvs: &[Vec2]) {
        for merged in &mut self.models {
            if let Some(first) = merged.submeshes.first_vertex(kind) {
                merged.model.set_uvs(first, uvs);
            }
        }
    }

    /// The shared atlas texture.
    pub fn atlas(&self) -> &GpuTexture {
        &self.atlas
    }
}

/// Culls the front or the back faces, after drawing what is queued.
fn set_culled_faces(mode: raylib::ffi::rlCullMode) {
    // SAFETY: these only change GL state; the window exists while a scene is being drawn.
    #[allow(unsafe_code)]
    unsafe {
        raylib::ffi::rlDrawRenderBatchActive();
        raylib::ffi::rlSetCullFace(mode as i32);
    }
}

/// Switches depth writes after drawing what is queued, so it keeps the old state.
pub(crate) fn set_depth_writes(switch: Switch) {
    // SAFETY: these only change GL state; the window exists while a scene is being drawn.
    #[allow(unsafe_code)]
    unsafe {
        raylib::ffi::rlDrawRenderBatchActive();
        if switch == Switch::On {
            raylib::ffi::rlEnableDepthMask();
        } else {
            raylib::ffi::rlDisableDepthMask();
        }
    }
}
