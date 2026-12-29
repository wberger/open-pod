// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of the POD car physics.
//!
//! Everything is 16.16 fixed point with the game's rounding, so a run reproduces the original
//! routines bit for bit (`tests/original_trace.rs`).

mod ai;
mod animations;
mod attack_gap;
mod beacons;
mod camera;
mod camera_script;
mod car;
mod clock;
mod collide;
pub mod damage;
mod followed_trails;
mod forces;
mod gearbox;
mod ghost;
mod graph;
mod impact;
mod objects;
mod race;
pub mod repair;
mod rigid_body;
mod script;
mod setup;
mod shadow;
mod skid;
mod smoke;
mod sound;
mod steering;
mod suspension;
mod tick;
mod trail;
mod tyre;
mod walls;
mod world;

pub use ai::{AiDriver, AiShared, AiTrack, Driven, RaceView, Standing};
pub use animations::AnimationPlayer;
pub use attack_gap::{Crossed, RunTimes, ghost_gaps, practice_gap, three_laps_gap};
pub use beacons::{BeaconCrossing, Chains, CrossingDirection, ScriptedBeacon, TunnelEvent};
pub use camera::{Camera, CameraPose, rear_pose};
pub use camera_script::CameraEvent;
pub use car::{CHASSIS, Car, FaceRef, PARTS, Part, WHEELS, box_extents};
pub use clock::{FrameClock, FrameSnap, InputLatch, TICK_DT};
pub use collide::{Hull, PIECES, collide, collide_all};
pub use damage::{Collisions, Damage};
pub use followed_trails::FollowedTrails;
pub use gearbox::Shift;
pub use ghost::{FRAME_STEP, GhostError, GhostFrame, GhostRecorder, GhostReplay};
pub use graph::{Graph, GraphPosition};
pub use impact::Impact;
pub use objects::{NormalRef, Plane, Sphere, TrackObject, TrackObjects};
pub use open_pod_formats::car::Gear;
pub use open_pod_options::{
    AnalogControls, Axis, CameraMode, DamageMode, Difficulty, Gearbox, Input, RunKind, Views,
};
pub use race::{
    DEFAULT_LAPS, Gap, Progress, Race, RaceMessage, RankView, Ranking, Way, gap, gap_to_ahead,
};
pub use script::{
    Action, AnimationEvent, AnimationTarget, Controller, DriverEvent, Effect, EventList, EventRef,
    Racer, RacerKind, START_PHASE, Script, ScriptState, Scripting, Timing, TrackSound,
};
pub use setup::{NETWORK_COMPUTER_SETTINGS, Setup, computer_settings, curve_points};
pub use shadow::ShadowPlacement;
pub use skid::{RIBBON_QUADS, RIBBON_VERTICES, Ribbon, RibbonState, SkidMarks, wheel_half_widths};
pub use smoke::{PLUME_QUADS, PLUME_VERTICES, Plume, PlumeState, TyreSmoke};
pub use sound::CarSoundEvent;
pub use steering::Assist;
pub use tick::WrongWayCheck;
pub use trail::Trail;
pub use world::{CollisionWorld, Face, FaceShape, Sector};
