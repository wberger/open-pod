// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeSet, HashSet};

use glam::{Mat4, Vec3};
use open_pod_formats::common::{FaceFill, FaceIndices, Mesh, Shading};
use open_pod_formats::track::{
    AnimationFile, AnimationPlacement, Animations, Track, WRONG_WAY_ANIMATION,
};
use open_pod_math::{FixedMat3, FixedVec3};

use crate::animation::{AnimatedFaces, AnimatedObject, Playback, variant_of_key};
use crate::light::{self, ObjectLight, RenderProfile};
use crate::light_source::{self, LightSource};
use crate::sky::SkyView;
use crate::wrong_way::{SignLight, SignPart, SignTiming, WrongWaySign};
use crate::{TextureAtlas, TriMesh, build_lit_mesh, build_mirror_mesh, coords};

/// What a [`TrackLayer`] contains, for toggling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerKind {
    /// The route sectors: road, walls, terrain, buildings.
    Road,
    /// Placed decoration models.
    Decoration,
    /// 3dfx mirror faces of the route, with their own shader.
    Mirror,
}

/// Geometry that shares one texture atlas, already in track (world) space.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackLayer {
    /// What the layer shows.
    pub kind: LayerKind,
    /// Index into [`TrackScene::atlases`].
    pub atlas: usize,
    /// The route sector the game draws it with.
    pub sector: usize,
    /// The triangles, with the game's light baked into the vertex colours.
    pub mesh: TriMesh,
}

/// The event that restarts an animation.
const RESTART_EVENT: &str = "Relance Anim";
/// Raw colour of the 3dfx build's flat stand-in faces.
const WHITE: u32 = 0xFF_FFFF;
/// The route's atlas.
const ROUTE_ATLAS: usize = 0;
/// The animations' global list.
const GLOBAL_LIST: usize = 0;
/// The fastest rate a sign's speed may ask, `2^MOST_SPEED` frames a second.
const MOST_SPEED: i32 = 10;

/// The environment's list of decorations that move when hit.
const MOVABLE_LIST: usize = 0;

/// A decoration that moves: its model, lit where it is placed, and that placement.
#[derive(Clone, Debug, PartialEq)]
pub struct MovableObject {
    /// Index into [`TrackScene::atlases`].
    pub atlas: usize,
    /// The model in its own frame.
    pub mesh: TriMesh,
    /// Where the track places it.
    pub placed: Mat4,
}

/// A track converted for display: a few large meshes in world space, plus the animated
/// parts and the sky.
///
/// The game draws a sector only from itself and the sectors that list it as visible, so
/// each sector's road, mirror faces and decorations per model are a layer of their own
/// (design decision D17).
#[derive(Clone, Debug, PartialEq)]
pub struct TrackScene {
    /// Atlas 0 holds the route textures, then one atlas per decoration model.
    pub atlases: Vec<TextureAtlas>,
    /// The static layers, road first. Texture-animated faces are not in the road layer.
    pub layers: Vec<TrackLayer>,
    /// The decorations that move when hit, the environment's global list in order.
    pub movable_objects: Vec<MovableObject>,
    /// Animated objects (`.anc`), each with its world pose per frame.
    pub animated_objects: Vec<AnimatedObject>,
    /// Route faces with animated texture mapping.
    pub animated_faces: Vec<AnimatedFaces>,
    /// The wrong-way sign, played per view (not in [`Self::animated_objects`]).
    pub wrong_way: Option<WrongWaySign>,
    /// Sky plane, panorama and sun.
    pub sky: SkyView,
    /// The race's far plane ([`crate::light::draw_distance`]).
    pub draw_distance: f32,
    /// Per sector, the sectors visible from it.
    visibility: Vec<Vec<usize>>,
}

