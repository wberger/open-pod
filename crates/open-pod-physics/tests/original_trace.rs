// SPDX-License-Identifier: GPL-3.0-or-later
//! Replays runs of the original tick: every recorded car
//! state must match bit for bit. Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::{Fixed, FixedVec3};
use open_pod_physics::{
    BeaconCrossing, Camera, CameraMode, Car, CarSoundEvent, CollisionWorld, CrossingDirection,
    DamageMode, Difficulty, Gear, Impact, Input, PARTS, Setup, SkidMarks, TICK_DT, Trail,
    TyreSmoke, WHEELS, box_extents, wheel_half_widths,
};

const SLOW_TYRE: Fixed = Fixed::from_raw(60_000);
/// Input byte flag: a placement comes before this tick.
const PLACE_FLAG: u8 = 0x80;
/// Placement vectors: the original found no face below the car.
const NO_FACE: i32 = 0;

fn snapshot(car: &Car) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    let mut vec = |name: &str, v: open_pod_math::FixedVec3| {
        out.push((format!("{name}.x"), v.x.raw()));
        out.push((format!("{name}.y"), v.y.raw()));
        out.push((format!("{name}.z"), v.z.raw()));
    };
    vec("pos", car.pos);
    vec("X", car.rot[0]);
    vec("Y", car.rot[1]);
    vec("Z", car.rot[2]);
    vec("vel", car.vel);
    vec("omega", car.omega);
    for (name, value) in [
        ("rpmCmd", car.rpm_cmd.raw()),
        ("rpm", car.rpm.raw()),
        ("shiftTimer", car.shift_timer.raw()),
        ("brakeTimer", car.brake_timer.raw()),
        ("steerHold", car.steer_hold.raw()),
        ("stuck", car.stuck_timer()),
        ("gear", car.gear.slot() as i32),
    ] {
        out.push((name.into(), value));
    }
    for i in 0..PARTS {
        let p = &car.parts[i];
        for (name, v) in [("pos", p.pos), ("vel", p.vel), ("n", p.normal)] {
            out.push((format!("p{i}.{name}.x"), v.x.raw()));
            out.push((format!("p{i}.{name}.y"), v.y.raw()));
            out.push((format!("p{i}.{name}.z"), v.z.raw()));
        }
        for (name, value) in [
            ("offset.z", p.offset.z.raw()),
            ("steer", p.steer.raw()),
            ("spin", p.spin.raw()),
            ("suspVel", p.susp_vel.raw()),
            ("colDepth", p.col_depth.raw()),
            ("age", p.contact_age),
            ("skidHard", i32::from(p.skid_hard)),
            ("skidLight", i32::from(p.skid_light)),
            ("ground", i32::from(p.on_ground)),
        ] {
            out.push((format!("p{i}.{name}"), value));
        }
    }
    if car.damage.mode != DamageMode::Off {
        for (i, p) in car.parts[..WHEELS].iter().enumerate() {
            out.push((format!("p{i}.friction"), p.wheel_friction.raw()));
            out.push((format!("p{i}.gripX"), p.grip_x.raw()));
            out.push((format!("p{i}.gripY"), p.grip_y.raw()));
        }
        for (z, piece) in car.damage.pieces.iter().enumerate() {
            out.push((format!("zone{z}.state"), i32::from(piece.state)));
            out.push((format!("zone{z}.hp"), piece.hit_points));
        }
    }
    out
}

/// AV1 on the BELTANE grid, or `None` without game data.
fn start() -> Option<(Car, CollisionWorld)> {
    start_on("BELTANE")
}

/// AV1 on a track's first grid slot, or `None` without game data.
fn start_on(track_id: &str) -> Option<(Car, CollisionWorld)> {
    let root = locate_data_dir(None)?;
    let data = GameData::new(DirSource::new(root));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let entry = cars.iter().find(|c| c.id == "AV1").expect("AV1");
    let loaded = data.load_car(entry).expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let entry = tracks.iter().find(|t| t.id == track_id).expect("track");
    let track = data.load_track(entry).expect("track");
    // The recordings run without a graph, and on the file's parameters.
    let mut world = CollisionWorld::from_track(&track, Difficulty::Normal);
    world.graph = None;
    let mut car = Car::new(
        &loaded.params,
        &loaded.motor_curve,
        box_extents(&loaded.models),
    );
    let grid = &track.forward.grid[0];
    car.place(grid.position, grid.forward, &world);
    Some((car, world))
}

