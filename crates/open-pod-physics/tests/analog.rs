// SPDX-License-Identifier: GPL-3.0-or-later
//! The analog controls: steering that follows the amount, a throttle and a brake by how far
//! they are pushed. AV1 on BELTANE; needs the game data (`OPEN_POD_DATA_DIR`), skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::Fixed;
use open_pod_physics::{
    AnalogControls, Axis, Car, CollisionWorld, Difficulty, Gear, Input, Setup, TICK_DT, box_extents,
};

/// Ticks for the car to come to rest after the drop onto the grid.
const SETTLE: u32 = 240;
/// Ticks of a run-up, short of the straight's end.
const RUN_UP: u32 = 300;
/// Ticks on keys to a car rolling in first.
const ROLLING: u32 = 30;

fn start() -> Option<(Car, CollisionWorld)> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let entry = cars.iter().find(|c| c.id == "AV1").expect("AV1");
    let loaded = data.load_car(entry).expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let entry = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
    let track = data.load_track(entry).expect("track");
    let world = CollisionWorld::from_track(&track, Difficulty::Normal);
    let mut car = Car::new(
        &loaded.params,
        &loaded.motor_curve,
        box_extents(&loaded.models),
    );
    car.apply_setup(&Setup::generate(
        &loaded.params,
        &loaded.settings,
        Difficulty::Normal,
    ));
    let grid = &track.forward.grid[0];
    car.place(grid.position, grid.forward, &world);
    run(
        &mut car,
        &world,
        Input::BRAKE,
        AnalogControls::DIGITAL,
        SETTLE,
    );
    Some((car, world))
}

fn run(car: &mut Car, world: &CollisionWorld, input: Input, analog: AnalogControls, ticks: u32) {
    for _ in 0..ticks {
        car.tick_with(input, analog, world, TICK_DT);
    }
}

fn speed(car: &Car) -> f32 {
    car.rot[0].dot(car.vel).to_f32()
}

fn steer(amount: Fixed) -> AnalogControls {
    AnalogControls {
        steer: Axis::Analog(amount),
        ..AnalogControls::DIGITAL
    }
}

fn pedals(throttle: f32, brake: f32) -> AnalogControls {
    AnalogControls {
        throttle: Axis::Analog(Fixed::from_f32(throttle)),
        brake: Axis::Analog(Fixed::from_f32(brake)),
        ..AnalogControls::DIGITAL
    }
}

/// The wheels stand where the amount says at once, and come straight back with it: no ramp, no
/// recall, as the original's analog paths; the rear wheels steer against the front as on keys.
#[test]
fn analog_steering_follows_the_amount() {
    let Some((mut car, world)) = start() else {
        return;
    };
    let half = Fixed::from_f32(0.5);
    run(&mut car, &world, Input::NONE, steer(half), 1);
    assert_eq!(car.parts[0].steer, car.steer_max * half);
    assert_eq!(car.parts[2].steer, car.parts[0].steer);

    run(&mut car, &world, Input::NONE, steer(-Fixed::ONE), 1);
    assert_eq!(car.parts[0].steer, -car.steer_max);

    run(&mut car, &world, Input::NONE, steer(Fixed::ZERO), 1);
    assert_eq!(car.parts[0].steer, Fixed::ZERO);
}

/// *Port:* a slide against the steering is caught as on keys, by the counter-steer assist; the
/// original's analog paths have none.
#[test]
fn analog_steering_catches_a_slide() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(
        &mut car,
        &world,
        Input::NONE,
        steer(-Fixed::from_f32(0.5)),
        1,
    );
    let [_, y, z] = car.rot;
    car.parts[3].vel = y.mul_fx(Fixed::from_int(20));
    car.omega = z.mul_fx(-Fixed::ONE);
    let mut keys = car.clone();

    run(
        &mut car,
        &world,
        Input::NONE,
        steer(-Fixed::from_f32(0.5)),
        1,
    );
    run(&mut keys, &world, Input::LEFT, AnalogControls::DIGITAL, 1);
    assert_eq!(car.assist, open_pod_physics::Assist::Acting, "assist on");
    assert_eq!(car.parts[0].steer, keys.parts[0].steer);
}

