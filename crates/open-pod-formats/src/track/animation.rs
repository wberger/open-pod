// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedMat3, FixedVec3};
use open_pod_pbdf::Reader;

use super::Route;
use super::direction::TrackEvent;
use super::events::parse_event_list;
use super::skip;
use crate::common::{Face, FaceIndices, Mesh, MeshFlags};
use crate::{AssetVariant, FormatError, Result};

/// Name of the wrong-way sign, the only animation with loop points. It is a HUD element that the
/// game runs per viewport, not part of the scenery.
pub const WRONG_WAY_ANIMATION: &str = "wrongway.ani";

/// The pose of one animated object in one frame: `world = position + Σ local[i]·rows[i]`,
/// relative to the placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationKey {
    /// Orientation (rows are the object's axes).
    pub rotation: FixedMat3,
    /// Position.
    pub position: FixedVec3,
}

/// A 3-D animation track: objects and their pose per frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectTrack {
    /// First frame of the track within the animation.
    pub start: i32,
    /// Name of the texture chapter the faces refer to (one of the track's chapters).
    pub texture_name: String,
    /// The animated objects.
    pub objects: Vec<Mesh>,
    /// `keys[frame][object]`; `None` keeps the previous pose (does not occur in the
    /// shipped files).
    pub keys: Vec<Vec<Option<AnimationKey>>>,
}

/// The wrong-way sign's loop: it plays in to `start`, loops back from `end` while the car drives
/// the wrong way, then plays out from `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopFrames {
    /// Where a loop starts again.
    pub start: i32,
    /// Where a loop ends, and the way out starts.
    pub end: i32,
}

/// Where a placed animation shows, as it plays: its frame, and how far events moved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationFrame {
    /// The frame, from 0.
    pub frame: usize,
    /// The move of its placement, in world units.
    pub offset: FixedVec3,
}

/// One `.ani` file. Its 2-D sprite tracks are read past (no shipped track has any).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationFile {
    /// Source file name.
    pub file: String,
    /// Number of frames.
    pub frame_count: i32,
    /// The wrong-way sign's loop; `None` for the others.
    pub loop_frames: Option<LoopFrames>,
    /// The 3-D tracks.
    pub tracks: Vec<ObjectTrack>,
}

impl AnimationFile {
    /// The wrong-way sign, played per view apart from the scenery.
    #[must_use]
    pub fn is_wrong_way(&self) -> bool {
        self.file.eq_ignore_ascii_case(WRONG_WAY_ANIMATION)
    }
}

/// A placed animation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationPlacement {
    /// Index into [`Animations::files`].
    pub descriptor: usize,
    /// Whether it plays from the start of the race or waits for a `Lance Anim`.
    pub start: AnimationStart,
    /// Whether it advances; `Fige Anim` and `Bloque Anim` freeze it, `Lance Anim` frees it.
    pub motion: AnimationMotion,
    /// Playback speed: `2^speed` frames per second.
    pub speed: i32,
    /// Set for the wrong-way sign (drawn in front of everything).
    pub fixed: bool,
    /// Events at frames: in the shipped tracks one `Relance Anim` each.
    pub frame_events: Vec<FrameEvent>,
    /// Position of the animation's origin.
    pub position: FixedVec3,
    /// Orientation (rows are the axes).
    pub rotation: FixedMat3,
}

/// How a placed animation begins the race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationStart {
    /// Playing.
    Running,
    /// Stopped until a `Lance Anim` starts it.
    Waiting,
}

/// Whether a placed animation's frames advance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationMotion {
    /// Its frames advance.
    Advancing,
    /// It stands at its frame.
    Frozen,
}

/// An event an animation runs when it reaches a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameEvent {
    /// Index into [`Animations::events`], if any.
    pub event: Option<usize>,
    /// The frame. The game never runs one beyond the animation's last frame before the first
    /// update, and never again.
    pub frame: i32,
}

/// Animated objects of a track (`.anc`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Animations {
    /// The file's name, which the events that start, freeze and stop animations name too.
    pub name: String,
    /// The events the placements run at frames.
    pub events: Vec<TrackEvent>,
    /// The animation files.
    pub files: Vec<AnimationFile>,
    /// Placements per list: list 0 is global, list `1 + s` belongs to sector `s`.
    pub placements: Vec<Vec<AnimationPlacement>>,
}