/// What a replayed run went through.
#[derive(Debug, Default)]
struct Coverage {
    airborne: u32,
    wall_ticks: u32,
    chassis_ticks: u32,
    reverse_ticks: u32,
    top_gear_ticks: u32,
    sectors: std::collections::HashSet<usize>,
    road_sectors: usize,
}

/// Replays a trace on the file's parameters; panics at the first difference.
fn replay(trace: &[u8]) -> Option<Coverage> {
    let (car, world) = start()?;
    Some(replay_with(car, &world, trace))
}

fn replay_with(car: Car, world: &CollisionWorld, trace: &[u8]) -> Coverage {
    replay_holding(car, world, trace, 0)
}

/// Replays a trace whose first ticks run during the start countdown.
fn replay_holding(mut car: Car, world: &CollisionWorld, trace: &[u8], held: usize) -> Coverage {
    let mut coverage = Coverage {
        road_sectors: world
            .sectors
            .iter()
            .filter(|s| s.faces.iter().any(|f| f.road))
            .count(),
        ..Coverage::default()
    };

    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let (row_count, columns, every) = (dword(0) as usize, dword(4) as usize, dword(8) as usize);
    let inputs = &trace[12..12 + row_count];
    let first_state = 12 + row_count;
    let mut placements = first_state + row_count.div_ceil(every) * columns * 4;
    for (row, &input) in inputs.iter().enumerate() {
        // Below this speed the original's skid flags read an uninitialised stack slot.
        let slow: Vec<bool> = car
            .parts
            .iter()
            .map(|p| p.vel.length() <= SLOW_TYRE)
            .collect();
        if input & PLACE_FLAG != 0 {
            let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
            car.place(vector(placements), vector(placements + 12), world);
            placements += 24;
        }
        if row > 0 {
            if row <= held {
                car.hold_for_countdown();
            } else {
                car.release();
            }
            car.tick(
                Input::from_bits(u32::from(input & !PLACE_FLAG)),
                world,
                TICK_DT,
            );
        }
        coverage.airborne += u32::from(car.parts[..4].iter().all(|p| !p.on_ground));
        coverage.wall_ticks += u32::from(car.parts.iter().any(|p| p.col_depth != Fixed::ZERO));
        coverage.chassis_ticks += u32::from(car.parts[4].on_ground);
        coverage.reverse_ticks += u32::from(car.gear == Gear::Reverse);
        coverage.top_gear_ticks += u32::from(car.gear == Gear::Forward(6));
        for part in &car.parts {
            coverage
                .sectors
                .extend(part.sector.filter(|_| part.on_ground));
        }
        if row % every != 0 {
            continue;
        }
        let mine = snapshot(&car);
        assert_eq!(mine.len(), columns, "columns");
        let at = first_state + (row / every) * columns * 4;
        let differing: Vec<String> = mine
            .iter()
            .enumerate()
            .filter(|(k, (name, value))| {
                *value != dword(at + k * 4)
                    && !(name.contains(".skid") && slow[name[1..2].parse::<usize>().unwrap_or(0)])
            })
            .map(|(k, (name, value))| format!("{name}: {value} != {}", dword(at + k * 4)))
            .collect();
        assert!(
            differing.is_empty(),
            "tick {row}, port != original, {} fields:\n{}",
            differing.len(),
            differing[..differing.len().min(24)].join("\n")
        );
    }
    println!("{row_count} ticks identical");
    coverage
}

/// Full throttle from the grid: all gears, top speed.
#[test]
fn straight_run_matches() {
    let Some(run) = replay(&open_pod_data::recorded!("straight.bin")) else {
        return;
    };
    assert!(run.top_gear_ticks > 0, "{run:?}");
}

