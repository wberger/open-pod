// SPDX-License-Identifier: GPL-3.0-or-later
//! AV1 on BELTANE, driven by script. `original_trace.rs` proves the numbers; these say in plain
//! terms what a driver gets. Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use std::collections::HashSet;

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::{Fixed, FixedVec3};
use open_pod_physics::{
    BeaconCrossing, CHASSIS, Camera, Car, CollisionWorld, CrossingDirection, Difficulty, Input,
    Setup, TICK_DT, TunnelEvent, WHEELS, box_extents,
};

const REVERSE: u8 = 8;
const KMH: f32 = 3.6;
/// Ticks for the car to come to rest after the drop onto the grid.
const SETTLE: u32 = 240;

fn start() -> Option<(Car, CollisionWorld)> {
    start_at(Difficulty::Normal)
}

fn start_at(difficulty: Difficulty) -> Option<(Car, CollisionWorld)> {
    let root = locate_data_dir(None)?;
    let data = GameData::new(DirSource::new(root));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let entry = cars.iter().find(|c| c.id == "AV1").expect("AV1");
    let loaded = data.load_car(entry).expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let entry = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
    let track = data.load_track(entry).expect("track");
    let world = CollisionWorld::from_track(&track, difficulty);
    let mut car = Car::new(
        &loaded.params,
        &loaded.motor_curve,
        box_extents(&loaded.models),
    );
    car.apply_setup(&Setup::generate(
        &loaded.params,
        &loaded.settings,
        difficulty,
    ));
    let grid = &track.forward.grid[0];
    car.place(grid.position, grid.forward, &world);
    Some((car, world))
}

fn run(car: &mut Car, world: &CollisionWorld, input: u32, ticks: u32) {
    for _ in 0..ticks {
        car.tick(Input(input), world, TICK_DT);
    }
}

fn forward_speed(car: &Car) -> f32 {
    car.rot[0].dot(car.vel).to_f32()
}

#[test]
fn the_car_settles_on_the_grid() {
    let Some((mut car, world)) = start() else {
        return;
    };
    let dropped_from = car.pos.z;
    // The grid slopes, so an unbraked car rolls away: the countdown holds the brake.
    run(&mut car, &world, Input::BRAKE, SETTLE);
    assert!(car.parts[..WHEELS].iter().all(|p| p.on_ground));
    assert!(!car.parts[CHASSIS].on_ground);
    assert!(car.vel.length() < Fixed::from_raw(0x4000), "{:?}", car.vel);
    assert!(car.pos.z < dropped_from);
    for part in &car.parts[..WHEELS] {
        println!(
            "travel {} rest {} max {} min {}",
            part.offset.z, part.susp_rest, part.susp_max, part.susp_min
        );
    }
}

#[test]
fn full_throttle_runs_through_the_gears() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(&mut car, &world, Input::BRAKE, SETTLE);
    let mut seen = HashSet::new();
    let mut top = 0.0_f32;
    for _ in 0..700 {
        run(&mut car, &world, Input::ACCELERATE, 1);
        seen.insert(car.gear);
        top = top.max(forward_speed(&car) * KMH);
    }
    assert!((1..=6).all(|gear| seen.contains(&gear)), "{seen:?}");
    assert!(top > 250.0, "top speed {top} km/h");
}

#[test]
fn the_brake_stops_the_car_and_the_gear_key_reverses_it() {
    let Some((mut car, world)) = start() else {
        return;
    };
    run(&mut car, &world, Input::BRAKE, SETTLE);
    run(&mut car, &world, Input::ACCELERATE, 150);
    assert!(forward_speed(&car) > 10.0);

    run(&mut car, &world, Input::BRAKE, 300);
    assert!(forward_speed(&car).abs() < 1.0, "{}", forward_speed(&car));

    // Neutral first (the automatic drops there when stopped), then down into reverse.
    while car.gear != REVERSE {
        run(&mut car, &world, Input::GEAR_DOWN, 1);
        run(&mut car, &world, 0, 20);
    }
    run(&mut car, &world, Input::ACCELERATE, 120);
    assert!(forward_speed(&car) < -1.0, "{}", forward_speed(&car));
}

