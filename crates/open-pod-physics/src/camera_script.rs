// SPDX-License-Identifier: GPL-3.0-or-later
//! The track's camera events: beacons that bring the chase camera down under a low roof and let it
//! up again (AZTHEC, MINE).

use std::collections::HashMap;

use open_pod_formats::track::Track;
use open_pod_math::Fixed;

use crate::beacons::{BeaconCrossing, CrossingDirection};

/// The event types, by their names in the tracks.
const CEILING: &str = "Camera Plafond";
const FREE: &str = "Camera Libre";
/// A chain longer than this loops.
const LONGEST_CHAIN: usize = 256;

/// What a crossing does to the camera of the car that crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraEvent {
    /// `Camera Plafond`: the height may not exceed this.
    Ceiling(Fixed),
    /// `Camera Libre`: the limit goes, the kept height and distance return.
    Free,
}

/// The camera events of the forward direction's beacon chains, in chain order. Conditions are
/// not evaluated: no shipped camera event sits behind one.
#[derive(Clone, Debug, Default)]
pub struct CameraScript {
    beacons: HashMap<(usize, CrossingDirection), Vec<CameraEvent>>,
}

impl CameraScript {
    /// Reads the script from the track's beacon file.
    #[must_use]
    pub fn from_track(track: &Track) -> Self {
        let mut beacons = HashMap::new();
        let Some(file) = &track.forward.beacons else {
            return Self { beacons };
        };
        let chain = |first: Option<usize>| {
            let mut events = Vec::new();
            let mut at = first;
            for _ in 0..LONGEST_CHAIN {
                let Some(event) = at.and_then(|index| file.events.get(index)) else {
                    break;
                };
                match track.event_types.get(event.kind).map(String::as_str) {
                    Some(CEILING) => {
                        let limit = track
                            .event_parameters
                            .get(event.kind)
                            .and_then(|p| p.int(event.param))
                            .unwrap_or_default();
                        events.push(CameraEvent::Ceiling(Fixed::from_int(limit)));
                    }
                    Some(FREE) => events.push(CameraEvent::Free),
                    _ => {}
                }
                at = event.next;
            }
            events
        };
        for (index, beacon) in file.beacons.iter().enumerate() {
            for (direction, first) in [
                (CrossingDirection::Forward, beacon.event_forward),
                (CrossingDirection::Backward, beacon.event_backward),
            ] {
                let events = chain(first);
                if !events.is_empty() {
                    beacons.insert((index, direction), events);
                }
            }
        }
        Self { beacons }
    }

    /// What a crossing does.
    #[must_use]
    pub fn of(&self, crossing: BeaconCrossing) -> &[CameraEvent] {
        self.beacons
            .get(&(crossing.beacon, crossing.direction))
            .map_or(&[], Vec::as_slice)
    }
}
