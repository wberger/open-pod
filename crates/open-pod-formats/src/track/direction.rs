// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

use super::graph::TrackGraph;

use super::events::{Phases, parse_event_list};
use super::is_present;
use crate::{Edition, FormatError, Result};

/// Reference times of a direction (`.tim`, 0x38 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LapTimes {
    /// Best possible lap, if the track has lap times.
    pub lap_min: Option<Fixed>,
    /// Average lap.
    pub lap_avg: Option<Fixed>,
    /// Each sector's average time, if the track has part times. The missing Time Attack records are
    /// made from these and the average lap.
    pub part_avg: Option<[Fixed; PARTS]>,
}

/// Sectors the reference times keep.
const PARTS: usize = 5;

impl LapTimes {
    pub(super) fn parse(r: &mut Reader<'_>) -> Result<Self> {
        let has_lap = r.i32()? != 0;
        let lap_min = r.fixed()?;
        let lap_avg = r.fixed()?;
        let has_parts = r.i32()? != 0;
        // fix partMin[5], unused.
        r.skip(PARTS * 4)?;
        let mut part_avg = [Fixed::ZERO; PARTS];
        for part in &mut part_avg {
            *part = r.fixed()?;
        }
        Ok(Self {
            lap_min: has_lap.then_some(lap_min),
            lap_avg: has_lap.then_some(lap_avg),
            part_avg: has_parts.then_some(part_avg),
        })
    }
}

/// A beacon: a quad that runs an event chain when a car crosses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beacon {
    /// Corners of the quad.
    pub corners: [FixedVec3; 4],
    /// Plane normal (the forward crossing direction).
    pub normal: FixedVec3,
    /// First event of the chain run when crossing forward.
    pub event_forward: Option<usize>,
    /// First event of the chain run when crossing backward.
    pub event_backward: Option<usize>,
}

/// A node of an event chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackEvent {
    /// Index into [`crate::track::Track::event_types`].
    pub kind: usize,
    /// Index of its parameters.
    pub param: i32,
    /// The next event of the chain.
    pub next: Option<usize>,
}

/// The beacon file (`.bal`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beacons {
    /// All beacons.
    pub beacons: Vec<Beacon>,
    /// The events their chains run through.
    pub events: Vec<TrackEvent>,
    /// Per lap sector, the index of the beacon that starts it.
    pub sector_starts: Vec<usize>,
    /// Per lap sector, the line the track map draws across it (`mapFrom`, `mapTo`).
    pub sector_lines: Vec<[FixedVec3; 2]>,
}

