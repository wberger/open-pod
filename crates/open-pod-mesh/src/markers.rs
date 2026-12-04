// SPDX-License-Identifier: GPL-3.0-or-later
use glam::Vec3;
use open_pod_formats::track::{Direction, GridSlot, Track};
use open_pod_math::FixedVec3;

use crate::{Rgba, coords};

/// Which race data a [`MarkerSet`] shows, for toggling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkerKind {
    /// Starting-grid slots.
    Grid,
    /// Beacons; the ones that start a lap sector in their own colour.
    Beacons,
    /// AI driving lines of the selected difficulty.
    DrivingLines,
    /// Repair zones.
    RepairZones,
}

/// Line segments of one kind and colour, in world space.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkerSet {
    /// What the lines show.
    pub kind: MarkerKind,
    /// Line colour.
    pub color: Rgba,
    /// The segments.
    pub segments: Vec<[Vec3; 2]>,
}

/// Where a car starts: the camera's home.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartPose {
    /// Car position.
    pub position: Vec3,
    /// Horizontal forward direction, unit length.
    pub forward: Vec3,
}

/// The race data of one direction and difficulty as line markers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackMarkers {
    /// The marker sets.
    pub sets: Vec<MarkerSet>,
    /// The first grid slot, if any.
    pub start: Option<StartPose>,
}

const GRID_COLOR: Rgba = [255, 220, 0, 255];
const BEACON_COLOR: Rgba = [0, 200, 255, 255];
const SECTOR_START_COLOR: Rgba = [255, 60, 255, 255];
const REPAIR_COLOR: Rgba = [60, 255, 90, 255];
/// Driving lines by trail index within a section, so alternatives are told apart.
const LINE_COLORS: [Rgba; 4] = [
    [255, 120, 40, 255],
    [255, 255, 255, 255],
    [140, 140, 255, 255],
    [255, 80, 80, 255],
];
/// Outline of a grid slot, in metres (about a car's footprint).
const SLOT_LENGTH: f32 = 4.4;
const SLOT_WIDTH: f32 = 2.0;
/// Markers float this far above their stored height so they are not hidden in the road.
const LIFT: f32 = 0.15;

impl TrackMarkers {
    /// Markers of `direction`, with the driving lines of difficulty `difficulty` (clamped to
    /// the available levels).
    pub fn new(track: &Track, direction: &Direction, difficulty: usize) -> Self {
        let mut sets = vec![grid(&direction.grid)];
        if let Some(beacons) = &direction.beacons {
            let outline =
                |b: &open_pod_formats::track::Beacon| loop_segments(&b.corners.map(point));
            let (starts, others): (Vec<_>, Vec<_>) = beacons
                .beacons
                .iter()
                .enumerate()
                .partition(|(i, _)| beacons.sector_starts.contains(i));
            sets.push(MarkerSet {
                kind: MarkerKind::Beacons,
                color: BEACON_COLOR,
                segments: others.into_iter().flat_map(|(_, b)| outline(b)).collect(),
            });
            sets.push(MarkerSet {
                kind: MarkerKind::Beacons,
                color: SECTOR_START_COLOR,
                segments: starts.into_iter().flat_map(|(_, b)| outline(b)).collect(),
            });
        }
        let level = difficulty.min(direction.difficulties.len().saturating_sub(1));
        if let Some(lines) = direction
            .difficulties
            .get(level)
            .and_then(|d| d.driving_lines.as_ref())
        {
            for (k, color) in LINE_COLORS.iter().enumerate() {
                let segments = lines
                    .sections
                    .iter()
                    .filter_map(|trails| trails.get(k))
                    .flat_map(|trail| {
                        let points: Vec<Vec3> =
                            lines.points(trail).iter().map(|&p| point(p)).collect();
                        points.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>()
                    })
                    .collect();
                sets.push(MarkerSet {
                    kind: MarkerKind::DrivingLines,
                    color: *color,
                    segments,
                });
            }
        }
        sets.push(MarkerSet {
            kind: MarkerKind::RepairZones,
            color: REPAIR_COLOR,
            segments: track
                .repair_zones
                .iter()
                .flat_map(|z| loop_segments(&z.corners.map(point)))
                .collect(),
        });
        sets.retain(|s| !s.segments.is_empty());
        Self {
            sets,
            start: direction.grid.first().map(start_pose),
        }
    }
}

/// A POD point in renderer space, lifted slightly.
fn point(p: FixedVec3) -> Vec3 {
    coords::to_render(p) + Vec3::Y * LIFT
}

/// The closed outline through `corners`.
fn loop_segments(corners: &[Vec3]) -> Vec<[Vec3; 2]> {
    (0..corners.len())
        .map(|i| [corners[i], corners[(i + 1) % corners.len()]])
        .collect()
}

fn start_pose(slot: &GridSlot) -> StartPose {
    let forward = coords::to_render(slot.forward);
    let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::X);
    StartPose {
        position: point(slot.position),
        forward: flat,
    }
}

/// Each slot as a car-sized rectangle with an arrow towards the front.
fn grid(slots: &[GridSlot]) -> MarkerSet {
    let mut segments = Vec::new();
    for slot in slots {
        let StartPose { position, forward } = start_pose(slot);
        let side = forward.cross(Vec3::Y) * (SLOT_WIDTH / 2.0);
        let front = forward * (SLOT_LENGTH / 2.0);
        let corners = [
            position + front + side,
            position + front - side,
            position - front - side,
            position - front + side,
        ];
        segments.extend(loop_segments(&corners));
        let tip = position + front;
        segments.push([position, tip]);
        segments.push([tip, tip - forward * 0.8 + side * 0.4]);
        segments.push([tip, tip - forward * 0.8 - side * 0.4]);
    }
    MarkerSet {
        kind: MarkerKind::Grid,
        color: GRID_COLOR,
        segments,
    }
}

#[cfg(test)]
mod tests {
    use open_pod_math::Fixed;

    use super::*;

    fn f(x: f32, y: f32, z: f32) -> FixedVec3 {
        FixedVec3::new(Fixed::from_f32(x), Fixed::from_f32(y), Fixed::from_f32(z))
    }

    #[test]
    fn grid_slot_is_a_rectangle_with_an_arrow() {
        let slot = GridSlot {
            position: f(10.0, 0.0, 1.0),
            forward: f(0.0, 1.0, 0.0),
        };
        let set = grid(&[slot]);
        assert_eq!(set.segments.len(), 7);
        let pose = start_pose(&slot);
        // POD +Y (left) is renderer −Z.
        assert!(pose.forward.abs_diff_eq(Vec3::NEG_Z, 1e-6));
        assert!(
            pose.position
                .abs_diff_eq(Vec3::new(10.0, 1.0 + LIFT, 0.0), 1e-6)
        );
    }

    #[test]
    fn outlines_are_closed() {
        let corners = [Vec3::ZERO, Vec3::X, Vec3::ONE, Vec3::Z];
        let segs = loop_segments(&corners);
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[3], [Vec3::Z, Vec3::ZERO]);
    }
}
