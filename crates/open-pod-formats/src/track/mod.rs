// SPDX-License-Identifier: GPL-3.0-or-later
//! Tracks (`.BL3` / `.BL4`).
//!
//! A track file is the concatenation of the level editor's part files. [`Track`] keeps the parts a
//! viewer needs: geometry and visibility lists, decorations, lights and light sources, animated
//! objects, texture animations, background, sky, repair zones and, per direction, the beacons,
//! starting grid and AI driving lines. The other parts (events, speakers, sector and sprite
//! animations, phases) are read past exactly, so every section boundary of the PBDF offset table is
//! verified.

mod animation;
mod competitors;
mod direction;
mod environment;
mod events;
mod graph;
mod lighting;
mod oem;
mod repair;
mod route;
mod skip;
mod world;

use open_pod_math::Fixed;
use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey, Reader};

/// Which way a track is driven: as built, or mirrored, the reverse block's way round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrackDirection {
    /// As built.
    #[default]
    Forward,
    /// The mirrored track: the reverse block, the other way round.
    Mirrored,
}

impl TrackDirection {
    /// The other way round.
    #[must_use]
    pub const fn flipped(self) -> Self {
        match self {
            Self::Forward => Self::Mirrored,
            Self::Mirrored => Self::Forward,
        }
    }
}

pub use animation::{
    AnimatedFace, AnimationFile, AnimationFrame, AnimationKey, AnimationMotion, AnimationPlacement,
    AnimationStart, Animations, FaceList, FrameEvent, LoopFrames, ObjectTrack, TextureAnimation,
    TextureAnimations, TextureKey, WRONG_WAY_ANIMATION,
};
pub use competitors::{Attack, Competitor};
pub use direction::{
    Beacon, Beacons, Difficulty, Direction, DrivingLines, GridSlot, LapTimes, TrackEvent, Trail,
};
pub use environment::{DecorDescriptor, DecorPlacement, Environment};
pub use events::{
    AnimationTargetParameters, EventParameters, Macros, Phases, ShuttleParameters, Speaker,
};
pub use graph::{GraphArc, GraphNeighbour, GraphNode, TrackGraph};
pub use lighting::TrackLighting;
pub use repair::RepairZone;
pub use route::{Route, Sector};
pub use world::{Background, FLARE_PAGE_SIZE, Sky, World};

use crate::{Edition, FormatError, ParseContext, Result};

/// PBDF key of track files (both variants).
pub const TRACK_KEY: PbdfKey = PbdfKey(0x0F7E);
/// PBDF block size of track files.
pub const TRACK_BLOCK_SIZE: usize = 0x4000;

/// File name that marks an absent optional part.
const ABSENT: &str = "NEANT";
/// The first int32 of the main section (`BINARY / CHEKSUM` otherwise).
const CHECK_VALUE: i32 = 3;

/// Offset-table entries. The forward direction and its EASY block follow the main section inline;
/// the reverse direction's EASY block follows entry 3.
const FORWARD_MEDIUM: usize = 1;
const FORWARD_HARD: usize = 2;
const REVERSE: usize = 3;
const REVERSE_MEDIUM: usize = 4;
const REVERSE_HARD: usize = 5;
const COMPETITORS_EASY: usize = 6;
const COMPETITORS_MEDIUM: usize = 7;
const COMPETITORS_HARD: usize = 8;

/// A parsed track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Geometry and its textures.
    pub route: Route,
    /// Names of the event types, which track events index (`.tev`).
    pub event_types: Vec<String>,
    /// Parameters of each event type, by the same index.
    pub event_parameters: Vec<EventParameters>,
    /// Macro chains (`.mev`).
    pub macros: Macros,
    /// Places sounds play from (`.hp`).
    pub speakers: Vec<Speaker>,
    /// Per sector, the sectors visible from it (`.zon`).
    pub visibility: Vec<Vec<usize>>,
    /// Per sector, whether its list is `−1`: contact searches then skip it.
    pub unsearchable: Vec<bool>,
    /// Decorations, if the track has any.
    pub environment: Option<Environment>,
    /// Light levels and sources, if the track has a light file.
    pub lighting: Option<TrackLighting>,
    /// Animated objects, if the track has an animation file.
    pub animations: Option<Animations>,
    /// Fog and background switches.
    pub world: World,
    /// The background panorama.
    pub background: Background,
    /// The sky plane.
    pub sky: Sky,
    /// Texture (UV) animations of route faces.
    pub texture_animations: TextureAnimations,
    /// Repair zones.
    pub repair_zones: Vec<RepairZone>,
    /// Seconds a repair takes, if the track has repair zones.
    pub repair_time: Option<Fixed>,
    /// Forward direction.
    pub forward: Direction,
    /// Reverse ("mirror") direction; old-style files without the 10-entry table have none.
    pub reverse: Option<Direction>,
    /// The computer drivers per difficulty, easy first; none in old-style files.
    pub competitors: Vec<Vec<Competitor>>,
}

