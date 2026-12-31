// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::car::{CarParams, GEAR_SLOTS, Gear, Transmission};
use open_pod_math::{Fixed, FixedVec3};

use crate::beacons::BeaconCrossing;
use crate::collide::Hull;
use crate::damage::{Damage, WheelBase};
use crate::gearbox::Shift;
use crate::graph::GraphPosition;
use crate::impact::Impact;
use crate::script::Effect;
use crate::skid::SkidMarks;
use crate::smoke::TyreSmoke;
use crate::sound::{CarSoundEvent, SoundState};
use crate::steering::Assist;
use crate::tick::WrongWayCheck;
use crate::{DamageMode, Gearbox};

/// The wheels: front right, rear right, front left, rear left.
pub const WHEELS: usize = open_pod_formats::car::WHEELS;
/// Index of the chassis part in [`Car::parts`].
pub const CHASSIS: usize = 4;
/// Number of parts.
pub const PARTS: usize = 5;

/// `9.81`, as the game stores it.
const GRAVITY: Fixed = Fixed::from_raw(642_908);
/// The engine speed limit, 1000 rad/s.
const MAX_RPM: Fixed = Fixed::from_int(1000);
/// Grip of the chassis part set by the reset.
const CHASSIS_GRIP: Fixed = Fixed::from_raw(40000);
/// Shift thresholds in percent of the limit, as 16.16 pairs with a divisor of 100.
const UP_PERCENT: i64 = 6_029_312;
const DOWN_PERCENT: i64 = 3_014_656;
const DOWN_NEUTRAL_PERCENT: i64 = 655_360;
const UP_NEUTRAL_PERCENT: i64 = 1_310_720;
const PERCENT_DIVISOR: i64 = 6_553_600;
/// The search counter of the first car as the executable loads it. The game never sets it: only its
/// phase matters, for which part searches the whole track when.
const SEARCH_COUNTER_START: u32 = 1_712_372_446;
/// The chassis test counter as loaded. Far above the period, it practically never reaches it, so
/// the forced test does not happen in the game.
const CHASSIS_COUNTER_START: u32 = 2_441_700_872;
/// `1/12` of the box inertia.
const INERTIA_DIVISOR: Fixed = Fixed::from_int(12);

/// A face a part stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceRef {
    /// Index of the sector.
    pub sector: usize,
    /// Index of the face in the sector.
    pub face: usize,
}

/// A wheel or the chassis point.
#[derive(Clone, Debug, Default, Hash)]
pub struct Part {
    /// World position.
    pub pos: FixedVec3,
    /// World velocity.
    pub vel: FixedVec3,
    /// Index into the terrain table.
    pub terrain: u8,
    /// Sector the part is in.
    pub sector: Option<usize>,
    /// Road normal under the part.
    pub normal: FixedVec3,
    /// The road face it touches.
    pub face: Option<FaceRef>,
    /// Strong skid.
    pub skid_hard: bool,
    /// Light skid.
    pub skid_light: bool,
    /// Touching a road face.
    pub on_ground: bool,
    /// Penetration correction factor from the file.
    pub suspension: Fixed,
    /// Mass.
    pub mass: Fixed,
    /// `−mass · g`.
    pub weight: Fixed,
    /// Attachment point; `z` is the live suspension travel.
    pub offset: FixedVec3,
    /// Contact sphere radius.
    pub radius: Fixed,
    /// Steering angle.
    pub steer: Fixed,
    /// Wheel frame, rows X, Y, Z.
    pub rot: [FixedVec3; 3],
    /// Collision impulse accumulator.
    pub impulse: FixedVec3,
    /// Rolling resistance.
    pub wheel_friction: Fixed,
    /// Longitudinal grip.
    pub grip_x: Fixed,
    /// Lateral grip.
    pub grip_y: Fixed,
    /// `mass · radius² / 2`.
    pub inertia: Fixed,
    /// Wheel speed, rad/s.
    pub spin: Fixed,
    /// Suspension velocity along the car's Z.
    pub susp_vel: Fixed,
    /// Spring constant.
    pub stiffness: Fixed,
    /// Damping constant.
    pub damping: Fixed,
    /// Travel at rest.
    pub susp_rest: Fixed,
    /// Upper travel limit.
    pub susp_max: Fixed,
    /// Lower travel limit.
    pub susp_min: Fixed,
    /// Wall penetration.
    pub col_depth: Fixed,
    /// Wall normal.
    pub col_normal: FixedVec3,
    /// Wall bounce.
    pub col_bounce: Fixed,
    /// Ticks on the ground (1…16) or in the air (−1…−16).
    pub contact_age: i32,
}