/// A driver along the AI line: slopes, corners, jumps, a fall off the track and the respawn.
#[test]
fn driving_line_run_matches() {
    let Some(run) = replay(&open_pod_data::recorded!("line.bin")) else {
        return;
    };
    println!(
        "airborne {} wall {} sectors {}/{}",
        run.airborne,
        run.wall_ticks,
        run.sectors.len(),
        run.road_sectors
    );
    assert!(run.airborne > 100, "{run:?}");
    assert!(run.wall_ticks > 100, "{run:?}");
}

/// The line driver in legs started along the whole line: every stretch of the track.
#[test]
fn track_tour_matches() {
    let Some(run) = replay(&open_pod_data::recorded!("tour.bin")) else {
        return;
    };
    println!(
        "tour: road sectors {}/{}",
        run.sectors.len(),
        run.road_sectors
    );
    assert!(run.sectors.len() * 5 > run.road_sectors * 3, "{run:?}");
}

/// Local damage, flat out into the first wall again and again: pieces break, the wheels next
/// to them lose grip and drag (`damage_crash.bin`).
#[test]
fn crash_damage_matches() {
    let Some((mut car, world)) = start() else {
        return;
    };
    car.set_damage_mode(DamageMode::Local);
    let _ = replay_with(
        car.clone(),
        &world,
        &open_pod_data::recorded!("damage_crash.bin"),
    );
}

/// Global damage, the same crashes: every hit spread over all six zones (`damage_global.bin`).
#[test]
fn global_damage_matches() {
    let Some((mut car, world)) = start() else {
        return;
    };
    car.set_damage_mode(DamageMode::Global);
    let _ = replay_with(car, &world, &open_pod_data::recorded!("damage_global.bin"));
}

/// Local damage under random inputs: hits from every side (`damage_random.bin`).
#[test]
fn random_damage_matches() {
    let Some((mut car, world)) = start() else {
        return;
    };
    car.set_damage_mode(DamageMode::Local);
    let _ = replay_with(car, &world, &open_pod_data::recorded!("damage_random.bin"));
}

/// Random inputs: spins, walls, reversing, manual gear flags, the chassis on the ground.
#[test]
fn random_run_matches() {
    let Some(run) = replay(&open_pod_data::recorded!("random.bin")) else {
        return;
    };
    assert!(run.reverse_ticks > 0, "{run:?}");
    assert!(run.chassis_ticks > 0, "{run:?}");
}

/// With the race setup at normal difficulty: slow into the side of the ramp on the repair
/// zone's overpass, where its wall faces push the car down through the road.
#[test]
fn overpass_ramp_run_matches() {
    let Some((mut car, world)) = start() else {
        return;
    };
    let data = GameData::new(DirSource::new(locate_data_dir(None).expect("data")));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let entry = cars.iter().find(|c| c.id == "AV1").expect("AV1");
    let loaded = data.load_car(entry).expect("car");
    car.apply_setup(&Setup::generate(
        &loaded.params,
        &loaded.settings,
        Difficulty::Normal,
    ));
    replay_with(car, &world, &open_pod_data::recorded!("overpass.bin"));
}

/// Replays the camera: mode changes, transitions, the chase over the whole run.
#[test]
fn camera_run_matches() {
    let trace: &[u8] = &open_pod_data::recorded!("camera.bin");
    let Some((mut car, world)) = start() else {
        eprintln!("no game data: skipped");
        return;
    };
    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let (row_count, columns) = (dword(0) as usize, dword(4) as usize);
    let inputs = &trace[12..12 + row_count];
    let first_state = 12 + row_count;
    let mut camera = Camera::behind(&car);
    for (row, &input) in inputs.iter().enumerate() {
        if row > 0 {
            car.tick(Input::from_bits(u32::from(input)), &world, TICK_DT);
            match row - 1 {
                800 | 2500 => camera.set_mode(CameraMode::Bonnet, None),
                1600 => camera.set_mode(CameraMode::ChaseNear, None),
                2400 | 2520 => camera.set_mode(CameraMode::ChaseFar, None),
                _ => {}
            }
            camera.update(&car, &world, TICK_DT);
        }
        let at = first_state + row * columns * 4;
        let p = camera.pose;
        let mine = [p.pos, p.right, p.up, p.forward]
            .iter()
            .flat_map(|v| [v.x.raw(), v.y.raw(), v.z.raw()])
            .collect::<Vec<i32>>();
        for (k, value) in mine.iter().enumerate() {
            assert_eq!(*value, dword(at + k * 4), "tick {row}, camera word {k}");
        }
    }
}