impl TrackScene {
    /// Converts a parsed track.
    pub fn from_track(track: &Track, profile: RenderProfile) -> Self {
        let mut atlases = vec![TextureAtlas::from_chapter(Some(&track.route.textures))];
        // Chapters by name, for animations that refer to one (`ObjectTrack::texture_name`).
        let mut chapters = vec![(track.route.texture_name.clone(), 0)];
        let object_light = ObjectLight::new(track.lighting.as_ref());
        let sector_lights = SectorLights::new(track);

        let mut layers = build_route_layers(track, &atlases[0], profile);

        let mut movable_objects = Vec::new();
        if let Some(env) = &track.environment {
            let first_atlas = atlases.len();
            for (d, descriptor) in env.descriptors.iter().enumerate() {
                let atlas = TextureAtlas::from_chapter(Some(&descriptor.textures));
                // The global list moves when hit; list `1 + s` stays in sector `s`.
                for (list, placements) in env.placements.iter().enumerate().skip(MOVABLE_LIST + 1) {
                    let lights = sector_lights.for_list(list);
                    let mut mesh = TriMesh::default();
                    for placement in placements.iter().filter(|p| p.descriptor == d) {
                        let transform = coords::decoration(placement.position, placement.rotation);
                        let instance = build_object_mesh(
                            &descriptor.decor.mesh,
                            &atlas,
                            transform,
                            object_light,
                            &lights,
                            profile,
                        );
                        mesh.append(&instance, transform);
                    }
                    if !mesh.is_empty() {
                        layers.push(TrackLayer {
                            kind: LayerKind::Decoration,
                            atlas: atlases.len(),
                            sector: list - 1,
                            mesh,
                        });
                    }
                }
                chapters.push((descriptor.texture_name.clone(), atlases.len()));
                atlases.push(atlas);
            }
            let global = env
                .placements
                .get(MOVABLE_LIST)
                .map_or(&[][..], Vec::as_slice);
            movable_objects = global
                .iter()
                .map(|placement| {
                    let atlas = first_atlas + placement.descriptor;
                    let placed = coords::decoration(placement.position, placement.rotation);
                    MovableObject {
                        atlas,
                        mesh: build_object_mesh(
                            &env.descriptors[placement.descriptor].decor.mesh,
                            &atlases[atlas],
                            placed,
                            object_light,
                            &sector_lights.for_list(MOVABLE_LIST),
                            profile,
                        ),
                        placed,
                    }
                })
                .collect();
        }

        let animated_objects = track.animations.as_ref().map_or_else(Vec::new, |anims| {
            build_animated_objects(
                anims,
                &track.event_types,
                &atlases,
                &chapters,
                object_light,
                &sector_lights,
                profile,
            )
        });
        let wrong_way = track.animations.as_ref().and_then(|anims| {
            let light = PartLight {
                atlases: &atlases,
                object_light,
                lights: &sector_lights.for_list(GLOBAL_LIST),
                profile,
            };
            build_wrong_way_sign(anims, &chapters, &light)
        });
        let animated_faces = build_animated_faces(track, &atlases[0], profile);

        Self {
            atlases,
            layers,
            movable_objects,
            animated_objects,
            animated_faces,
            wrong_way,
            sky: SkyView::from_track(track),
            draw_distance: crate::light::draw_distance(profile, &track.world),
            visibility: track.visibility.clone(),
        }
    }

    /// Whether the game draws `sector` while the viewed car is in `viewed`: that sector and its
    /// visibility list.
    pub fn draws(&self, viewed: usize, sector: usize) -> bool {
        sector == viewed
            || self
                .visibility
                .get(viewed)
                .is_some_and(|visible| visible.contains(&sector))
    }

    /// Axis-aligned bounds of all layers.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.layers
            .iter()
            .filter_map(|l| l.mesh.bounds(Mat4::IDENTITY))
            .reduce(|(lo, hi), (l, h)| (lo.min(l), hi.max(h)))
    }

    /// Total triangle count of the layers of one kind.
    pub fn triangle_count(&self, kind: LayerKind) -> usize {
        self.layers
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| l.mesh.triangle_count())
            .sum()
    }

    /// Returns `true` if a ray from `origin` along `direction` hits static geometry.
    pub fn occludes(&self, origin: Vec3, direction: Vec3) -> bool {
        self.layers
            .iter()
            .any(|l| l.mesh.ray_hits(origin, direction))
    }
}