/// One car's physics state.
#[derive(Clone, Debug, Hash)]
pub struct Car {
    /// Four wheels and the chassis point.
    pub parts: [Part; PARTS],
    /// Torque per RPM/256.
    pub motor_curve: Vec<Fixed>,
    /// Commanded engine speed.
    pub rpm_cmd: Fixed,
    /// Engine speed, rad/s.
    pub rpm: Fixed,
    /// Who changes gear.
    pub gearbox: Gearbox,
    /// A pending shift.
    pub(crate) shift: Option<Shift>,
    /// The gear engaged.
    pub gear: Gear,
    /// Forward gears.
    pub gear_count: u8,
    /// Ratios by gear.
    pub ratio: [Fixed; GEAR_SLOTS],
    /// Time until a queued shift happens.
    pub shift_timer: Fixed,
    /// Automatic: down-shift speed.
    pub(crate) down_rpm: Fixed,
    /// Automatic: up-shift speed.
    pub(crate) up_rpm: Fixed,
    /// Automatic: down-shift speed around neutral.
    pub(crate) down_rpm_neutral: Fixed,
    /// Automatic: up-shift speed around neutral.
    pub(crate) up_rpm_neutral: Fixed,
    /// Largest steering angle.
    pub steer_max: Fixed,
    /// Steering rate.
    pub steer_speed: Fixed,
    /// Steering return factor.
    pub steer_recall: Fixed,
    /// Whether the counter-steer assist acted last tick.
    pub assist: Assist,
    /// Rear steering factor.
    pub(crate) rear_steer: Fixed,
    /// Chassis position.
    pub pos: FixedVec3,
    /// Orientation rows: X forward, Y left, Z up.
    pub rot: [FixedVec3; 3],
    /// Chassis velocity.
    pub vel: FixedVec3,
    /// External force, from car hits.
    pub ext_force: FixedVec3,
    /// External torque, from car hits.
    pub ext_torque: FixedVec3,
    /// Steering hold timer.
    pub steer_hold: Fixed,
    /// Respawn timer, packed as the game does.
    pub(crate) stuck_timer: i32,
    /// Times put back on the track: a view watching the car cuts behind it at each.
    pub(crate) respawn_count: u32,
    /// Angular velocity.
    pub omega: FixedVec3,
    /// Box inertia.
    pub inertia: FixedVec3,
    /// The engine speed limit.
    pub max_rpm: Fixed,
    /// Throttle rise rate.
    pub(crate) rpm_up_rate: Fixed,
    /// Throttle fall rate.
    pub(crate) rpm_down_rate: Fixed,
    /// Chassis mass.
    pub chassis_mass: Fixed,
    /// Weight of the chassis.
    pub(crate) gravity: Fixed,
    /// Gravity multiplier.
    pub gravity_factor: Fixed,
    /// Brake build-up time.
    pub brake_timer: Fixed,
    /// Aero drag.
    pub(crate) aero_x: Fixed,
    /// Aero lift.
    pub(crate) aero_z: Fixed,
    /// Front brake share.
    pub brake_balance: Fixed,
    /// Multiplier of the time step in the position integration.
    pub(crate) time_scale: Fixed,
    /// Brake build-up rate.
    pub brake_rate: Fixed,
    /// Largest brake torque.
    pub brake_max: Fixed,
    /// Driven wheels.
    pub transmission: Transmission,
    /// Counts contact searches, picks local or full.
    pub(crate) search_counter: u32,
    /// Forces the chassis road test every 17th time.
    pub(crate) chassis_test_counter: u32,
    /// Half the height of the car's box: the body hangs this far below the chassis point.
    pub(crate) half_height: Fixed,
    /// The boxes other cars hit (`Hull::of`); empty ones touch nothing.
    pub hull: Hull,
    /// The marks it leaves: only humans' cars have them.
    pub skid_marks: Option<SkidMarks>,
    /// The smoke of its wheels: likewise.
    pub smoke: Option<TyreSmoke>,
    /// Body damage and the wheels' wear.
    pub damage: Damage,
    /// The sounds of the last tick.
    pub sound_events: Vec<CarSoundEvent>,
    /// The impacts of the last tick, for rumble.
    pub impacts: Vec<Impact>,
    /// Which sounds run, and the delay of the brake squeal.
    pub(crate) sound_state: SoundState,
    /// Between `Tunnel Entree` and `Tunnel Sortie`: only local lights reach the car.
    pub in_tunnel: bool,
    /// The start countdown runs: the brake holds and the gears stay. The throttle still revs the
    /// engine.
    pub(crate) held_at_start: bool,
    /// The beacons the last tick crossed, whose event chains run now.
    pub crossings: Vec<BeaconCrossing>,
    /// What the crossings' chains do, in order, once [`crate::Scripting::run_crossings`] ran
    /// them.
    pub effects: Vec<Effect>,
    /// The crossings whose chains ran.
    pub(crate) scripted: usize,
    /// Checks of the track graph in a row driven the wrong way.
    pub wrong_way: u32,
    /// Whether the wrong-way checks run (`Wrong-Way ON/OFF`).
    pub wrong_way_check: WrongWayCheck,
    /// The last check found the car going along the track: then one agreeing
    /// direction is enough for the next.
    pub(crate) going_forward: bool,
    /// Position on the track graph, if the track has one.
    pub graph_position: Option<GraphPosition>,
    /// Where the graph position was last looked at.
    pub(crate) graph_checked_at: FixedVec3,
    /// Checks until the graph position may be found again by a search.
    pub(crate) relocation_countdown: i16,
}