/// How often a placement run found no face, a quad and a triangle.
const NONE: usize = 0;
const QUAD: usize = 1;
const TRIANGLE: usize = 2;

/// The original's placement after every tick: all of it, or that there is none. Returns how
/// often each kind of face was found, or `None` without game data.
fn replay_shadows(trace: &[u8]) -> Option<[u32; 3]> {
    let (mut car, world) = start()?;
    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let (row_count, columns) = (dword(0) as usize, dword(4) as usize);
    let inputs = &trace[8..8 + row_count];
    let first_state = 8 + row_count;
    let mut placements = first_state + row_count * columns * 4;

    let mut kinds = [0_u32; 3];
    for (row, &input) in inputs.iter().enumerate() {
        if input & PLACE_FLAG != 0 {
            let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
            car.place(vector(placements), vector(placements + 12), &world);
            placements += 24;
        }
        if row > 0 {
            car.tick(
                Input::from_bits(u32::from(input & !PLACE_FLAG)),
                &world,
                TICK_DT,
            );
        }

        let at = first_state + row * columns * 4;
        let kind = dword(at);
        kinds[kind as usize] += 1;

        let mine = car.shadow(&world);
        assert_eq!(mine.is_some(), kind != NO_FACE, "tick {row}, face found");
        let Some(shadow) = mine else {
            continue;
        };

        // The game stores the axes as matrix columns.
        let [f, l, u] = [shadow.forward, shadow.left, shadow.up];
        let p = shadow.position;
        let mine = [p.x, p.y, p.z, f.x, l.x, u.x, f.y, l.y, u.y, f.z, l.z, u.z];
        for (k, value) in mine.iter().enumerate() {
            assert_eq!(value.raw(), dword(at + (k + 1) * 4), "tick {row}, word {k}");
        }
    }

    println!("{row_count} placements identical; none, quad, triangle: {kinds:?}");
    Some(kinds)
}

/// The line driver along the track: its roads, and the faces under its jumps and falls.
#[test]
fn shadow_on_the_tour_matches() {
    let Some(kinds) = replay_shadows(&open_pod_data::recorded!("shadow_tour.bin")) else {
        return;
    };
    assert!(kinds[NONE] > 0 && kinds[QUAD] > 0, "{kinds:?}");
}

/// Random inputs: spins and walls, over triangles as well as quads.
#[test]
fn shadow_in_random_driving_matches() {
    let Some(kinds) = replay_shadows(&open_pod_data::recorded!("shadow_random.bin")) else {
        return;
    };
    assert!(kinds[NONE] > 0 && kinds[TRIANGLE] > 0, "{kinds:?}");
}

/// The car disappears when the camera has settled on the bonnet, not when the mode changes.
#[test]
fn bonnet_view_hides_the_car_when_the_original_does() {
    let trace: &[u8] = &open_pod_data::recorded!("bonnet.bin");
    let Some((mut car, world)) = start() else {
        eprintln!("no game data: skipped");
        return;
    };
    let row_count = i32::from_le_bytes(trace[..4].try_into().expect("word")) as usize;
    let inputs = &trace[4..4 + row_count];
    let hidden = &trace[4 + row_count..];

    let mut camera = Camera::behind(&car);
    for (tick, &input) in inputs.iter().enumerate() {
        car.tick(Input::from_bits(u32::from(input)), &world, TICK_DT);
        match tick {
            800 | 2500 => camera.set_mode(CameraMode::Bonnet, None),
            1600 => camera.set_mode(CameraMode::ChaseNear, None),
            2400 | 2520 => camera.set_mode(CameraMode::ChaseFar, None),
            _ => {}
        }
        camera.update(&car, &world, TICK_DT);
        assert_eq!(camera.hides_car(), hidden[tick] != 0, "tick {tick}");
    }
    assert!(hidden.contains(&1), "the run never hides the car");
}