/// The drawn route sectors, a road layer each, and in the Glide profile a mirror layer for
/// their mirror faces.
fn build_route_layers(
    track: &Track,
    atlas: &TextureAtlas,
    profile: RenderProfile,
) -> Vec<TrackLayer> {
    let animated: HashSet<(usize, usize)> = track
        .texture_animations
        .targets
        .iter()
        .flat_map(|(_, faces)| faces.iter().map(|f| (f.sector, f.face)))
        .collect();
    let drawn = drawn_sectors(&track.visibility);
    let mut layers = Vec::new();
    let mut mirrors = Vec::new();
    for (s, sector) in track.route.sectors.iter().enumerate() {
        if !drawn[s] {
            continue;
        }
        let mut mesh = sector.mesh.clone();
        let mut index = 0;
        mesh.faces.retain(|_| {
            index += 1;
            !animated.contains(&(s, index - 1))
        });

        // PODX3DFX leaves mirror faces out of the world pass; PODMMX has none.
        if profile == RenderProfile::Glide {
            let mirror = Mesh {
                faces: mesh
                    .faces
                    .iter()
                    .filter(|f| f.is_mirror())
                    .cloned()
                    .collect(),
                ..mesh.clone()
            };
            if !mirror.faces.is_empty() {
                mirrors.push(TrackLayer {
                    kind: LayerKind::Mirror,
                    atlas: 0,
                    sector: s,
                    mesh: build_mirror_sector_mesh(track, s, &mirror, atlas),
                });
            }
            mesh.faces.retain(|f| !f.is_mirror());
        }
        let road = build_sector_mesh(track, s, &mesh, atlas, profile);
        if !road.is_empty() {
            layers.push(TrackLayer {
                kind: LayerKind::Road,
                atlas: 0,
                sector: s,
                mesh: road,
            });
        }
    }
    layers.extend(mirrors);
    layers
}

/// Route-sector geometry with its baked light; the game computes nothing else for it.
fn build_sector_mesh(
    track: &Track,
    sector: usize,
    mesh: &Mesh,
    atlas: &TextureAtlas,
    profile: RenderProfile,
) -> TriMesh {
    let baked = &track.route.sectors[sector].vertex_light;
    build_lit_mesh(mesh, atlas, profile, |corner| {
        let value = baked.get(corner.vertex).copied().unwrap_or(0);
        light::sector_vertex(value)
    })
}

/// Mirror faces of a route sector, with its baked light.
fn build_mirror_sector_mesh(
    track: &Track,
    sector: usize,
    mesh: &Mesh,
    atlas: &TextureAtlas,
) -> TriMesh {
    let baked = &track.route.sectors[sector].vertex_light;
    build_mirror_mesh(mesh, atlas, |corner| {
        let value = baked.get(corner.vertex).copied().unwrap_or(0);
        light::sector_vertex(value)
    })
}

/// An object placed with `transform`: ambient + directional + light sources, per vertex in its
/// placed position and orientation.
fn build_object_mesh(
    mesh: &Mesh,
    atlas: &TextureAtlas,
    transform: Mat4,
    object_light: ObjectLight,
    lights: &[LightSource],
    profile: RenderProfile,
) -> TriMesh {
    build_lit_mesh(mesh, atlas, profile, |corner| {
        let normal = transform
            .transform_vector3(corner.normal)
            .normalize_or_zero();
        let point = transform.transform_point3(corner.position);
        object_light.index(normal) + light_source::sum_at(lights, point)
    })
}

/// The light sources an object in each placement list sees.
struct SectorLights {
    /// Per sector: its own lights, then those of every sector in its visibility list.
    per_sector: Vec<Vec<LightSource>>,
}