/// The chassis' inertia, as a box of the full extents; the yaw's halved.
fn box_inertia(mass: Fixed, extents: FixedVec3) -> FixedVec3 {
    let ex2 = (extents.x + extents.x) * (extents.x + extents.x);
    let ey2 = (extents.y + extents.y) * (extents.y + extents.y);
    let ez2 = (extents.z + extents.z) * (extents.z + extents.z);
    let k = mass.div_or_zero(INERTIA_DIVISOR);
    FixedVec3::new(k * (ey2 + ez2), k * (ex2 + ez2), (k * (ex2 + ey2)).sar(1))
}

impl Car {
    /// Where the graph position was last looked at: it moves at each wrong-way check.
    #[must_use]
    pub fn graph_checked_at(&self) -> FixedVec3 {
        self.graph_checked_at
    }

    /// The start countdown holds the car: the brake on, the gears kept.
    pub fn hold_for_countdown(&mut self) {
        self.held_at_start = true;
    }

    /// The countdown's hold let go.
    pub fn release(&mut self) {
        self.held_at_start = false;
    }

    /// "GO!": the hold let go and the stuck timer cleared.
    pub fn go(&mut self) {
        self.release();
        self.stuck_timer = 0;
    }

    /// Whether the countdown holds the car.
    #[must_use]
    pub fn is_held(&self) -> bool {
        self.held_at_start
    }