impl Track {
    /// Decrypts and parses a track file.
    pub fn from_file_bytes(bytes: &[u8], ctx: ParseContext) -> Result<Self> {
        let block_size = BlockSize::new(TRACK_BLOCK_SIZE)?;
        let file = PbdfFile::decrypt_with(bytes, TRACK_KEY, block_size)?;
        let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
        let main = MainSection::parse(&mut r, ctx)?;
        if let Some(head) = main.oem_head.clone() {
            return oem::assemble(&file, &mut r, main, head);
        }

        // Old-style files have fewer entries and no reverse block.
        let has_reverse = file.section_count() == 10;
        let mut forward = Direction::parse(&mut r)?;
        for index in [FORWARD_MEDIUM, FORWARD_HARD] {
            if !has_reverse {
                break;
            }
            expect_section_start(&file, &r, index)?;
            forward
                .difficulties
                .push(Difficulty::parse(&mut r, Edition::Retail)?);
        }

        let reverse = if has_reverse {
            expect_section_start(&file, &r, REVERSE)?;
            let mut reverse = Direction::parse(&mut r)?;
            for index in [REVERSE_MEDIUM, REVERSE_HARD] {
                expect_section_start(&file, &r, index)?;
                reverse
                    .difficulties
                    .push(Difficulty::parse(&mut r, Edition::Retail)?);
            }
            Some(reverse)
        } else {
            None
        };
        let mut competitors = Vec::new();
        if has_reverse {
            for index in [COMPETITORS_EASY, COMPETITORS_MEDIUM, COMPETITORS_HARD] {
                expect_section_start(&file, &r, index)?;
                competitors.push(competitors::parse(&mut r)?);
            }
        }
        Ok(Self {
            route: main.route,
            event_types: main.event_types,
            event_parameters: main.event_parameters,
            macros: main.macros,
            speakers: main.speakers,
            visibility: main.visibility,
            unsearchable: main.unsearchable,
            environment: main.environment,
            lighting: main.lighting,
            animations: main.animations,
            world: main.world,
            background: main.background,
            sky: main.sky,
            texture_animations: main.texture_animations,
            repair_zones: main.repair_zones,
            repair_time: main.repair_time,
            forward,
            reverse,
            competitors,
        })
    }

    /// The direction data, forward or reverse. Falls back to forward if the file has no
    /// reverse block.
    pub fn direction(&self, way: TrackDirection) -> &Direction {
        match (&self.reverse, way) {
            (Some(r), TrackDirection::Mirrored) => r,
            _ => &self.forward,
        }
    }
}

/// The main section (items 1–15 of the format), before the direction blocks.
struct MainSection {
    event_types: Vec<String>,
    event_parameters: Vec<EventParameters>,
    macros: Macros,
    speakers: Vec<Speaker>,
    route: Route,
    visibility: Vec<Vec<usize>>,
    unsearchable: Vec<bool>,
    environment: Option<Environment>,
    lighting: Option<TrackLighting>,
    animations: Option<Animations>,
    world: World,
    background: Background,
    sky: Sky,
    texture_animations: TextureAnimations,
    repair_zones: Vec<RepairZone>,
    repair_time: Option<Fixed>,
    /// What OEM files keep in the main section that the later ones keep per direction.
    oem_head: Option<oem::Head>,
}

