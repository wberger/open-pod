// SPDX-License-Identifier: GPL-3.0-or-later
//! The simulation must not depend on the rendering frame rate. The original does: it runs one
//! tick per frame and its smallest time step is 10.7 ms, so above 93 FPS it runs too fast.

use open_pod_math::{Fixed, FixedVec3};
use open_pod_physics::{
    Car, CollisionWorld, Face, FaceShape, FrameClock, Input, InputLatch, Sector, TICK_DT,
};

/// Seconds simulated by the tests below.
const RUN_MICROS: u64 = 20_000_000;

/// How many ticks fall on each frame.
fn ticks_at(frame_micros: impl Fn(u64) -> u64) -> Vec<u32> {
    let mut clock = FrameClock::default();
    let mut elapsed = 0;
    let mut frame = 0;
    let mut out = Vec::new();
    while elapsed < RUN_MICROS {
        let step = frame_micros(frame);
        out.push(clock.advance(step));
        elapsed += step;
        frame += 1;
    }
    out
}

fn tick_count(hz: u64) -> u64 {
    ticks_at(|_| 1_000_000 / hz)
        .iter()
        .map(|&t| u64::from(t))
        .sum()
}

#[test]
fn ticks_per_second_do_not_depend_on_the_frame_rate() {
    let reference = tick_count(60);
    // The game's clock: 65 units per ms, a tick is 0x444 units, so 59.5 ticks per second.
    assert!((reference as i64 - 1190).abs() <= 1, "{reference}");
    for hz in [24, 30, 144, 240, 1000] {
        let count = tick_count(hz);
        assert!(
            (count as i64 - reference as i64).abs() <= 2,
            "{hz} Hz: {count} ticks against {reference}"
        );
    }
}

#[test]
fn jittered_frames_keep_the_tick_count() {
    let jittered: u64 = ticks_at(|frame| 1000 + (frame * 7919) % 30_000)
        .iter()
        .map(|&t| u64::from(t))
        .sum();
    assert!((jittered as i64 - tick_count(60) as i64).abs() <= 2);
}

#[test]
fn a_very_long_frame_slows_the_game_instead_of_stalling_it() {
    let mut clock = FrameClock::default();
    // The game's largest time step is 458 ms, 27 ticks at most.
    assert!(clock.advance(60_000_000) <= 27);
}

#[test]
fn a_gear_press_reaches_exactly_one_tick() {
    // Frames much shorter than ticks: the press is seen once, by the next tick.
    let mut latch = InputLatch::default();
    latch.poll(0, Input::GEAR_UP);
    latch.poll(0, 0);
    latch.poll(0, 0);
    assert!(latch.take().has(Input::GEAR_UP));
    assert!(!latch.take().has(Input::GEAR_UP));
}

#[test]
fn held_controls_stay_for_every_tick_of_a_long_frame() {
    let mut latch = InputLatch::default();
    latch.poll(Input::ACCELERATE, 0);
    assert!(latch.take().has(Input::ACCELERATE));
    assert!(latch.take().has(Input::ACCELERATE));
    latch.poll(0, 0);
    assert!(!latch.take().has(Input::ACCELERATE));
}

/// A flat road, enough for the car to stand and drive on.
fn flat_world() -> CollisionWorld {
    let f = Fixed::from_int;
    let (near, far) = (-1000, 1000);
    let corner = |x, y| FixedVec3::new(f(x), f(y), Fixed::ZERO);
    let up = FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE);
    CollisionWorld {
        sectors: vec![Sector {
            vertices: vec![
                corner(near, far),
                corner(near, near),
                corner(far, near),
                corner(far, far),
            ],
            faces: vec![Face {
                normal: up,
                shape: FaceShape::Quad([0, 1, 2, 3], [up, up]),
                visible: true,
                road: true,
                wall: false,
                terrain: 0,
            }],
            quads: 1,
            bbox_min: FixedVec3::new(f(near), f(near), f(-10)),
            bbox_max: FixedVec3::new(f(far), f(far), f(100)),
            visible: Some(Vec::new()),
        }],
        graph: None,
        beacons: Vec::new(),
        repair_zones: Vec::new(),
        repair_time: Fixed::ZERO,
    }
}

/// The same inputs per tick give the same car, however the ticks fall on frames.
#[test]
fn the_car_state_only_depends_on_the_ticks() {
    const TICKS: u32 = 900;

    let world = flat_world();
    let run = |hz: u64| {
        let params = test_params();
        let mut car = Car::new(
            &params,
            &[Fixed::from_int(40); 64],
            FixedVec3::from_raw(0x2_0000, 0x1_0000, 0x8000),
        );
        car.place(
            FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE),
            FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
            &world,
        );
        let mut clock = FrameClock::default();
        let mut done = 0;
        while done < TICKS {
            for _ in 0..clock.advance(1_000_000 / hz) {
                if done < TICKS {
                    let turn = if done % 200 < 100 {
                        Input::LEFT
                    } else {
                        Input::RIGHT
                    };
                    car.tick(Input(Input::ACCELERATE | turn), &world, TICK_DT);
                    done += 1;
                }
            }
        }
        (car.pos, car.vel, car.rot, car.rpm)
    };
    let reference = run(60);
    assert!(reference.1.length() > Fixed::ONE, "the car must have moved");
    for hz in [24, 30, 144, 240, 1000] {
        assert_eq!(run(hz), reference, "{hz} Hz");
    }
}

fn test_params() -> open_pod_formats::car::CarParams {
    let mut raw = [0u8; open_pod_formats::car::CAR_PARAMS_SIZE];
    raw[0x44B] = 1; // one forward gear
    raw[0x54C] = 1; // four-wheel drive
    let mut put = |offset: usize, value: i32| {
        raw[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    // Wheels at the corners of a 2 × 1 box, the chassis point in the middle.
    for (part, (x, y)) in [(1, -1), (-1, -1), (1, 1), (-1, 1), (0, 0)]
        .into_iter()
        .enumerate()
    {
        let base = part * 0xD8;
        put(base + 0x40, 100 << 16);
        put(base + 0x48, x << 16);
        put(base + 0x4C, y << 16);
        put(base + 0x54, 0x8000);
        put(base + 0x94, 3 << 16);
        put(base + 0x98, 3 << 16);
        put(base + 0xAC, 0xE000);
        put(base + 0xB0, 0x1000);
        put(base + 0xB8, 0x8000);
        put(base + 0xBC, -0x8000);
    }
    put(0x44C + 4, 10 << 16);
    put(0x44C + 8 * 4, -(10 << 16));
    put(0x484, 0x8000);
    put(0x488, 0x4000);
    put(0x48C, 2 << 16);
    put(0x518, 600 << 16);
    put(0x51C, 600 << 16);
    put(0x520, 1500 << 16);
    put(0x528, 0x4_5D2F);
    put(0x53C, 0x1_3200);
    open_pod_formats::car::CarParams::from_bytes(raw)
}