impl SectorLights {
    fn new(track: &Track) -> Self {
        let Some(lighting) = &track.lighting else {
            return Self {
                per_sector: Vec::new(),
            };
        };
        let own = |s: usize| lighting.sectors.get(s).into_iter().flatten();
        let per_sector = (0..track.route.sectors.len())
            .map(|s| {
                let visible = track.visibility.get(s).into_iter().flatten();
                own(s)
                    .chain(visible.flat_map(|&v| own(v)))
                    .map(LightSource::new)
                    .collect()
            })
            .collect();
        Self { per_sector }
    }

    /// Lights for placement list `list` (0 = global: none, `1 + s` = sector `s`).
    fn for_list(&self, list: usize) -> Vec<LightSource> {
        list.checked_sub(1)
            .and_then(|s| self.per_sector.get(s))
            .cloned()
            .unwrap_or_default()
    }
}

/// Every object of every placed animation, except the wrong-way sign (a HUD element).
fn build_animated_objects(
    anims: &Animations,
    event_types: &[String],
    atlases: &[TextureAtlas],
    chapters: &[(String, usize)],
    object_light: ObjectLight,
    sector_lights: &SectorLights,
    profile: RenderProfile,
) -> Vec<AnimatedObject> {
    let mut out = Vec::new();
    for (list, placements) in anims.placements.iter().enumerate() {
        let lights = sector_lights.for_list(list);
        for placement in placements {
            let file = &anims.files[placement.descriptor];
            if file.file.eq_ignore_ascii_case(WRONG_WAY_ANIMATION) {
                continue;
            }
            let base = (placement.position, placement.rotation);
            let frames = usize::try_from(file.frame_count).unwrap_or(0).max(1);
            let playback = playback(anims, event_types, placement, file.frame_count);
            let light = PartLight {
                atlases,
                object_light,
                lights: &lights,
                profile,
            };
            for part in file_parts(file, chapters, base, frames, &light) {
                out.push(AnimatedObject {
                    atlas: part.atlas,
                    mesh: part.mesh,
                    poses: part.poses,
                    frames_per_second: 2f32.powi(placement.speed),
                    playback,
                    // List 0 is global, list `1 + s` sector `s`.
                    sector: list.checked_sub(1),
                });
            }
        }
    }
    out
}

/// What a part is lit with.
struct PartLight<'a> {
    atlases: &'a [TextureAtlas],
    object_light: ObjectLight,
    lights: &'a [LightSource],
    profile: RenderProfile,
}

/// Every part of an animation file placed at `base`, posed per frame and lit in its first
/// pose.
fn file_parts(
    file: &AnimationFile,
    chapters: &[(String, usize)],
    base: (FixedVec3, FixedMat3),
    frames: usize,
    light: &PartLight<'_>,
) -> Vec<SignPart> {
    let mut out = Vec::new();
    for track in &file.tracks {
        // A part naming a chapter the track lacks gets flat white faces, as in the 3dfx build. Only
        // ROAD70's propeller (`SEWER`) does.
        let chapter = chapters
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&track.texture_name))
            .map(|&(_, a)| a);
        let start = usize::try_from(track.start).unwrap_or(0);
        for (o, object) in track.objects.iter().enumerate() {
            let mut poses = Vec::with_capacity(frames);
            // Before its first key, a part stands at the instance's placement.
            let mut last = part_pose(base, (FixedVec3::ZERO, FixedMat3::IDENTITY));
            for frame in 0..frames {
                let key = frame
                    .checked_sub(start)
                    .map_or(0, |f| f.min(track.keys.len().saturating_sub(1)));
                if let Some(Some(k)) = track
                    .keys
                    .get(key)
                    .map(|keys| keys.get(o).copied().flatten())
                {
                    last = part_pose(base, (k.position, k.rotation));
                }
                poses.push(last);
            }
            let rest = poses.first().copied().unwrap_or(last);
            // Light is computed once, in the first pose (the game relights every frame).
            let white;
            let (atlas, object) = if let Some(atlas) = chapter {
                (atlas, object)
            } else {
                white = flat_white(object);
                (ROUTE_ATLAS, &white)
            };
            let mesh = build_object_mesh(
                object,
                &light.atlases[atlas],
                rest,
                light.object_light,
                light.lights,
                light.profile,
            );
            out.push(SignPart { atlas, mesh, poses });
        }
    }
    out
}

