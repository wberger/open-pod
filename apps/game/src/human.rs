// SPDX-License-Identifier: GPL-3.0-or-later
//! A human player's part of a race (racers `0..humans` are the humans): its camera, controls, race
//! and what the display and the HUD show of it. Its car is the session's car of the same index.

use open_pod_hud::GapRequests;
use open_pod_math::FixedVec3;
use open_pod_mesh::CarPose;
use open_pod_physics::{
    AiDriver, AnalogControls, Camera, Car, CollisionWorld, InputLatch, Race, RaceMessage,
    SkidMarks, TyreSmoke, WHEELS,
};

use crate::session::{SETTLE_DT, SETTLE_STEPS, View, camera_view, car_pose, pose_view};

/// The name of a human until the race is given one.
const HUMAN_NAME: &str = "Player";

/// A human's controls this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Driving {
    /// Held driving controls, input flags.
    pub(crate) held: u32,
    /// Gear keys pressed this frame, input flags.
    pub(crate) presses: u32,
    /// Steering and pedals by amount.
    pub(crate) analog: AnalogControls,
}

impl Driving {
    /// These flags held, nothing by amount.
    #[cfg(test)]
    pub(crate) const fn held(held: u32) -> Self {
        Self {
            held,
            presses: 0,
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
    pub(crate) camera: Camera,
    /// The racer the view watches: their own, or another (Ctrl+E, Ctrl+R).
    pub(crate) watched: usize,
    pub(crate) latch: InputLatch,
    /// Rolling angles, which the physics does not keep.
    pub(crate) roll: [f32; WHEELS],
    /// The last two ticks, what the display blends between.
    pub(crate) pose: (CarPose, CarPose),
    pub(crate) view: (View, View),
    /// `RETRO`'s mirror over the same ticks.
    pub(crate) rear: (View, View),
    /// The marks as of the older of those ticks: the newest would show ahead of the wheels.
    pub(crate) shown_marks: Vec<[[f32; 3]; 4]>,
    /// The smoke as of that tick, corners with their alpha.
    pub(crate) shown_smoke: Vec<[([f32; 3], u8); 4]>,
    /// What the race announced since the HUD last took it.
    pub(crate) announcements: Vec<RaceMessage>,
    /// The gap messages asked for since then: to the car ahead, to the car behind.
    pub(crate) gap_requests: GapRequests,
    /// A computer driver at the wheel: the autopilot, or after `Fin Course`.
    pub(crate) pilot: Option<AiDriver>,
}

impl Human {
    /// At the wheel of `car`, the camera settled behind it as the race start does.
    pub(crate) fn new(racer: usize, car: &Car, world: &CollisionWorld) -> Self {
        let mut camera = Camera::behind(car);
        camera.whole_units();
        for _ in 0..SETTLE_STEPS {
            camera.update(car, world, SETTLE_DT);
        }
        let roll = [0.0; WHEELS];
        let pose = car_pose(car, world, &roll);
        let view = camera_view(&camera);
        let rear = pose_view(&open_pod_physics::rear_pose(car));
        Self {
            name: HUMAN_NAME.to_owned(),
            race: None,
            camera,
            watched: racer,
            latch: InputLatch::default(),
            roll,
            pose: (pose, pose),
            view: (view, view),
            rear: (rear, rear),
            shown_marks: Vec::new(),
            shown_smoke: Vec::new(),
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

    /// The car's marks and smoke as of this tick, before it moves.
    pub(crate) fn keep_trails(&mut self, car: &Car) {
        self.shown_marks = car
            .skid_marks
            .iter()
            .flat_map(SkidMarks::quads)
            .map(|quad| quad.map(FixedVec3::to_f32_array))
            .collect();
        self.shown_smoke = car
            .smoke
            .iter()
            .flat_map(TyreSmoke::quads)
            .map(|quad| quad.map(|(position, alpha)| (position.to_f32_array(), alpha)))
            .collect();
    }
}