/// A trail as words: ring positions, vertices, quads.
fn trail_words(trail: &Trail, words: &mut Vec<u32>) {
    words.extend([trail.next_vertex as u32, trail.next_quad as u32]);
    push_vectors(&trail.vertices, words);
    for quad in &trail.quads {
        words.extend(quad.iter().map(|&corner| u32::from(corner)));
    }
}

fn push_vectors(vectors: &[FixedVec3], words: &mut Vec<u32>) {
    for v in vectors {
        words.extend([v.x.raw() as u32, v.y.raw() as u32, v.z.raw() as u32]);
    }
}

/// The state of the marks as words, in the recording's order.
fn skid_words(marks: &SkidMarks) -> Vec<u32> {
    let mut words = Vec::new();
    for ribbon in &marks.ribbons {
        words.push(ribbon.state as u32);
        trail_words(&ribbon.trail, &mut words);
    }
    words
}

/// Word-wise FNV-1a.
fn fnv(words: &[u32]) -> u32 {
    words.iter().fold(2_166_136_261, |hash, &word| {
        (hash ^ word).wrapping_mul(16_777_619)
    })
}

/// Compares the marks after every tick. Returns where the quad rings ended, summed over the
/// wheels, or `None` without game data.
fn replay_skid_marks(trace: &[u8]) -> Option<usize> {
    let (mut car, world) = start()?;
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let entry = cars.iter().find(|c| c.id == "AV1").expect("AV1");
    let loaded = data.load_car(entry).expect("car");
    car.skid_marks = Some(SkidMarks::new(wheel_half_widths(&loaded.models)));

    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let (row_count, columns) = (dword(0) as usize, dword(4) as usize);
    let inputs = &trace[8..8 + row_count];
    let first_state = 8 + row_count;
    let mut placements = first_state + row_count * columns * 4;

    let mut ring_ends = 0;
    for (row, &input) in inputs.iter().enumerate() {
        if input & PLACE_FLAG != 0 {
            let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
            car.place(vector(placements), vector(placements + 12), &world);
            placements += 24;
        }
        car.tick(
            Input::from_bits(u32::from(input & !PLACE_FLAG)),
            &world,
            TICK_DT,
        );

        let marks = car.skid_marks.as_ref().expect("marks");
        let words = skid_words(marks);
        let at = first_state + row * columns * 4;
        if columns == 1 {
            assert_eq!(fnv(&words), dword(at) as u32, "tick {row}, marks differ");
        } else {
            for (k, word) in words.iter().enumerate() {
                assert_eq!(*word, dword(at + k * 4) as u32, "tick {row}, word {k}");
            }
        }
        ring_ends = marks.ribbons.iter().map(|r| r.trail.next_quad).sum();
    }
    println!("{row_count} ticks of marks identical, quad rings end at {ring_ends}");
    Some(ring_ends)
}

/// Random inputs: spins, slides, and direction changes.
#[test]
fn skid_marks_in_random_driving_match() {
    let Some(ring_ends) = replay_skid_marks(&open_pod_data::recorded!("skid_random.bin")) else {
        return;
    };
    assert!(ring_ends > 0);
}

/// The line driver: corners, jumps, and marks across sector borders.
#[test]
fn skid_marks_on_the_line_match() {
    replay_skid_marks(&open_pod_data::recorded!("skid_line.bin"));
}

/// The legs of the tour: the car is put back on the track while marks are being laid.
#[test]
fn skid_marks_on_the_tour_match() {
    replay_skid_marks(&open_pod_data::recorded!("skid_tour.bin"));
}

