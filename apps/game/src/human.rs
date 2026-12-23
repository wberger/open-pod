// SPDX-License-Identifier: GPL-3.0-or-later
//! A human player's part of a race (racers `0..humans` are the humans): its controls, race and
//! what the display and the HUD show of it. Its car is the session's car of the same index; its
//! camera is a [`crate::viewer::Viewer`]'s.

use open_pod_hud::GapRequests;
use open_pod_mesh::CarPose;
use open_pod_physics::{
    AiDriver, AnalogControls, Car, CollisionWorld, Input, InputLatch, Race, RaceMessage, WHEELS,
};

use crate::session::car_pose;
use crate::trails::CachedTrails;

/// The name of a human until the race is given one.
const HUMAN_NAME: &str = "Player";

/// A human's controls this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Driving {
    /// Held driving controls.
    pub(crate) held: Input,
    /// Gear keys pressed this frame.
    pub(crate) presses: Input,
    /// Steering and pedals by amount.
    pub(crate) analog: AnalogControls,
}

impl Driving {
    /// These flags held, nothing by amount.
    #[cfg(test)]
    pub(crate) const fn held(held: Input) -> Self {
        Self {
            held,
            presses: Input::NONE,
            analog: AnalogControls::DIGITAL,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Human {
    /// The ranking's, the results' and the records' name.
    pub(crate) name: String,
    /// Laps and times, if the track has beacons.
    pub(crate) race: Option<Race>,
    pub(crate) latch: InputLatch,
    /// Rolling angles, which the physics does not keep.
    pub(crate) roll: [f32; WHEELS],
    /// The last two ticks, what the display blends between.
    pub(crate) pose: (CarPose, CarPose),
    /// The trails as of the older of those ticks: the newest would show ahead of the wheels.
    pub(crate) trails: CachedTrails,
    /// What the race announced since the HUD last took it.
    pub(crate) announcements: Vec<RaceMessage>,
    /// The gap messages asked for since then: to the car ahead, to the car behind.
    pub(crate) gap_requests: GapRequests,
    /// A computer driver at the wheel: the autopilot, or after `Fin Course`.
    pub(crate) pilot: Option<AiDriver>,
}

impl Human {
    /// At the wheel of `car`.
    pub(crate) fn new(car: &Car, world: &CollisionWorld) -> Self {
        let roll = [0.0; WHEELS];
        let pose = car_pose(car, world, &roll);
        Self {
            name: HUMAN_NAME.to_owned(),
            race: None,
            latch: InputLatch::default(),
            roll,
            pose: (pose, pose),
            trails: CachedTrails::default(),
            announcements: Vec::new(),
            gap_requests: GapRequests::default(),
            pilot: None,
        }
    }

    /// This frame's controls, for the ticks to come.
    pub(crate) fn drive(&mut self, driving: Driving) {
        self.latch.poll(driving.held, driving.presses);
        self.latch.hold_analog(driving.analog);
    }
}
