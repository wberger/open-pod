// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::track::{Beacon, Track};
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{CHASSIS, Car};

/// Only beacons this close by X + Y are looked at.
const NEAR: Fixed = Fixed::from_int(100);
/// Tolerance of the crossing's X and Y against the quad, raw.
const QUAD_MARGIN: i32 = 0x20;

/// What crossing a beacon does to the tunnel state: `Tunnel Entree`, `Tunnel Sortie`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelEvent {
    /// `Tunnel Entree`.
    Enter,
    /// `Tunnel Sortie`.
    Leave,
}

/// Which way a beacon was crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CrossingDirection {
    /// Along its normal: its forward chain runs.
    Forward = 0,
    /// Against it: its backward chain runs.
    Backward = 1,
}

/// A beacon the car crossed in a tick: what runs its event chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeaconCrossing {
    /// Its index in the track's beacon file.
    pub beacon: usize,
    /// Which way.
    pub direction: CrossingDirection,
}

/// A beacon with event chains; what they do is up to [`crate::Script`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptedBeacon {
    /// Its index in the track's beacon file.
    pub index: usize,
    /// Corners of the quad.
    pub corners: [FixedVec3; 4],
    /// Plane normal.
    pub normal: FixedVec3,
    /// Its chains: a crossing without one does nothing.
    pub chains: Chains,
}

/// A beacon's chains: one per crossing direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chains {
    /// Run when crossed forward.
    pub forward: Option<usize>,
    /// Run when crossed backward.
    pub backward: Option<usize>,
}

impl Chains {
    /// A beacon's, as the track file names them.
    #[must_use]
    pub fn of_beacon(beacon: &Beacon) -> Self {
        Self {
            forward: beacon.event_forward,
            backward: beacon.event_backward,
        }
    }

    /// The chain a crossing this way runs.
    #[must_use]
    pub fn of(self, direction: CrossingDirection) -> Option<usize> {
        match direction {
            CrossingDirection::Forward => self.forward,
            CrossingDirection::Backward => self.backward,
        }
    }
}

/// The beacons of the forward direction that have event chains.
#[must_use]
pub(crate) fn scripted_beacons(track: &Track) -> Vec<ScriptedBeacon> {
    let Some(file) = &track.forward.beacons else {
        return Vec::new();
    };
    let scripted = |(index, beacon): (usize, &Beacon)| {
        let chains = Chains::of_beacon(beacon);
        (chains.forward.is_some() || chains.backward.is_some()).then_some(ScriptedBeacon {
            index,
            corners: beacon.corners,
            normal: beacon.normal,
            chains,
        })
    };
    file.beacons
        .iter()
        .enumerate()
        .filter_map(scripted)
        .collect()
}

/// Whether a coordinate of the crossing lies between two of the quad's. An edge nearly constant in
/// this axis does not limit it.
fn within(value: Fixed, first: Fixed, second: Fixed) -> bool {
    let (value, first, second) = (value.raw(), first.raw(), second.raw());
    let span = second.wrapping_sub(first);
    if span > QUAD_MARGIN {
        value >= first - QUAD_MARGIN && value <= second + QUAD_MARGIN
    } else if span < -QUAD_MARGIN {
        value >= second - QUAD_MARGIN && value <= first + QUAD_MARGIN
    } else {
        true
    }
}

impl ScriptedBeacon {
    fn near(&self, point: FixedVec3) -> bool {
        let manhattan = |corner: FixedVec3| (corner.x - point.x).abs() + (corner.y - point.y).abs();
        manhattan(self.corners[0]) < NEAR || manhattan(self.corners[1]) <= NEAR
    }

    /// Whether and which way the step from `from` to `to` crosses it.
    fn crossed(&self, from: FixedVec3, to: FixedVec3) -> Option<CrossingDirection> {
        let origin = self.corners[0];
        let before = (origin - from).dot(self.normal);
        let after = (origin - to).dot(self.normal);
        let direction = if before >= Fixed::ZERO && after < Fixed::ZERO {
            CrossingDirection::Forward
        } else if before < Fixed::ZERO && after > Fixed::ZERO {
            CrossingDirection::Backward
        } else {
            return None;
        };

        let share = before.div_or_zero(before - after);
        let at = |start: Fixed, end: Fixed| (end - start) * share + start;
        let [first, second, third, _] = self.corners;
        let z = at(from.z, to.z);
        let inside = within(at(from.x, to.x), first.x, second.x)
            && within(at(from.y, to.y), first.y, second.y)
            && z >= first.z
            && z <= third.z;
        inside.then_some(direction)
    }
}

impl Car {
    /// Forgets the crossings and their effects: a new tick's begin.
    pub fn clear_crossings(&mut self) {
        self.crossings.clear();
        self.effects.clear();
        self.scripted = 0;
    }

    /// Notes the beacons the chassis crossed. A tick can cross twice: in its own step, and when a
    /// respawn puts the car back.
    pub(crate) fn cross_beacons(&mut self, world: &crate::CollisionWorld, from: FixedVec3) {
        let to = self.parts[CHASSIS].pos;
        for beacon in world.beacons.iter().filter(|b| b.near(from)) {
            let Some(direction) = beacon.crossed(from, to) else {
                continue;
            };
            if beacon.chains.of(direction).is_none() {
                continue;
            }
            self.crossings.push(BeaconCrossing {
                beacon: beacon.index,
                direction,
            });
        }
    }
}