/// Hard swerves at speed: the tyres slide across sector borders, which ends a mark.
#[test]
fn skid_marks_across_sectors_match() {
    replay_skid_marks(&open_pod_data::recorded!("skid_weave.bin"));
}

/// The state of the smoke as words, in the recording's order.
fn smoke_words(smoke: &TyreSmoke) -> Vec<u32> {
    let mut words = Vec::new();
    for plume in &smoke.plumes {
        words.push(plume.state as u32);
        trail_words(&plume.trail, &mut words);
        push_vectors(&plume.velocities, &mut words);
        words.extend(plume.lights.iter().map(|light| light.raw() as u32));
    }
    words
}

/// Compares the smoke after every tick. Returns where the quad rings ended, summed over the
/// wheels, or `None` without game data.
fn replay_smoke(trace: &[u8]) -> Option<usize> {
    let (mut car, world) = start()?;
    car.smoke = Some(TyreSmoke::new());

    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let (row_count, columns) = (dword(0) as usize, dword(4) as usize);
    let inputs = &trace[8..8 + row_count];
    let first_state = 8 + row_count;
    let mut placements = first_state + row_count * columns * 4;

    let mut ring_ends = 0;
    for (row, &input) in inputs.iter().enumerate() {
        if input & PLACE_FLAG != 0 {
            let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
            car.place(vector(placements), vector(placements + 12), &world);
            placements += 24;
        }
        car.tick(
            Input::from_bits(u32::from(input & !PLACE_FLAG)),
            &world,
            TICK_DT,
        );

        let smoke = car.smoke.as_ref().expect("smoke");
        let words = smoke_words(smoke);
        let at = first_state + row * columns * 4;
        if columns == 1 {
            assert_eq!(fnv(&words), dword(at) as u32, "tick {row}, smoke differs");
        } else {
            for (k, word) in words.iter().enumerate() {
                assert_eq!(*word, dword(at + k * 4) as u32, "tick {row}, word {k}");
            }
        }
        ring_ends = smoke.plumes.iter().map(|p| p.trail.next_quad).sum();
    }
    println!("{row_count} ticks of smoke identical, quad rings end at {ring_ends}");
    Some(ring_ends)
}

/// Random inputs: spins, wheelspin, walls.
#[test]
fn smoke_in_random_driving_matches() {
    let Some(ring_ends) = replay_smoke(&open_pod_data::recorded!("smoke_random.bin")) else {
        return;
    };
    assert!(ring_ends > 0);
}

/// Hard swerves at speed, across sectors and over jumps.
#[test]
fn smoke_at_speed_matches() {
    replay_smoke(&open_pod_data::recorded!("smoke_weave.bin"));
}

/// The legs of the tour: the car is put back on the track while the wheels smoke.
#[test]
fn smoke_on_the_tour_matches() {
    replay_smoke(&open_pod_data::recorded!("smoke_tour.bin"));
}

/// The car sounds a recording tells apart.
const SOUND_EVENTS: usize = 11;

/// Ticks with each kind of impact on the car.
#[derive(Debug, Default)]
struct Impacts {
    walls: u32,
    landings: u32,
    bumps: u32,
}