/// The wrong-way sign: the global placement of `wrongway.ani`, posed in the sign's space. The game
/// replaces the placement's position with the eye-space place ([`crate::sign_frame`]) and keeps its
/// rotation. Lit by the global list's lights, as the other global animations, in each frame
/// ([`WrongWaySign::colors`]).
fn build_wrong_way_sign(
    anims: &Animations,
    chapters: &[(String, usize)],
    light: &PartLight<'_>,
) -> Option<WrongWaySign> {
    let (placement, file, loop_frames) = anims.placements.iter().flatten().find_map(|p| {
        let file = &anims.files[p.descriptor];
        file.loop_frames.map(|l| (p, file, l))
    })?;
    let frames = usize::try_from(file.frame_count).ok()?.max(1);
    let frame = |f: i32| usize::try_from(f).ok().filter(|&f| f < frames);
    let timing = SignTiming {
        frames_per_second: 1 << placement.speed.clamp(0, MOST_SPEED),
        loop_start: frame(loop_frames.start)?,
        loop_end: frame(loop_frames.end)?,
        last: frames - 1,
    };
    let base = (FixedVec3::ZERO, placement.rotation);
    Some(WrongWaySign {
        parts: file_parts(&triangles_first(file), chapters, base, frames, light),
        timing,
        light: SignLight {
            object: light.object_light,
            lights: light.lights.to_vec(),
        },
    })
}

/// The file with each part's triangles before its quads, as PODX3DFX draws a part's faces.
fn triangles_first(file: &AnimationFile) -> AnimationFile {
    let mut file = file.clone();
    for object in file.tracks.iter_mut().flat_map(|t| &mut t.objects) {
        object
            .faces
            .sort_by_key(|face| matches!(face.indices, FaceIndices::Quad(_)));
    }
    file
}

/// Loops when a `Relance Anim` sits within its frames; the game drops a restart beyond the last
/// frame, so the animation plays once (ROAD70's propeller: frame 118 of 59).
fn playback(
    anims: &Animations,
    event_types: &[String],
    placement: &AnimationPlacement,
    frame_count: i32,
) -> Playback {
    let restarts = placement.frame_events.iter().any(|e| {
        (0..frame_count).contains(&e.frame)
            && e.event
                .and_then(|i| anims.events.get(i))
                .and_then(|event| event_types.get(event.kind))
                .is_some_and(|name| name == RESTART_EVENT)
    });
    if restarts {
        Playback::Loop
    } else {
        Playback::Once
    }
}

/// The 3dfx build's stand-in for a part without its chapter: flat faces of colour `0xFFFFFF`.
fn flat_white(object: &Mesh) -> Mesh {
    let mut white = object.clone();
    for face in &mut white.faces {
        face.shading = Shading::Flat;
        face.fill = FaceFill::Color(WHITE);
    }
    white
}

/// An animation part's key placed by its instance.
fn part_pose(instance: (FixedVec3, FixedMat3), key: (FixedVec3, FixedMat3)) -> Mat4 {
    coords::decoration(instance.0, instance.1) * coords::decoration(key.0, key.1)
}