/// Turns are measured as heading change: POD's Y axis points left.
fn heading_change(input: u32) -> f32 {
    let Some((mut car, world)) = start() else {
        return f32::NAN;
    };
    run(&mut car, &world, Input::BRAKE, SETTLE);
    run(&mut car, &world, Input::ACCELERATE, 120);
    let before = car.rot[0];
    run(&mut car, &world, Input::ACCELERATE | input, 40);
    let side = before.cross(car.rot[0]);
    side.dot(FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE))
        .to_f32()
}

#[test]
fn left_turns_left_and_right_turns_right() {
    let (left, right) = (heading_change(Input::LEFT), heading_change(Input::RIGHT));
    if left.is_nan() {
        return;
    }
    assert!(left > 0.02, "left key: {left}");
    assert!(right < -0.02, "right key: {right}");
}

/// The repair zone's overpass of BELTANE: its extent, and how low its road gets.
const OVERPASS_X: (f32, f32) = (-515.0, -265.0);
const OVERPASS_Y: (f32, f32) = (22.0, 103.0);
const OVERPASS_LOWEST: f32 = 44.0;
/// The ramp on the overpass. Its wall faces push a car that hits its side down through the road
/// in the original too (`vectors/overpass.bin`), so these runs stop there.
const RAMP_X: (f32, f32) = (-352.0, -314.0);
const RAMP_Y: (f32, f32) = (40.0, 92.0);
/// Share of ticks a wheel may be off the road there: only the ramps throw it off.
const MOST_AIR: f32 = 0.05;
/// Ticks before the car has landed after being placed.
const LANDING: u32 = 60;

/// Reported from a video: at low speed the car fell through the road on the overpass, and the
/// camera bobbed there, because wheels lost the road between faces (`world.rs`, box widening).
#[test]
fn the_overpass_carries_a_slow_car() {
    let Some((fresh, world)) = start() else {
        return;
    };
    let f = Fixed::from_int;
    let (mut ticks, mut airborne) = (0_u32, 0_u32);
    for x in [-280, -300, -400, -470] {
        for y in [25, 45, 65, 85] {
            for heading in [-1, 1] {
                for (throttle_period, steering) in [(1, 0), (2, Input::LEFT), (4, Input::RIGHT)] {
                    let z = if x == -400 { 49 } else { 55 };
                    let mut car = fresh.clone();
                    car.place(
                        FixedVec3::new(f(x), f(y), f(z)),
                        FixedVec3::new(f(heading), Fixed::ZERO, Fixed::ZERO),
                        &world,
                    );
                    for tick in 0..900 {
                        let throttle = if tick % throttle_period == 0 {
                            Input::ACCELERATE
                        } else {
                            0
                        };
                        let turn = if tick % 40 < 6 { steering } else { 0 };
                        run(&mut car, &world, throttle | turn, 1);
                        let (px, py, pz) =
                            (car.pos.x.to_f32(), car.pos.y.to_f32(), car.pos.z.to_f32());
                        if px < OVERPASS_X.0
                            || px > OVERPASS_X.1
                            || py < OVERPASS_Y.0
                            || py > OVERPASS_Y.1
                            || (px > RAMP_X.0 && px < RAMP_X.1 && (py < RAMP_Y.0 || py > RAMP_Y.1))
                        {
                            break;
                        }
                        assert!(
                            pz > OVERPASS_LOWEST,
                            "from ({x}, {y}): fell to {pz} at ({px}, {py}), tick {tick}"
                        );
                        if tick > LANDING {
                            ticks += 1;
                            airborne += u32::from(car.parts[..WHEELS].iter().any(|p| !p.on_ground));
                        }
                    }
                }
            }
        }
    }
    assert!(ticks > 1000, "too few ticks on the overpass: {ticks}");
    assert!(
        (airborne as f32) < ticks as f32 * MOST_AIR,
        "a wheel off the road on {airborne} of {ticks} ticks"
    );
}

/// The top speed of a run down the long straight from the grid.
fn top_speed(difficulty: Difficulty) -> Option<f32> {
    let (mut car, world) = start_at(difficulty)?;
    run(&mut car, &world, Input::BRAKE, SETTLE);
    let mut top = 0.0_f32;
    for _ in 0..500 {
        run(&mut car, &world, Input::ACCELERATE, 1);
        top = top.max(forward_speed(&car) * KMH);
    }
    Some(top)
}

/// The flat stretch for the camera test, and its largest height change per tick.
const CAMERA_RUN_END: f32 = -312.0;
const CAMERA_STEADY: f32 = 0.05;
const CAMERA_RUN_TICKS: u32 = 1000;
/// Longest step of a driving line within a section.
const LINE_STEP: i32 = 60;