/// Compares the sounds each tick fires; a landing sound comes with a landing impact. Returns how
/// often each sound fired and the ticks of each impact, or `None` without game data.
fn replay_sounds(trace: &[u8]) -> Option<([u32; SOUND_EVENTS], Impacts)> {
    let (mut car, world) = start()?;
    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let row_count = dword(0) as usize;
    let inputs = &trace[4..4 + row_count];

    // Rows have their own lengths, the placements follow them.
    let mut at = 4 + row_count;
    let rows: Vec<&[u8]> = (0..row_count)
        .map(|_| {
            let length = usize::from(trace[at]);
            let row = &trace[at + 1..at + 1 + length];
            at += 1 + length;
            row
        })
        .collect();

    let mut fired = [0; SOUND_EVENTS];
    let mut impacts = Impacts::default();
    for (tick, (&input, row)) in inputs.iter().zip(&rows).enumerate() {
        if input & PLACE_FLAG != 0 {
            let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
            car.place(vector(at), vector(at + 12), &world);
            at += 24;
        }
        car.tick(
            Input::from_bits(u32::from(input & !PLACE_FLAG)),
            &world,
            TICK_DT,
        );

        let mine: Vec<u8> = car.sound_events.iter().map(|&event| event as u8).collect();
        assert_eq!(mine, *row, "tick {tick}");
        for &event in *row {
            fired[usize::from(event)] += 1;
        }

        let has = |wanted: fn(&Impact) -> bool| car.impacts.iter().any(wanted);
        let landed = has(|impact| matches!(impact, Impact::Landing(_)));
        let landing_sound = [CarSoundEvent::Crash, CarSoundEvent::CrashSoft]
            .iter()
            .any(|&sound| row.contains(&(sound as u8)));
        assert!(
            landed || !landing_sound,
            "tick {tick}: landing sound without impact"
        );
        impacts.landings += u32::from(landed);
        impacts.walls += u32::from(has(|impact| matches!(impact, Impact::Wall(_))));
        impacts.bumps += u32::from(has(|impact| matches!(impact, Impact::Bump(_))));
    }
    println!("{row_count} ticks of sounds identical: {fired:?}, impacts {impacts:?}");
    Some((fired, impacts))
}

/// Random inputs: brakes, walls, the throttle pressed and released.
#[test]
fn sounds_in_random_driving_match() {
    let Some((fired, impacts)) = replay_sounds(&open_pod_data::recorded!("sound_random.bin"))
    else {
        return;
    };
    assert!(impacts.walls > 0 && impacts.bumps > 0, "{impacts:?}");
    assert!(fired[CarSoundEvent::Brake as usize] > 0, "{fired:?}");
    assert!(fired[CarSoundEvent::Shock as usize] > 0, "{fired:?}");
    assert!(fired[CarSoundEvent::Accelerate as usize] > 0, "{fired:?}");
    assert!(fired[CarSoundEvent::Decelerate as usize] > 0, "{fired:?}");
}

/// The line driver: jumps and their landings.
#[test]
fn sounds_on_the_line_match() {
    let Some((fired, impacts)) = replay_sounds(&open_pod_data::recorded!("sound_line.bin")) else {
        return;
    };
    assert!(impacts.landings > 0, "{impacts:?}");
    assert!(fired[CarSoundEvent::Crash as usize] > 0, "{fired:?}");
}

/// The legs of the tour: the car is put back while sounds run.
#[test]
fn sounds_on_the_tour_match() {
    replay_sounds(&open_pod_data::recorded!("sound_tour.bin"));
}

/// Hard swerves at speed, with soft landings.
#[test]
fn sounds_at_speed_match() {
    let Some((fired, _)) = replay_sounds(&open_pod_data::recorded!("sound_weave.bin")) else {
        return;
    };
    assert!(fired[CarSoundEvent::CrashSoft as usize] > 0, "{fired:?}");
}

/// A flipped car on the ground: the chassis scrapes.
#[test]
fn sounds_with_the_chassis_down_match() {
    let Some((fired, _)) = replay_sounds(&open_pod_data::recorded!("sound_chassis.bin")) else {
        return;
    };
    assert!(fired[CarSoundEvent::SkidRoof as usize] > 0, "{fired:?}");
    assert!(fired[CarSoundEvent::SkidRoofStop as usize] > 0, "{fired:?}");
}