/// The texture-animated route faces, one entry per animation target and sector: the game
/// swaps the texture of faces in the sector's mesh, so they are drawn only with it.
fn build_animated_faces(
    track: &Track,
    atlas: &TextureAtlas,
    profile: RenderProfile,
) -> Vec<AnimatedFaces> {
    let anims = &track.texture_animations;
    let mut groups = Vec::new();
    for (a, faces) in &anims.targets {
        let animation = &anims.animations[*a];
        let steps: Vec<(f32, usize)> = animation
            .steps
            .iter()
            .map(|&(t, key)| (t.to_f32(), variant_of_key(key, animation.keys.len())))
            .collect();
        let sectors: BTreeSet<usize> = faces.iter().map(|f| f.sector).collect();
        for sector_index in sectors {
            let Some(sector) = track.route.sectors.get(sector_index) else {
                continue;
            };
            let mut variants = vec![TriMesh::default(); animation.keys.len() + 1];
            let own = faces.iter().filter(|f| f.sector == sector_index);
            for face in own.filter_map(|f| sector.mesh.faces.get(f.face)) {
                for (v, variant) in variants.iter_mut().enumerate() {
                    let mut face = face.clone();
                    if let Some(key) = v.checked_sub(1).map(|k| animation.keys[k]) {
                        face.fill = FaceFill::Texture {
                            page: key.page,
                            uv: key.uv,
                        };
                    }
                    let single = Mesh {
                        faces: vec![face],
                        ..sector.mesh.clone()
                    };
                    variant.append(
                        &build_sector_mesh(track, sector_index, &single, atlas, profile),
                        Mat4::IDENTITY,
                    );
                }
            }
            if !variants[0].is_empty() {
                groups.push(AnimatedFaces {
                    atlas: 0,
                    sector: sector_index,
                    variants,
                    duration: animation.duration.to_f32(),
                    steps: steps.clone(),
                });
            }
        }
    }
    groups
}

/// Sectors the game can draw. It draws the viewed car's sector (`car+0x438`) and that sector's
/// visibility list. A sector no list contains and without a list of its own is no car sector
/// either, so it is never drawn: hidden helper geometry, e.g. CANYON's flat green walls. A track of
/// one sector is always drawn.
fn drawn_sectors(visibility: &[Vec<usize>]) -> Vec<bool> {
    let mut drawn: Vec<bool> = visibility
        .iter()
        .map(|own| !own.is_empty() || visibility.len() == 1)
        .collect();
    for &s in visibility.iter().flatten() {
        if let Some(d) = drawn.get_mut(s) {
            *d = true;
        }
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors_no_view_reaches_are_not_drawn() {
        // 0 sees 1; 2 has its own list (a sector the car can be in); 3 is listed by
        // nobody and lists nothing, like CANYON's green walls (sector 97).
        let visibility = vec![vec![1], vec![], vec![0], vec![]];
        assert_eq!(drawn_sectors(&visibility), [true, true, true, false]);
        // A track of one sector (TEST) is drawn.
        assert_eq!(drawn_sectors(&[vec![]]), [true]);
    }

    /// A part's point v lands at `instance.pos + R·(K·v + key.pos)`: both matrices take
    /// their columns as axes, as decorations do (`coords::decoration`).
    #[test]
    fn animation_parts_follow_the_game_formula() {
        use glam::Mat3;
        use open_pod_math::Fixed;
        let f = |x: f32, y: f32, z: f32| {
            FixedVec3::new(Fixed::from_f32(x), Fixed::from_f32(y), Fixed::from_f32(z))
        };
        // Neither symmetric: 90° about Z, then 90° about X.
        let r = FixedMat3 {
            rows: [f(0.0, -1.0, 0.0), f(1.0, 0.0, 0.0), f(0.0, 0.0, 1.0)],
        };
        let k = FixedMat3 {
            rows: [f(1.0, 0.0, 0.0), f(0.0, 0.0, -1.0), f(0.0, 1.0, 0.0)],
        };
        let (instance, key) = (f(10.0, 20.0, 30.0), f(1.0, 2.0, 3.0));
        let m3 = |m: FixedMat3| {
            Mat3::from_cols_array_2d(&m.rows.map(FixedVec3::to_f32_array)).transpose()
        };
        let v = Vec3::new(0.5, -1.0, 2.0);
        let pod = Vec3::from(instance.to_f32_array())
            + m3(r) * (m3(k) * v + Vec3::from(key.to_f32_array()));

        let got =
            part_pose((instance, r), (key, k)).transform_point3(coords::from_pod_f32(v.into()));
        assert!(
            got.abs_diff_eq(coords::from_pod_f32(pod.into()), 1e-4),
            "{got} vs {pod}"
        );
    }
}