/// Reported by the player: easy is the slowest, hard the fastest.
#[test]
fn harder_difficulties_are_faster() {
    let Some(easy) = top_speed(Difficulty::Easy) else {
        return;
    };
    let normal = top_speed(Difficulty::Normal).expect("normal");
    let hard = top_speed(Difficulty::Hard).expect("hard");
    println!("top speed: easy {easy} normal {normal} hard {hard} km/h");
    assert!(easy < normal && normal < hard);
}

/// Reported from a video: after falling off the road the car came back facing the wrong way.
/// At every stretch of the line, facing backwards and pushed off, the respawn faces forward.
#[test]
fn a_respawn_faces_along_the_track() {
    let Some((fresh, world)) = start() else {
        return;
    };
    let graph = world.graph.clone().expect("BELTANE has a graph");
    let (mut total, mut right) = (0, 0);
    for pair in line_points().windows(2).step_by(5) {
        let [here, there] = [pair[0], pair[1]];
        // The line changes sections with a jump: only real stretches count.
        if (there - here).length() > Fixed::from_int(LINE_STEP) {
            continue;
        }
        let mut car = fresh.clone();
        // As if it had driven here: the graph position follows the car.
        car.graph_position = Some(graph.nearest(here));
        car.place(here, here - there, &world);
        run(&mut car, &world, Input::ACCELERATE, 30);
        car.respawn(&world);
        total += 1;
        right += i32::from(car.rot[0].dot(there - here) > Fixed::ZERO);
    }
    println!("respawns along the track: {right} of {total}");
    assert!(total > 50, "{total} stretches");
    assert!(right * 100 >= total * 95, "{right} of {total}");
}

/// Reported while racing: out of the tunnel and on the left lane of the return straight, the
/// sign showed the wrong way up to the line. In the tunnel both directions share the road, and
/// the graph took the other direction's line, whose lap distance is close enough to pass. Walked
/// on that lane in checks of the game's step, the graph has to point along the walk all the way.
#[test]
fn the_left_lane_out_of_the_tunnel_is_the_right_way() {
    let Some((_, world)) = start() else {
        return;
    };
    let graph = world.graph.clone().expect("BELTANE has a graph");
    let lane = arc_points(&RETURN_ARCS)
        .windows(2)
        .map(|pair| {
            let [here, there] = [pair[0], pair[1]];
            let mut left = FixedVec3::new(here.y - there.y, there.x - here.x, Fixed::ZERO);
            let _ = left.normalize_len();
            here + left.mul_fx(Fixed::from_int(LEFT_LANE))
        })
        .collect::<Vec<_>>();

    let mut at = graph.nearest(lane[0]);
    let mut wrong = Vec::new();
    for pair in lane.windows(2) {
        at = graph.follow(pair[1], at);
        if graph.direction(at).dot(pair[1] - pair[0]) <= Fixed::ZERO {
            wrong.push(pair[1].to_f32_array().map(f32::round));
        }
    }
    assert!(wrong.is_empty(), "the wrong way at {wrong:?}");
}

/// The tunnel and the return straight up to the next junction, at normal difficulty.
const RETURN_ARCS: [usize; 2] = [0, 3];
/// From the driving line to the left lane, in units.
const LEFT_LANE: i32 = 20;

/// The driving line of graph arcs, in order.
fn arc_points(arcs: &[usize]) -> Vec<FixedVec3> {
    let root = locate_data_dir(None).expect("data");
    let data = GameData::new(DirSource::new(root));
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let entry = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
    let track = data.load_track(entry).expect("track");
    let level = &track.forward.difficulties[Difficulty::Normal.track_level()];
    let (graph, lines) = (
        level.graph.as_ref().expect("graph"),
        level.driving_lines.as_ref().expect("lines"),
    );
    arcs.iter()
        .flat_map(|&arc| {
            let arc = &graph.arcs[arc];
            let trail = usize::try_from(arc.trails[arc.reference]).expect("trail");
            lines.points(&lines.sections[arc.parent][trail]).to_vec()
        })
        .collect()
}

/// A driving line through all sections of the track.
fn line_points() -> Vec<FixedVec3> {
    let root = locate_data_dir(None).expect("data");
    let data = GameData::new(DirSource::new(root));
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let entry = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
    let track = data.load_track(entry).expect("track");
    let lines = track.forward.difficulties[1]
        .driving_lines
        .clone()
        .expect("lines");
    lines
        .sections
        .iter()
        .filter_map(|section| section.first())
        .flat_map(|trail| lines.points(trail).iter().copied())
        .collect()
}