/// Compares the beacons each tick crosses, and which way. Returns how many crossings there were,
/// or `None` without game data.
fn replay_crossings(trace: &[u8]) -> Option<usize> {
    let (mut car, world) = start()?;
    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let row_count = dword(0) as usize;
    let inputs = &trace[4..4 + row_count];
    let mut at = 4 + row_count;
    let rows: Vec<Vec<BeaconCrossing>> = (0..row_count)
        .map(|_| {
            let length = dword(at) as usize;
            at += 4;
            (0..length)
                .map(|_| {
                    let direction = if dword(at + 4) == 0 {
                        CrossingDirection::Forward
                    } else {
                        CrossingDirection::Backward
                    };
                    let crossing = BeaconCrossing {
                        beacon: dword(at) as usize,
                        direction,
                    };
                    at += 8;
                    crossing
                })
                .collect()
        })
        .collect();

    let mut total = 0;
    for (tick, (&input, row)) in inputs.iter().zip(&rows).enumerate() {
        if input & PLACE_FLAG != 0 {
            let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
            car.place(vector(at), vector(at + 12), &world);
            at += 24;
        }
        car.tick(
            Input::from_bits(u32::from(input & !PLACE_FLAG)),
            &world,
            TICK_DT,
        );
        assert_eq!(car.crossings, *row, "tick {tick}");
        total += row.len();
    }
    println!("{row_count} ticks of crossings identical: {total}");
    Some(total)
}

/// The legs of the tour: beacons all along the track.
#[test]
fn beacon_crossings_on_the_tour_match() {
    let Some(total) = replay_crossings(&open_pod_data::recorded!("beacons_tour.bin")) else {
        return;
    };
    assert!(total > 10, "{total}");
}

/// The line driver: crossings at speed, and back over a beacon after a spin.
#[test]
fn beacon_crossings_on_the_line_match() {
    replay_crossings(&open_pod_data::recorded!("beacons_line.bin"));
}

/// Swerves at speed.
#[test]
fn beacon_crossings_at_speed_match() {
    replay_crossings(&open_pod_data::recorded!("beacons_weave.bin"));
}

/// Random inputs, mostly near the grid.
#[test]
fn beacon_crossings_in_random_driving_match() {
    replay_crossings(&open_pod_data::recorded!("beacons_random.bin"));
}

/// Every beacon, both ways, through its middle, near its edges and beside it: crossings of the
/// plane outside the quad must not count.
#[test]
fn beacon_crossings_across_every_beacon_match() {
    let Some(total) = replay_crossings(&open_pod_data::recorded!("beacons_sweep.bin")) else {
        return;
    };
    assert!(total > 300, "{total}");
}

/// The start countdown, the engine held at 4500 rpm on the brake, then full throttle: the
/// launch the countdown gives (the recording's `Launch`).
#[test]
fn a_launch_from_the_countdown_matches() {
    /// Ticks of the countdown in the recording.
    const HELD: usize = 327;
    let Some((car, world)) = start() else {
        return;
    };
    replay_holding(car, &world, &open_pod_data::recorded!("launch.bin"), HELD);
}

/// SKYRACE, flat out from the grid: off the track and down, put back again and again.
#[test]
fn skyrace_straight_run_matches() {
    let Some((car, world)) = start_on("SKYRACE") else {
        return;
    };
    let _ = replay_with(car, &world, &open_pod_data::recorded!("sky_straight.bin"));
}

/// SKYRACE, the line driver from the grid.
#[test]
fn skyrace_line_run_matches() {
    let Some((car, world)) = start_on("SKYRACE") else {
        return;
    };
    let _ = replay_with(car, &world, &open_pod_data::recorded!("sky_line.bin"));
}

/// SKYRACE, random inputs.
#[test]
fn skyrace_random_run_matches() {
    let Some((car, world)) = start_on("SKYRACE") else {
        return;
    };
    let _ = replay_with(car, &world, &open_pod_data::recorded!("sky_random.bin"));
}

/// SKYRACE, random inputs with local damage.
#[test]
fn skyrace_random_damage_matches() {
    let Some((mut car, world)) = start_on("SKYRACE") else {
        return;
    };
    car.set_damage_mode(DamageMode::Local);
    let _ = replay_with(
        car,
        &world,
        &open_pod_data::recorded!("sky_damage_random.bin"),
    );
}

/// SKYRACE: put down before the pipe after the start, flat out into it. The pipe drags the car
/// up and along far faster than it drives, here as in the original.
#[test]
fn skyrace_pipe_run_matches() {
    let Some((car, world)) = start_on("SKYRACE") else {
        return;
    };
    let _ = replay_with(car, &world, &open_pod_data::recorded!("sky_pipe.bin"));
}
