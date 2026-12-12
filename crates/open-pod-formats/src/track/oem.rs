// SPDX-License-Identifier: GPL-3.0-or-later
//! OEM track files (POD 1.0), brought into the later editions' model.
//!
//! ```text
//! main section   events, macros, lap times, route … animations, beacons, speakers … surfaces
//! tail           grid, pits
//! entries 1–3    per difficulty: map, path, drivers
//! ```
//!
//! What the later files hold and OEM files lack is derived: the checkpoints from the beacons'
//! timing events, the repair zones from the pit points. There is one direction.

use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::{PbdfFile, Reader};

use super::direction::{self, Beacons, Difficulty, Direction, LapTimes};
use super::events::Phases;
use super::graph::TrackGraph;
use super::{MainSection, RepairZone, Track, competitors, expect_section_start, is_present};
use crate::{Edition, Result};

/// Offset-table entries of the difficulties, easy first.
const DIFFICULTIES: [usize; 3] = [1, 2, 3];
/// A pit point repairs a car within this Manhattan distance.
const PIT_REACH: Fixed = Fixed::from_int(10);
/// Pits have no height limit; their zones reach this far above and below the point.
const PIT_HEIGHT: Fixed = Fixed::from_int(1000);
/// Pit points are 16 bytes apart in memory, 12 in the file.
const PIT_POINT_SIZE: usize = 12;
/// The repair time is stored in tenths of a second: `raw · 0x199A` (0.1 in 16.16).
const TENTH: i32 = 0x199A;
/// The timing events that start the lap and the other sectors when crossed forwards.
const LAP_LINE: &str = "P-Chrono Tour";
const CHECKPOINT: &str = "P-Chrono Inter";
/// Events of a chain followed at most, against loops.
const LONGEST_CHAIN: usize = 256;

/// The direction's parts in the main section.
#[derive(Clone, Debug)]
pub(super) struct Head {
    pub(super) lap_times: LapTimes,
    pub(super) beacons: Option<Beacons>,
    pub(super) phases: Phases,
}

/// Reads the tail and the difficulty entries, and builds the track.
pub(super) fn assemble(
    file: &PbdfFile,
    r: &mut Reader<'_>,
    main: MainSection,
    head: Head,
) -> Result<Track> {
    let grid = if is_present(&r.pstring()?) {
        direction::parse_grid(r)?
    } else {
        Vec::new()
    };
    let (repair_zones, repair_time) = if is_present(&r.pstring()?) {
        let (zones, time) = parse_pits(r)?;
        (zones, Some(time))
    } else {
        (Vec::new(), None)
    };

    let mut difficulties = Vec::with_capacity(DIFFICULTIES.len());
    let mut competitors = Vec::with_capacity(DIFFICULTIES.len());
    for index in DIFFICULTIES {
        expect_section_start(file, r, index)?;
        difficulties.push(Difficulty::parse(r, Edition::Oem)?);
        competitors.push(competitors::parse_file(r)?);
    }

    let mut beacons = head.beacons;
    let graph = difficulties.first().and_then(|d| d.graph.as_ref());
    if let (Some(beacons), Some(graph)) = (&mut beacons, graph) {
        derive_checkpoints(beacons, &main.event_types, graph);
    }

    Ok(Track {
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
        repair_zones,
        repair_time,
        forward: Direction {
            lap_times: head.lap_times,
            beacons,
            phases: head.phases,
            grid,
            difficulties,
        },
        reverse: None,
        competitors,
    })
}

/// Pits (`.pit`): `int32 n; vec3 points[n]; int32 tenths`. Each point becomes a zone as wide as
/// its reach, without height limit.
fn parse_pits(r: &mut Reader<'_>) -> Result<(Vec<RepairZone>, Fixed)> {
    let n = r.count(PIT_POINT_SIZE)?;
    let zones = (0..n)
        .map(|_| Ok(pit_zone(r.vec3()?)))
        .collect::<Result<Vec<_>>>()?;
    let time = Fixed::from_raw(r.i32()?.wrapping_mul(TENTH));
    Ok((zones, time))
}

/// The zone of a pit point: the square around its reach, corners anticlockwise.
fn pit_zone(point: FixedVec3) -> RepairZone {
    let corner = |dx: Fixed, dy: Fixed| FixedVec3::new(point.x + dx, point.y + dy, point.z);
    let reach = PIT_REACH;
    RepairZone {
        corners: [
            corner(-reach, -reach),
            corner(reach, -reach),
            corner(reach, reach),
            corner(-reach, reach),
        ],
        origin: FixedVec3::new(point.x, point.y, point.z - PIT_HEIGHT),
        height: PIT_HEIGHT + PIT_HEIGHT,
        size: reach,
    }
}