impl Beacons {
    fn parse(r: &mut Reader<'_>, edition: Edition) -> Result<Self> {
        let events = parse_event_list(r)?;
        let n = r.count(5 * 12 + 8)?;
        let beacons = (0..n)
            .map(|_| {
                let corners = [r.vec3()?, r.vec3()?, r.vec3()?, r.vec3()?];
                let normal = r.vec3()?;
                let event_forward = usize::try_from(r.i32()?).ok();
                let event_backward = usize::try_from(r.i32()?).ok();
                Ok(Beacon {
                    corners,
                    normal,
                    event_forward,
                    event_backward,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        // OEM files list no checkpoints: the track derives them.
        let m = match edition {
            Edition::Oem => 0,
            Edition::Retail => r.count(32)?,
        };
        let (sector_starts, sector_lines) = (0..m)
            .map(|_| {
                let raw = r.i32()?;
                // int16 positive; int16 distToNext
                r.skip(4)?;
                let line = [r.vec3()?, r.vec3()?];
                let beacon = usize::try_from(raw)
                    .ok()
                    .filter(|&b| b < beacons.len())
                    .ok_or_else(|| FormatError::invalid("sector beacon", raw))?;
                Ok((beacon, line))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .unzip();
        Ok(Self {
            beacons,
            events,
            sector_starts,
            sector_lines,
        })
    }
}

/// A starting-grid slot (`.gri`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSlot {
    /// Position of the car.
    pub position: FixedVec3,
    /// Forward direction of the car.
    pub forward: FixedVec3,
}

/// One AI driving line ("trail") of a track section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trail {
    /// Skill level the line is meant for.
    pub level: i32,
    /// First position in [`DrivingLines::positions`].
    pub start: usize,
    /// Number of positions.
    pub count: usize,
    /// Constraint word (type, graph, shortcut, disabled, duration, parameter).
    pub constraint: u32,
}

/// AI driving lines of one difficulty (`.rso`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrivingLines {
    /// All line points.
    pub positions: Vec<FixedVec3>,
    /// Per track section, its alternative lines.
    pub sections: Vec<Vec<Trail>>,
    /// `(beacon, constraint)`: the constraint of the first "Contrainte" event of the beacon's
    /// forward chain.
    pub constraints: Vec<(i32, u32)>,
}

impl DrivingLines {
    fn parse(r: &mut Reader<'_>, edition: Edition) -> Result<Self> {
        if edition == Edition::Oem {
            // int32 passCount; int32 passes[passCount]: not used.
            let passes = r.count(4)?;
            r.skip(passes * 4)?;
        }
        let n = r.count(12)?;
        let positions = (0..n).map(|_| r.vec3()).collect::<Result<Vec<_>, _>>()?;
        let sections = r.count(4)?;
        let sections = (0..sections)
            .map(|_| {
                let trails = r.count(16)?;
                (0..trails)
                    .map(|_| parse_trail(r, positions.len()))
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        let mut constraints = Vec::new();
        if r.pstring()? == "PLANS CONTRAINTES" {
            // {int32 beacon, guide, constraint}; the guide is not read.
            let n = r.count(12)?;
            for _ in 0..n {
                let beacon = r.i32()?;
                let _guide = r.i32()?;
                constraints.push((beacon, r.u32()?));
            }
        }
        Ok(Self {
            positions,
            sections,
            constraints,
        })
    }

    /// The points of one trail.
    pub fn points(&self, trail: &Trail) -> &[FixedVec3] {
        &self.positions[trail.start..trail.start + trail.count]
    }
}

fn parse_trail(r: &mut Reader<'_>, positions: usize) -> Result<Trail> {
    let level = r.i32()?;
    let count = r.i32()?;
    let start = r.i32()?;
    let constraint = r.u32()?;
    let range = usize::try_from(start)
        .ok()
        .zip(usize::try_from(count).ok())
        .filter(|&(s, c)| s.checked_add(c).is_some_and(|end| end <= positions));
    let (start, count) =
        range.ok_or_else(|| FormatError::invalid("trail range", format!("{start}+{count}")))?;
    Ok(Trail {
        level,
        start,
        count,
        constraint,
    })
}

/// One difficulty level of a direction: its AI driving lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difficulty {
    /// Level name (`EASY`, `MEDIUM`, `HARD`).
    pub name: String,
    /// The driving lines, if the level has a map file.
    pub driving_lines: Option<DrivingLines>,
    /// The track graph, if the level has a path file.
    pub graph: Option<TrackGraph>,
}

impl Difficulty {
    pub(super) fn parse(r: &mut Reader<'_>, edition: Edition) -> Result<Self> {
        let name = r.pstring()?;
        let driving_lines = if is_present(&r.pstring()?) {
            Some(DrivingLines::parse(r, edition)?)
        } else {
            None
        };
        let graph = if is_present(&r.pstring()?) {
            Some(TrackGraph::parse(r, edition)?)
        } else {
            None
        };
        Ok(Self {
            name,
            driving_lines,
            graph,
        })
    }
}

/// Everything that depends on the driving direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Direction {
    /// Reference lap times.
    pub lap_times: LapTimes,
    /// Beacons and lap sectors, if the direction has a beacon file.
    pub beacons: Option<Beacons>,
    /// Named chains, such as the one run at the start of a race, with the beacon file.
    pub phases: Phases,
    /// Starting grid, in slot order.
    pub grid: Vec<GridSlot>,
    /// Difficulty levels, easiest first.
    pub difficulties: Vec<Difficulty>,
}

impl Direction {
    /// Parses a direction block followed by its inline EASY difficulty block.
    pub(super) fn parse(r: &mut Reader<'_>) -> Result<Self> {
        let lap_times = LapTimes::parse(r)?;
        let (beacons, phases) = parse_beacons(r, Edition::Retail)?;
        let grid = parse_grid(r)?;
        let easy = Difficulty::parse(r, Edition::Retail)?;
        Ok(Self {
            lap_times,
            beacons,
            phases,
            grid,
            difficulties: vec![easy],
        })
    }
}

/// The beacons (`.bal`) and phases (`.pha`) after their file name; none when absent.
pub(super) fn parse_beacons(
    r: &mut Reader<'_>,
    edition: Edition,
) -> Result<(Option<Beacons>, Phases)> {
    if is_present(&r.pstring()?) {
        let beacons = Beacons::parse(r, edition)?;
        Ok((Some(beacons), Phases::parse(r)?))
    } else {
        Ok((None, Phases::default()))
    }
}

/// The starting grid (`.gri`): `int32 n; {vec3 position, forward, axis}[n]`.
pub(super) fn parse_grid(r: &mut Reader<'_>) -> Result<Vec<GridSlot>> {
    let n = r.count(36)?;
    (0..n)
        .map(|_| {
            let position = r.vec3()?;
            let forward = r.vec3()?;
            // The second axis is zero in every shipped file.
            r.vec3()?;
            Ok(GridSlot { position, forward })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::Writer;

    use super::*;

    fn v(x: f32) -> FixedVec3 {
        FixedVec3::new(Fixed::from_f32(x), Fixed::ZERO, Fixed::ZERO)
    }

    /// EASY difficulty with two driving lines in one section and no track graph.
    fn write_difficulty(w: &mut Writer, lines: &[(i32, i32)]) {
        w.pstring("EASY").pstring("easy.rso").i32(3);
        for x in [1.0, 2.0, 3.0] {
            w.vec3(v(x));
        }
        w.i32(1).i32(lines.len() as i32);
        for &(start, count) in lines {
            w.i32(1).i32(count).i32(start).u32(0);
        }
        w.pstring("NEANT").pstring("NEANT");
    }

    fn write_direction(w: &mut Writer, lines: &[(i32, i32)]) {
        // .tim: hasLap, lapMin, lapAvg, hasPart, partMin[5], partAvg[5]
        w.i32(1)
            .fixed(Fixed::from_f32(30.0))
            .fixed(Fixed::from_f32(40.0));
        w.bytes(&[0; 44]);
        // .bal with one beacon and one lap sector, then an empty .pha
        w.pstring("track.bal").i32(0).i32(1);
        for x in [0.0, 1.0, 2.0, 3.0, 4.0] {
            w.vec3(v(x));
        }
        w.i32(0).i32(0).i32(1).i32(0).bytes(&[0; 28]);
        w.i32(0).i32(0);
        // .gri with two slots
        w.u32(2);
        for x in [10.0, 20.0] {
            w.vec3(v(x)).vec3(v(1.0)).vec3(FixedVec3::ZERO);
        }
        write_difficulty(w, lines);
    }

    #[test]
    fn parses_a_direction_block() {
        let mut w = Writer::new();
        write_direction(&mut w, &[(0, 2), (1, 2)]);
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        let d = Direction::parse(&mut r).unwrap();
        assert_eq!(r.remaining(), 0);
        assert_eq!(d.lap_times.lap_min, Some(Fixed::from_f32(30.0)));
        let beacons = d.beacons.unwrap();
        assert_eq!(beacons.beacons[0].normal, v(4.0));
        assert_eq!(beacons.sector_starts, [0]);
        assert_eq!(d.grid[1].position, v(20.0));
        let lines = d.difficulties[0].driving_lines.as_ref().unwrap();
        let trail = &lines.sections[0][1];
        assert_eq!(lines.points(trail), [v(2.0), v(3.0)]);
    }

    #[test]
    fn rejects_trails_outside_the_point_list() {
        let mut w = Writer::new();
        write_direction(&mut w, &[(2, 2)]);
        let bytes = w.into_bytes();
        let err = Direction::parse(&mut Reader::new(&bytes)).unwrap_err();
        assert!(matches!(
            err,
            FormatError::Invalid {
                what: "trail range",
                ..
            }
        ));
    }
}