    /// The respawn timer, packed as the game does.
    #[must_use]
    pub fn stuck_timer(&self) -> i32 {
        self.stuck_timer
    }

    /// Times put back on the track so far.
    #[must_use]
    pub fn respawn_count(&self) -> u32 {
        self.respawn_count
    }

    /// Sets who changes gear *(inferred: the racer's byte becomes the car's `gearMode`)*.
    pub fn set_gearbox(&mut self, gearbox: Gearbox) {
        self.gearbox = gearbox;
    }

    /// Turns damage on or off for a race, from the wheels as set up now.
    pub fn set_damage_mode(&mut self, mode: DamageMode) {
        self.damage = Damage {
            mode,
            base: std::array::from_fn(|w| WheelBase {
                grip_x: self.parts[w].grip_x,
                grip_y: self.parts[w].grip_y,
                friction: self.parts[w].wheel_friction,
            }),
            ..Damage::default()
        };
    }

    /// Builds and initialises a car. `extents` are the half sizes of its box.
    #[must_use]
    pub fn new(params: &CarParams, motor_curve: &[Fixed], extents: FixedVec3) -> Self {
        let mut parts: [Part; PARTS] = std::array::from_fn(|i| {
            let p = &params.parts[i];
            Part {
                suspension: p.suspension,
                mass: p.mass,
                offset: p.offset,
                radius: p.radius,
                wheel_friction: p.wheel_friction,
                grip_x: p.grip.x,
                grip_y: p.grip.y,
                stiffness: p.susp_stiffness,
                damping: p.susp_damping,
                susp_rest: p.susp_rest,
                susp_max: p.susp_max,
                susp_min: p.susp_min,
                ..Part::default()
            }
        });

        // Wheel inertia.
        for part in &mut parts {
            part.inertia = (part.mass * (part.radius * part.radius)).sar(1);
        }

        let inertia = box_inertia(params.chassis_mass, extents);

        let weight_per_mass = GRAVITY * params.gravity_factor;
        let gravity = -(params.chassis_mass.sar(8) * weight_per_mass);
        for part in &mut parts {
            part.weight = -(part.mass * weight_per_mass);
        }

        let mut car = Self {
            parts,
            motor_curve: motor_curve.to_vec(),
            rpm_cmd: Fixed::ZERO,
            rpm: Fixed::ZERO,
            gearbox: Gearbox::Automatic,
            shift: None,
            gear: Gear::Neutral,
            gear_count: params.gear_count,
            ratio: params.ratios,
            shift_timer: Fixed::ZERO,
            down_rpm: Fixed::ZERO,
            up_rpm: Fixed::ZERO,
            down_rpm_neutral: Fixed::ZERO,
            up_rpm_neutral: Fixed::ZERO,
            steer_max: params.steer_max,
            steer_speed: params.steer_speed,
            steer_recall: params.steer_recall,
            assist: Assist::Idle,
            rear_steer: Fixed::ZERO,
            pos: FixedVec3::ZERO,
            rot: identity(),
            vel: FixedVec3::ZERO,
            ext_force: FixedVec3::ZERO,
            ext_torque: FixedVec3::ZERO,
            steer_hold: Fixed::ZERO,
            stuck_timer: 0,
            respawn_count: 0,
            omega: FixedVec3::ZERO,
            inertia,
            max_rpm: MAX_RPM,
            rpm_up_rate: params.rpm_up_rate,
            rpm_down_rate: params.rpm_down_rate,
            chassis_mass: params.chassis_mass,
            gravity: gravity.sar(8),
            gravity_factor: params.gravity_factor,
            brake_timer: Fixed::ZERO,
            aero_x: params.aero_x,
            aero_z: params.aero_z,
            brake_balance: params.brake_balance,
            time_scale: params.time_scale,
            brake_rate: params.brake_rate,
            brake_max: params.brake_max,
            transmission: params.transmission,
            search_counter: SEARCH_COUNTER_START,
            chassis_test_counter: CHASSIS_COUNTER_START,
            half_height: extents.z,
            hull: Hull::default(),
            skid_marks: None,
            smoke: None,
            damage: Damage::default(),
            sound_events: Vec::new(),
            impacts: Vec::new(),
            sound_state: SoundState::default(),
            in_tunnel: false,
            held_at_start: false,
            crossings: Vec::new(),
            effects: Vec::new(),
            scripted: 0,
            wrong_way: 0,
            wrong_way_check: WrongWayCheck::On,
            going_forward: true,
            graph_position: None,
            graph_checked_at: FixedVec3::ZERO,
            relocation_countdown: 0,
        };
        car.reset();
        car
    }