impl MainSection {
    fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self> {
        let variant = ctx.variant;
        let edition = ctx.edition;
        if edition == Edition::Retail {
            let check = r.i32()?;
            if check != CHECK_VALUE {
                return Err(FormatError::invalid("track check value", check));
            }
            let _unused = r.i32()?;
        }
        let (event_types, event_parameters) = match edition {
            Edition::Oem => events::parse_oem_event_types(r)?,
            Edition::Retail => events::parse_event_types(r)?,
        };
        let macros = Macros::parse(r)?;
        let lap_times = match edition {
            Edition::Oem => Some(LapTimes::parse(r)?),
            Edition::Retail => None,
        };
        let route = Route::parse(r, variant)?;
        let sectors = route.sectors.len();
        let (visibility, unsearchable) = parse_visibility(r, sectors)?;

        let name = r.pstring()?;
        let environment = if is_present(&name) {
            Some(Environment::parse(r, name, sectors, variant)?)
        } else {
            None
        };
        let lighting = if is_present(&r.pstring()?) {
            Some(TrackLighting::parse(r, ctx)?)
        } else {
            None
        };
        let name = r.pstring()?;
        let animations = if is_present(&name) {
            Some(Animations::parse(r, name, sectors, variant)?)
        } else {
            None
        };
        let oem_head = match lap_times {
            Some(lap_times) => {
                let (beacons, phases) = direction::parse_beacons(r, edition)?;
                Some(oem::Head {
                    lap_times,
                    beacons,
                    phases,
                })
            }
            None => None,
        };
        let speakers = if is_present(&r.pstring()?) {
            events::parse_speakers(r)?
        } else {
            Vec::new()
        };
        let world = World::parse(r)?;
        let background = Background::parse(r, variant)?;
        let sky = Sky::parse(r, variant)?;
        let texture_animations = animation::parse_surface_animations(r, &route)?;
        // OEM files keep pits in their tail instead.
        let (repair_zones, repair_time) = if edition == Edition::Retail && is_present(&r.pstring()?)
        {
            let (zones, time) = RepairZone::parse_list(r)?;
            (zones, Some(time))
        } else {
            (Vec::new(), None)
        };
        Ok(Self {
            event_types,
            event_parameters,
            macros,
            speakers,
            route,
            visibility,
            unsearchable,
            environment,
            lighting,
            animations,
            world,
            background,
            sky,
            texture_animations,
            repair_zones,
            repair_time,
            oem_head,
        })
    }
}

/// Visibility lists (`.zon`): per sector `int32 n; int32 visible[n]`, where `n = −1` means none.
fn parse_visibility(r: &mut Reader<'_>, sectors: usize) -> Result<(Vec<Vec<usize>>, Vec<bool>)> {
    let count = r.count(4)?;
    if count != sectors {
        return Err(FormatError::invalid(
            "visibility list count",
            format!("{count} for {sectors} sectors"),
        ));
    }
    let mut unsearchable = Vec::with_capacity(count);
    let lists = (0..count)
        .map(|_| {
            let raw = r.i32()?;
            unsearchable.push(raw < 0);
            let n = raw.max(0) as usize;
            if n > r.remaining() / 4 {
                return Err(FormatError::invalid("visibility list length", n));
            }
            (0..n)
                .map(|_| {
                    let s = r.i32()?;
                    usize::try_from(s)
                        .ok()
                        .filter(|&s| s < sectors)
                        .ok_or_else(|| FormatError::invalid("visible sector", s))
                })
                .collect()
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((lists, unsearchable))
}

/// Returns `false` for the `NEANT` marker of an absent part.
fn is_present(name: &str) -> bool {
    !name.eq_ignore_ascii_case(ABSENT)
}

/// The reader must have consumed everything up to the next offset-table entry. A mismatch
/// means a part was read with the wrong layout.
fn expect_section_start(file: &PbdfFile, r: &Reader<'_>, index: usize) -> Result<()> {
    let expected = file
        .section_offset(index)
        .ok_or(FormatError::MissingSection(index))?;
    if r.position() == expected {
        Ok(())
    } else {
        Err(FormatError::invalid(
            "section boundary",
            format!(
                "entry {index} starts at {expected:#x}, data ended at {:#x}",
                r.position()
            ),
        ))
    }
}