/// The checkpoints the later files list: the beacon whose events start the lap, then those
/// that start the other sectors, in lap order. The graph's distances count down to the line,
/// so lap order is falling distance from the lap line's.
///
/// ```text
/// distance   0 │ 1000      700      400      100
///  ────────────┼──────────────┼────────┼──────▶ driving
///        lap line          sector 1  sector 2
/// ```
fn derive_checkpoints(beacons: &mut Beacons, event_types: &[String], graph: &TrackGraph) {
    let starts = |index: usize, name: &str| {
        let beacon = &beacons.beacons[index];
        [beacon.event_forward, beacon.event_backward]
            .into_iter()
            .any(|first| chain_has(beacons, event_types, first, name))
    };
    let count = beacons.beacons.len();
    let Some(line) = (0..count).find(|&b| starts(b, LAP_LINE)) else {
        return;
    };
    let mut others: Vec<_> = (0..count).filter(|&b| starts(b, CHECKPOINT)).collect();

    let distance = |b: usize| {
        let at = distance_at(graph, centre(&beacons.beacons[b].corners));
        i64::from(at.raw())
    };
    // One lap: just past the farthest node.
    let lap = graph
        .nodes
        .iter()
        .map(|node| i64::from(node.distance.raw()) + 1)
        .max()
        .unwrap_or(1);
    let from_line = |b: usize| (distance(line) - distance(b)).rem_euclid(lap);
    others.sort_by_key(|&b| from_line(b));

    let starts: Vec<_> = std::iter::once(line).chain(others).collect();
    beacons.sector_lines = starts
        .iter()
        .map(|&b| {
            let corners = beacons.beacons[b].corners;
            [corners[0], corners[1]]
        })
        .collect();
    beacons.sector_starts = starts;
}

/// Whether the event chain from `first` holds an event of type `name`.
fn chain_has(beacons: &Beacons, event_types: &[String], first: Option<usize>, name: &str) -> bool {
    let mut next = first;
    for _ in 0..LONGEST_CHAIN {
        let Some(event) = next.and_then(|e| beacons.events.get(e)) else {
            return false;
        };
        if event_types.get(event.kind).is_some_and(|kind| kind == name) {
            return true;
        }
        next = event.next;
    }
    false
}

fn centre(corners: &[FixedVec3; 4]) -> FixedVec3 {
    let sum = |axis: fn(&FixedVec3) -> Fixed| {
        Fixed::from_raw(
            (corners
                .iter()
                .map(|c| i64::from(axis(c).raw()))
                .sum::<i64>()
                / 4) as i32,
        )
    };
    FixedVec3::new(sum(|c| c.x), sum(|c| c.y), sum(|c| c.z))
}

/// The distance of the graph node nearest a point.
fn distance_at(graph: &TrackGraph, point: FixedVec3) -> Fixed {
    let squared = |p: FixedVec3| {
        let d = |a: Fixed, b: Fixed| (i64::from(a.raw()) - i64::from(b.raw())).pow(2);
        d(p.x, point.x) + d(p.y, point.y) + d(p.z, point.z)
    };
    graph
        .nodes
        .iter()
        .min_by_key(|node| squared(node.position))
        .map_or(Fixed::ZERO, |node| node.distance)
}

#[cfg(test)]
mod tests {
    use super::super::direction::{Beacon, TrackEvent};
    use super::super::graph::GraphNode;
    use super::*;

    fn at(x: i32) -> FixedVec3 {
        FixedVec3::new(Fixed::from_int(x), Fixed::ZERO, Fixed::ZERO)
    }

    /// Beacons at x = 0, 10, 20, 30, the lap line at 20, a graph node on each.
    #[test]
    fn checkpoints_follow_the_lap_from_the_line() {
        let types = ["Troncon", LAP_LINE, CHECKPOINT].map(String::from);
        let event = |kind| TrackEvent {
            kind,
            param: 0,
            next: None,
        };
        // Beacon 1 runs a section event, then the checkpoint event.
        let events = vec![
            event(1),
            event(2),
            event(2),
            TrackEvent {
                next: Some(2),
                ..event(0)
            },
        ];
        let beacon = |x, first| Beacon {
            corners: [at(x); 4],
            normal: at(1),
            event_forward: first,
            event_backward: None,
        };
        let mut beacons = Beacons {
            beacons: vec![
                beacon(0, Some(1)),
                beacon(10, Some(3)),
                beacon(20, Some(0)),
                beacon(30, None),
            ],
            events,
            sector_starts: Vec::new(),
            sector_lines: Vec::new(),
        };
        let node = |x, distance| GraphNode {
            position: at(x),
            distance: Fixed::from_int(distance),
            neighbour: None,
            outgoing: Vec::new(),
            incoming: Vec::new(),
        };
        let graph = TrackGraph {
            nodes: vec![node(0, 200), node(10, 100), node(20, 0), node(30, 300)],
            ..TrackGraph::default()
        };

        derive_checkpoints(&mut beacons, &types, &graph);
        // Past the line (0) the distance wraps to the top: 200 (beacon 0) comes before 100.
        assert_eq!(beacons.sector_starts, [2, 0, 1]);
        assert_eq!(beacons.sector_lines[0], [at(20), at(20)]);
    }

    #[test]
    fn a_pit_zone_holds_its_reach() {
        let zone = pit_zone(at(50));
        assert_eq!(zone.size, PIT_REACH);
        assert!(zone.origin.z < Fixed::ZERO && zone.origin.z + zone.height > Fixed::ZERO);
        // Anticlockwise: every corner turns left from the edge before.
        for k in 0..4 {
            let [from, corner, to] = [0, 1, 2].map(|i| zone.corners[(k + i) % 4]);
            let (before, after) = (corner - from, to - corner);
            let raw = |v: Fixed| i64::from(v.raw());
            assert!(raw(before.x) * raw(after.y) - raw(before.y) * raw(after.x) > 0);
        }
    }
}