    /// Clears the motion and sets the shift thresholds.
    pub fn reset(&mut self) {
        self.vel = FixedVec3::ZERO;
        self.omega = FixedVec3::ZERO;
        self.ext_force = FixedVec3::ZERO;
        self.ext_torque = FixedVec3::ZERO;
        self.rpm_cmd = Fixed::ZERO;
        self.rpm = Fixed::ZERO;
        self.gear = Gear::Neutral;
        self.shift = None;
        self.shift_timer = Fixed::ZERO;
        self.steer_hold = Fixed::ZERO;
        self.brake_timer = Fixed::ZERO;

        for (i, part) in self.parts.iter_mut().enumerate() {
            part.spin = Fixed::ZERO;
            part.skid_hard = false;
            part.skid_light = false;
            part.steer = Fixed::ZERO;
            part.vel = FixedVec3::ZERO;
            part.impulse = FixedVec3::ZERO;
            part.col_depth = Fixed::ZERO;
            if i != CHASSIS {
                part.offset.z = part.susp_rest;
            }
        }

        self.max_rpm = MAX_RPM;
        let percent =
            |p: i64| Fixed::from_raw((i64::from(MAX_RPM.raw()) * p / PERCENT_DIVISOR) as i32);
        self.up_rpm = percent(UP_PERCENT);
        self.down_rpm = percent(DOWN_PERCENT);
        self.down_rpm_neutral = percent(DOWN_NEUTRAL_PERCENT);
        self.up_rpm_neutral = percent(UP_NEUTRAL_PERCENT);
        self.parts[CHASSIS].grip_x = CHASSIS_GRIP;
        self.parts[CHASSIS].grip_y = CHASSIS_GRIP;
    }

    /// How many wheels are on the ground.
    pub(crate) fn grounded_wheels(&self) -> i32 {
        self.parts[..WHEELS].iter().filter(|p| p.on_ground).count() as i32
    }
}

fn identity() -> [FixedVec3; 3] {
    let (one, zero) = (Fixed::ONE, Fixed::ZERO);
    [
        FixedVec3::new(one, zero, zero),
        FixedVec3::new(zero, one, zero),
        FixedVec3::new(zero, zero, one),
    ]
}

/// Half the size of a car's box: the intact body pieces and the wheels.
#[must_use]
pub fn box_extents(models: &open_pod_formats::car::CarModels) -> FixedVec3 {
    use open_pod_formats::car::{ChassisPiece, DamageState};

    let body = ChassisPiece::ALL
        .iter()
        .map(|&piece| &models.chassis_piece(DamageState::Intact, piece).mesh);
    let wheels = models.wheels.iter().map(|wheel| &wheel.mesh);
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for vertex in body.chain(wheels).flat_map(|mesh| &mesh.vertices) {
        for (i, value) in [vertex.x, vertex.y, vertex.z].into_iter().enumerate() {
            lo[i] = lo[i].min(value.raw());
            hi[i] = hi[i].max(value.raw());
        }
    }
    let half = |i: usize| Fixed::from_raw(hi[i].wrapping_sub(lo[i]) >> 1);
    FixedVec3::new(half(0), half(1), half(2))
}