impl Animations {
    /// Every placement with its list, numbered as the playback and the scene count them: list by
    /// list, each in its order, the wrong-way sign included.
    pub fn numbered(&self) -> impl Iterator<Item = (usize, &AnimationPlacement)> {
        (self.placements.iter().enumerate())
            .flat_map(|(list, placements)| placements.iter().map(move |p| (list, p)))
    }

    /// The number ([`Self::numbered`]) of placement `index` of list `list`, if the list has it.
    #[must_use]
    pub fn placement_number(&self, list: usize, index: usize) -> Option<usize> {
        let before: usize = self.placements.get(..list)?.iter().map(Vec::len).sum();
        (index < self.placements.get(list)?.len()).then_some(before + index)
    }

    /// Parses the animations of file `name`; `sectors` is the route's sector count.
    pub(super) fn parse(
        r: &mut Reader<'_>,
        name: String,
        sectors: usize,
        variant: AssetVariant,
    ) -> Result<Self> {
        let events = parse_event_list(r)?;
        let count = r.count(4)?;
        let files = (0..count)
            .map(|_| {
                let file = r.pstring()?;
                // Two 32-bit words, of which the game keeps the low halves.
                let loop_frames = if file.eq_ignore_ascii_case(WRONG_WAY_ANIMATION) {
                    let start = r.i32()?;
                    let end = r.i32()?;
                    Some(LoopFrames {
                        start: i32::from(start as i16),
                        end: i32::from(end as i16),
                    })
                } else {
                    None
                };
                Ok(AnimationFile {
                    loop_frames,
                    ..parse_file(r, file, variant)?
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let _total = r.i32()?;
        let placements = (0..=sectors)
            .map(|_| {
                let n = r.count(4)?;
                let _event_count = r.i32()?;
                (0..n)
                    .map(|_| parse_placement(r, files.len()))
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            name,
            events,
            files,
            placements,
        })
    }

    /// Placements with the list they belong to (`None` = global, else the sector).
    pub fn placements_by_sector(
        &self,
    ) -> impl Iterator<Item = (Option<usize>, &AnimationPlacement)> {
        self.placements
            .iter()
            .enumerate()
            .flat_map(|(list, ps)| ps.iter().map(move |p| (list.checked_sub(1), p)))
    }
}

fn parse_file(r: &mut Reader<'_>, file: String, variant: AssetVariant) -> Result<AnimationFile> {
    let sprite_tracks = r.count(4)?;
    let object_tracks = r.count(4)?;
    let frame_count = r.i32()?;
    let tracks = (0..object_tracks)
        .map(|_| {
            let start = r.i32()?;
            let frames = r.count(0)?;
            let flags = MeshFlags {
                has_material: r.i32()? != 0,
                has_mirror: false,
            };
            let object_count = r.count(4)?;
            let texture_name = r.pstring()?;
            let objects = (0..object_count)
                .map(|_| Mesh::parse(r, flags))
                .collect::<Result<Vec<_>>>()?;
            let keys = (0..frames)
                .map(|_| {
                    (0..object_count)
                        .map(|_| {
                            Ok(if r.i32()? != 0 {
                                Some(AnimationKey {
                                    rotation: r.mat3()?,
                                    position: r.vec3()?,
                                })
                            } else {
                                None
                            })
                        })
                        .collect::<Result<Vec<_>>>()
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(ObjectTrack {
                start,
                texture_name,
                objects,
                keys,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    for _ in 0..sprite_tracks {
        skip::sprite_track(r, variant)?;
    }
    Ok(AnimationFile {
        file,
        frame_count,
        loop_frames: None,
        tracks,
    })
}

fn parse_placement(r: &mut Reader<'_>, files: usize) -> Result<AnimationPlacement> {
    let raw = r.i32()?;
    let descriptor = usize::try_from(raw)
        .ok()
        .filter(|&d| d < files)
        .ok_or_else(|| FormatError::invalid("animation descriptor", raw))?;
    let start = if r.i32()? == 0 {
        AnimationStart::Running
    } else {
        AnimationStart::Waiting
    };
    let motion = if r.i32()? == 0 {
        AnimationMotion::Advancing
    } else {
        AnimationMotion::Frozen
    };
    let fixed = r.i32()? != 0;
    let speed = r.i32()?;
    let events = r.count(8)?;
    let frame_events = (0..events)
        .map(|_| {
            Ok(FrameEvent {
                event: usize::try_from(r.i32()?).ok(),
                frame: r.i32()?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(AnimationPlacement {
        descriptor,
        start,
        motion,
        speed,
        fixed,
        frame_events,
        position: r.vec3()?,
        rotation: r.mat3()?,
    })
}

/// One key of a texture animation: the face's page and corner texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureKey {
    /// Texture page in the route chapter.
    pub page: u32,
    /// Texel coordinates per corner.
    pub uv: [[u32; 2]; 4],
}

/// A texture animation (`.cta`): keys and a time line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureAnimation {
    /// Source file name.
    pub file: String,
    /// The keys.
    pub keys: Vec<TextureKey>,
    /// Length of one cycle in seconds.
    pub duration: Fixed,
    /// `(time, key)` steps, in time order; a negative key restores the face's own mapping.
    pub steps: Vec<(Fixed, i32)>,
}

/// A face driven by a texture animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimatedFace {
    /// Sector index.
    pub sector: usize,
    /// Face index within the sector's mesh (resolved from the file's triangle or quad index).
    pub face: usize,
    /// What happens at the end of a cycle (2 = loop, otherwise stop; always 0 as shipped).
    pub on_end: i32,
}

/// The runtime face list a texture animation addresses: the game keeps a sector's triangles and
/// quads apart, and `polyIndex` counts within one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceList {
    /// `indexCount` 3: the sector's triangles.
    Triangles,
    /// `indexCount` 4: the sector's quads.
    Quads,
}

impl FaceList {
    /// The list for a stored corner count; other counts address no face.
    pub fn from_corner_count(count: i32) -> Option<Self> {
        match count {
            3 => Some(Self::Triangles),
            4 => Some(Self::Quads),
            _ => None,
        }
    }

    /// Index in `mesh.faces` of the `n`-th face of this list (file order is kept).
    pub fn face_index(self, mesh: &Mesh, n: usize) -> Option<usize> {
        mesh.faces
            .iter()
            .enumerate()
            .filter(|(_, f)| Self::of(f) == self)
            .nth(n)
            .map(|(i, _)| i)
    }

    fn of(face: &Face) -> Self {
        match face.indices {
            FaceIndices::Tri(_) => Self::Triangles,
            FaceIndices::Quad(_) => Self::Quads,
        }
    }
}

/// Texture animations of a track (`.ita` + `.cta`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextureAnimations {
    /// The animations.
    pub animations: Vec<TextureAnimation>,
    /// Per animation index, the faces it drives.
    pub targets: Vec<(usize, Vec<AnimatedFace>)>,
}

impl TextureAnimations {
    pub(super) fn parse(r: &mut Reader<'_>, route: &Route) -> Result<Self> {
        let count = r.count(4)?;
        let animations = (0..count)
            .map(|_| {
                let file = r.pstring()?;
                let n = r.count(36)?;
                let keys = (0..n)
                    .map(|_| {
                        let page = r.u32()?;
                        let mut uv = [[0u32; 2]; 4];
                        for corner in &mut uv {
                            *corner = [r.u32()?, r.u32()?];
                        }
                        Ok(TextureKey { page, uv })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let duration = r.fixed()?;
                let n = r.count(8)?;
                let steps = (0..n)
                    .map(|_| Ok((r.fixed()?, r.i32()?)))
                    .collect::<Result<Vec<_>>>()?;
                Ok(TextureAnimation {
                    file,
                    keys,
                    duration,
                    steps,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let _poly_total = r.i32()?;
        let n = r.count(8)?;
        let targets = (0..n)
            .map(|_| {
                let animation = r.i32()?;
                let animation = usize::try_from(animation)
                    .ok()
                    .filter(|&a| a < animations.len())
                    .ok_or_else(|| FormatError::invalid("texture animation", animation))?;
                let sectors = r.count(8)?;
                let mut faces = Vec::new();
                for _ in 0..sectors {
                    let sector = r.i32()?;
                    let n = r.count(12)?;
                    for _ in 0..n {
                        let on_end = r.i32()?;
                        let list = FaceList::from_corner_count(r.i32()?);
                        let index = r.i32()?;
                        // References that address no face are dropped.
                        let resolved = usize::try_from(sector).ok().and_then(|sector| {
                            let mesh = &route.sectors.get(sector)?.mesh;
                            let face = list?.face_index(mesh, usize::try_from(index).ok()?)?;
                            Some(AnimatedFace {
                                sector,
                                face,
                                on_end,
                            })
                        });
                        faces.extend(resolved);
                    }
                }
                Ok((animation, faces))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            animations,
            targets,
        })
    }

    /// Appends another texture-animation file's content.
    pub(super) fn extend(&mut self, other: Self) {
        let base = self.animations.len();
        self.animations.extend(other.animations);
        self.targets
            .extend(other.targets.into_iter().map(|(a, f)| (a + base, f)));
    }
}

/// Texture and sector animations (main-section item 14).
///
/// The stored count is twice the number of entries. Sector animations ("ANIME SECTEUR", flip-book
/// meshes) are read past: no shipped track has any.
pub(super) fn parse_surface_animations(
    r: &mut Reader<'_>,
    route: &Route,
) -> Result<TextureAnimations> {
    let n = r.count(0)?;
    let mut all = TextureAnimations::default();
    for _ in 0..n.div_ceil(2) {
        if r.pstring()? == "ANIME SECTEUR" {
            skip::sector_animation(r)?;
        } else {
            all.extend(TextureAnimations::parse(r, route)?);
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{Face, FaceFill, FaceIndices, FaceProperty, Shading};
    use open_pod_math::Fixed;

    /// Placements count list by list: the global list's first, then each sector's.
    #[test]
    fn placements_are_numbered_list_by_list() {
        let placement = AnimationPlacement {
            descriptor: 0,
            start: AnimationStart::Running,
            motion: AnimationMotion::Advancing,
            speed: 0,
            fixed: false,
            frame_events: Vec::new(),
            position: FixedVec3::ZERO,
            rotation: FixedMat3::IDENTITY,
        };
        let animations = Animations {
            name: String::new(),
            events: Vec::new(),
            files: Vec::new(),
            placements: vec![vec![placement.clone(); 2], Vec::new(), vec![placement; 3]],
        };
        let lists: Vec<usize> = animations.numbered().map(|(list, _)| list).collect();
        assert_eq!(lists, [0, 0, 2, 2, 2]);
        assert_eq!(animations.placement_number(0, 1), Some(1));
        assert_eq!(animations.placement_number(2, 0), Some(2));
        assert_eq!(animations.placement_number(2, 3), None);
        assert_eq!(animations.placement_number(1, 0), None);
        assert_eq!(animations.placement_number(9, 0), None);
    }

    fn face(indices: FaceIndices) -> Face {
        Face {
            material: None,
            indices,
            normal: FixedVec3::ZERO,
            shading: Shading::Flat,
            fill: FaceFill::Color(0),
            unknown: [0; 4],
            mirror: None,
            property: FaceProperty(1),
        }
    }

    #[test]
    fn poly_index_counts_within_triangles_or_quads() {
        // Faces: tri, quad, tri, quad.
        let tri = || face(FaceIndices::Tri([0, 1, 2]));
        let quad = || face(FaceIndices::Quad([0, 1, 2, 3]));
        let mesh = Mesh {
            vertices: vec![FixedVec3::ZERO; 4],
            faces: vec![tri(), quad(), tri(), quad()],
            vertex_normals: vec![FixedVec3::ZERO; 4],
            radius: Fixed::ONE,
        };
        assert_eq!(FaceList::Triangles.face_index(&mesh, 1), Some(2));
        assert_eq!(FaceList::Quads.face_index(&mesh, 0), Some(1));
        assert_eq!(FaceList::Quads.face_index(&mesh, 1), Some(3));
        assert_eq!(FaceList::Quads.face_index(&mesh, 2), None);
    }
}