/// Reported from a video: the camera moved up and down on the repair zone's overpass, because
/// the wheels kept losing the road.
#[test]
fn the_camera_is_steady_on_the_overpass() {
    let Some((mut car, world)) = start() else {
        return;
    };
    let f = Fixed::from_int;
    car.place(
        FixedVec3::new(f(-268), f(60), f(55)),
        FixedVec3::new(-Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
        &world,
    );
    run(&mut car, &world, Input::BRAKE, SETTLE);
    let mut camera = Camera::behind(&car);
    for _ in 0..SETTLE {
        camera.update(&car, &world, TICK_DT);
    }
    let mut last = camera.pose.pos.z.to_f32();
    let mut largest = 0.0_f32;
    for _ in 0..CAMERA_RUN_TICKS {
        if car.pos.x.to_f32() < CAMERA_RUN_END {
            break;
        }
        run(&mut car, &world, Input::ACCELERATE, 1);
        camera.update(&car, &world, TICK_DT);
        let z = camera.pose.pos.z.to_f32();
        largest = largest.max((z - last).abs());
        last = z;
    }
    println!("largest camera height step {largest}");
    assert!(largest < CAMERA_STEADY, "camera height step {largest}");
}

/// Reported by the player: in the tunnel the car turns dark. Driving through each tunnel beacon
/// switches the state, and backward crossings switch it back.
#[test]
fn tunnel_beacons_switch_the_tunnel_state() {
    let Some((fresh, world)) = start() else {
        return;
    };
    let tunnel = world.beacons.iter().filter(|b| b.forward.is_some());
    assert!(tunnel.clone().count() > 0, "BELTANE has a tunnel");
    for beacon in tunnel {
        let [a, _, c, _] = beacon.corners;
        let centre = FixedVec3::new((a.x + c.x).sar(1), (a.y + c.y).sar(1), (a.z + c.z).sar(1));
        let mut car = fresh.clone();
        car.in_tunnel = beacon.forward == Some(TunnelEvent::Leave);
        let mut crossed = Vec::new();
        let flat = FixedVec3::new(beacon.normal.x, beacon.normal.y, Fixed::ZERO);
        let before = centre - flat.scale(f_int(12));
        car.place(before, flat, &world);
        for _ in 0..240 {
            run(&mut car, &world, Input::ACCELERATE, 1);
            crossed.extend(car.crossings.iter().copied());
        }
        // The event chains that run come from the crossings: this beacon, forward, once.
        let here = BeaconCrossing {
            beacon: beacon.index,
            direction: CrossingDirection::Forward,
        };
        assert_eq!(
            crossed.iter().filter(|&&c| c == here).count(),
            1,
            "{crossed:?}"
        );
        println!(
            "beacon at {:?} normal {:?} forward {:?}: in tunnel {}",
            centre.to_f32_array(),
            beacon.normal.to_f32_array(),
            beacon.forward,
            car.in_tunnel
        );
        assert_eq!(
            car.in_tunnel,
            beacon.forward == Some(TunnelEvent::Enter),
            "beacon at {:?}",
            centre.to_f32_array()
        );
    }
}

fn f_int(value: i32) -> Fixed {
    Fixed::from_int(value)
}

/// Every track's tunnel events are reachable without evaluating conditions: none sits between
/// `DEBUT-COND` and `FIN-COND`, so the state can follow them without the race logic.
#[test]
fn no_tunnel_event_is_conditional() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for entry in data.tracks(AssetVariant::Voodoo).expect("track list") {
        let track = data.load_track(&entry).expect("track");
        let Some(file) = &track.forward.beacons else {
            continue;
        };
        let name = |event: &open_pod_formats::track::TrackEvent| {
            track.event_types.get(event.kind).map_or("", String::as_str)
        };
        for beacon in &file.beacons {
            for first in [beacon.event_forward, beacon.event_backward] {
                let mut depth = 0;
                let mut at = first;
                while let Some(event) = at.and_then(|i| file.events.get(i)) {
                    match name(event) {
                        "DEBUT-COND" => depth += 1,
                        "FIN-COND" => depth -= 1,
                        "Tunnel Entree" | "Tunnel Sortie" => {
                            assert_eq!(depth, 0, "{}: conditional tunnel event", entry.id);
                        }
                        _ => {}
                    }
                    at = event.next;
                }
            }
        }
    }
}