/// *Port:* in gear the throttle scales the drive torque by its amount; the engine speed ramps as on
/// keys (the original sets it, `max · amount`, so a partial throttle stays in first). Half throttle
/// runs slower than full, and shifts up; both from a car already rolling, as from rest the neutral
/// launch folds high revs back.
#[test]
fn analog_throttle_scales_the_torque() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(
        &mut car,
        &world,
        Input::ACCELERATE,
        AnalogControls::DIGITAL,
        ROLLING,
    );
    let mut full = car.clone();
    run(
        &mut car,
        &world,
        Input::ACCELERATE,
        pedals(0.5, 0.0),
        RUN_UP,
    );
    run(
        &mut full,
        &world,
        Input::ACCELERATE,
        pedals(1.0, 0.0),
        RUN_UP,
    );
    assert!(
        speed(&car) < speed(&full),
        "{} < {}",
        speed(&car),
        speed(&full)
    );
    assert!(
        matches!(car.gear, Gear::Forward(n) if n > 1),
        "gear {:?}",
        car.gear
    );
}

/// *Port:* easing off partway pushes less, it does not brake on the engine: the car slows no
/// more than with the throttle released.
#[test]
fn easing_off_does_not_brake() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(
        &mut car,
        &world,
        Input::ACCELERATE,
        pedals(1.0, 0.0),
        RUN_UP,
    );
    let mut released = car.clone();
    run(&mut car, &world, Input::ACCELERATE, pedals(0.25, 0.0), 60);
    run(
        &mut released,
        &world,
        Input::NONE,
        AnalogControls::DIGITAL,
        60,
    );
    assert!(
        speed(&car) >= speed(&released),
        "{} >= {}",
        speed(&car),
        speed(&released)
    );
}

/// In neutral the engine speed follows the throttle, `max · amount`: the revs hold for the start.
/// *Port:* eased off, they fall no faster than with a key released.
#[test]
fn analog_throttle_holds_the_revs_in_neutral() {
    let Some((mut car, world)) = start() else {
        return;
    };
    car.hold_for_countdown();
    run(
        &mut car,
        &world,
        Input::ACCELERATE,
        pedals(0.5, 0.0),
        SETTLE,
    );
    assert_eq!(car.gear, Gear::Neutral);
    assert_eq!(car.rpm_cmd, car.max_rpm * Fixed::from_f32(0.5));
    assert_eq!(car.rpm, car.rpm_cmd);

    // Eased off, the revs fall as with a key released.
    let mut keys = car.clone();
    run(&mut car, &world, Input::ACCELERATE, pedals(0.25, 0.0), 1);
    run(&mut keys, &world, Input::NONE, AnalogControls::DIGITAL, 1);
    assert_eq!(car.rpm_cmd, keys.rpm_cmd);
}

/// *Port:* the throttle released, the car coasts as on keys. The original drops the engine speed to
/// 0 at once, braking hard on the engine.
#[test]
fn a_released_throttle_coasts_as_keys() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(
        &mut car,
        &world,
        Input::ACCELERATE,
        pedals(1.0, 0.0),
        RUN_UP,
    );
    let mut keys = car.clone();
    run(&mut car, &world, Input::NONE, pedals(0.0, 0.0), 60);
    run(&mut keys, &world, Input::NONE, AnalogControls::DIGITAL, 60);
    assert_eq!(car.pos, keys.pos);
}

/// A light brake stops later than a hard one; without the brake flag the amount does
/// nothing (the car coasts).
#[test]
fn analog_brake_by_the_amount() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(
        &mut car,
        &world,
        Input::ACCELERATE,
        AnalogControls::DIGITAL,
        RUN_UP,
    );
    let mut hard = car.clone();
    let mut unflagged = car.clone();
    let ticks = 30;
    run(&mut car, &world, Input::BRAKE, pedals(0.0, 0.25), ticks);
    run(&mut hard, &world, Input::BRAKE, pedals(0.0, 1.0), ticks);
    run(&mut unflagged, &world, Input::NONE, pedals(0.0, 1.0), ticks);
    assert!(
        speed(&hard) < speed(&car),
        "{} < {}",
        speed(&hard),
        speed(&car)
    );
    assert!(
        speed(&car) < speed(&unflagged),
        "{} < {}",
        speed(&car),
        speed(&unflagged)
    );
}

/// The start's hold brakes fully even with the brake pedal up.
#[test]
fn the_start_holds_whatever_the_pedal() {
    let Some((mut car, world)) = start() else {
        return;
    };
    car.hold_for_countdown();
    let mut keys = car.clone();
    run(&mut car, &world, Input::BRAKE, pedals(0.0, 0.0), SETTLE);
    run(
        &mut keys,
        &world,
        Input::BRAKE,
        AnalogControls::DIGITAL,
        SETTLE,
    );
    assert_eq!(car.pos, keys.pos);
}