/// The shadow lies on the road under the car, also where another road runs below.
#[test]
fn the_shadow_lies_on_the_road_under_the_car() {
    let Some((mut car, world)) = start() else {
        return;
    };
    // The overpass's flat road at z = 53.7, above the lower road.
    let f = Fixed::from_int;
    car.place(
        FixedVec3::new(f(-290), f(60), f(55)),
        FixedVec3::new(-Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
        &world,
    );
    run(&mut car, &world, Input::BRAKE, SETTLE);
    let shadow = car.shadow(&world).expect("a face below the car");
    assert!(
        (shadow.position.z.to_f32() - 53.7).abs() < 0.3,
        "{shadow:?}"
    );
    assert!(shadow.up.z.to_f32() > 0.99);
    assert!(shadow.forward.dot(car.rot[0]).to_f32() > 0.99);
}

/// On a slope the shadow takes the slope: it lies in the road's plane.
#[test]
fn the_shadow_follows_a_slope() {
    let Some((mut car, world)) = start() else {
        return;
    };
    // Downhill stretch of the driving line, x −1500.
    let f = Fixed::from_int;
    car.place(
        FixedVec3::new(f(-1500), f(42), f(32)),
        FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
        &world,
    );
    run(&mut car, &world, Input::BRAKE, 30);
    let shadow = car.shadow(&world).expect("a face below the car");
    println!("{:?}", shadow.up.to_f32_array());
    assert!(shadow.up.z.to_f32() < 0.999, "{shadow:?}");
    assert!(shadow.forward.dot(shadow.up).abs().to_f32() < 0.01);
    assert!(shadow.left.dot(shadow.up).abs().to_f32() < 0.01);
}

/// Far from all road there is no shadow.
#[test]
fn no_face_below_means_no_shadow() {
    let Some((mut car, world)) = start() else {
        return;
    };
    let f = Fixed::from_int;
    car.place(
        FixedVec3::new(f(-290), f(60), f(500)),
        FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
        &world,
    );
    assert!(car.shadow(&world).is_none());
}

/// Checks of the graph in a row the wrong way before the game shows its sign.
const WRONG_WAY_SHOWN: u32 = 6;

/// Turned round on the grid and driven off, the car is going the wrong way within some 60 units;
/// turned back, it is not.
#[test]
fn driving_against_the_track_is_the_wrong_way() {
    let Some((mut car, world)) = start() else {
        return;
    };
    let ahead = car.rot[0];
    let behind = car.pos;
    car.place(behind, -ahead, &world);
    for _ in 0..240 {
        run(&mut car, &world, Input::ACCELERATE, 1);
    }
    assert!(car.wrong_way >= WRONG_WAY_SHOWN, "{}", car.wrong_way);

    let at = car.pos;
    car.place(at, ahead, &world);
    assert_eq!(car.wrong_way, 0);
    for _ in 0..240 {
        run(&mut car, &world, Input::ACCELERATE, 1);
    }
    assert_eq!(car.wrong_way, 0);
}

/// Mended in a repair zone, a car stops flashing though it is still inside: without marks the zone
/// test clears its radius, which the pulse and the flash read.
#[test]
fn a_mended_car_stops_flashing_in_the_zone() {
    use open_pod_physics::damage::{Mark, PIECE_HIT_POINTS};
    let Some((mut car, world)) = start() else {
        return;
    };
    let zone = world.repair_zones.first().expect("BELTANE's repair zone");
    car.pos = zone.origin
        + FixedVec3::new(
            Fixed::ZERO,
            Fixed::ZERO,
            Fixed::from_raw(zone.height.raw() / 2),
        );
    car.damage.marks.push(Mark { zone: 1, level: 0 });
    car.damage.pieces[0].hit_points = PIECE_HIT_POINTS - 1000;

    assert!(car.repair(&world, TICK_DT), "not repairing in the zone");
    let pulse = car.damage.pulse.timer;
    assert!(car.damage.marks.is_empty(), "not mended in a tick");

    // Still inside, mended: no repair, the pulse stands.
    assert!(!car.repair(&world, TICK_DT));
    assert!(!car.damage.repairing);
    assert_eq!(car.damage.pulse.timer, pulse);
}
