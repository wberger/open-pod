// SPDX-License-Identifier: GPL-3.0-or-later
//! Computer drivers on BELTANE: a full grid of them drives the track. Needs the game data
//! (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_physics::{
    AiDriver, AiShared, AiTrack, Car, CollisionWorld, CrossingDirection, DamageMode, Difficulty,
    Hull, Input, RaceView, Racer, RacerKind, Script, ScriptState, Scripting, Setup, Standing,
    TICK_DT, box_extents, collide_all,
};

/// Two minutes of racing.
const TICKS: u32 = 60 * 120;
/// The start countdown: 5.5 s.
const COUNTDOWN: u32 = 60 * 11 / 2;
/// The player's car, parked on the grid's first slot.
const PLAYER: usize = 0;

#[test]
fn a_grid_of_computer_drivers_races_beltane() {
    race_a_grid("BELTANE", 3 * TICKS / 2, 1);
}

/// SKYRACE: the pipe after the start drags every car up and along. Its lap is longer.
#[test]
fn a_grid_of_computer_drivers_races_skyrace() {
    race_a_grid("SKYRACE", 5 * TICKS / 2, 1);
}

/// A computer driver's engine has its full torque; a human's only 0.702 of it. Side by side from
/// the grid, the computer's car pulls away.
#[test]
fn a_computer_driver_out_accelerates_a_human_in_the_same_car() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("no game data: skipped");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let cars = data.cars(AssetVariant::Voodoo).expect("cars");
    let loaded = data
        .load_car(cars.iter().find(|c| c.id == "AV1").expect("AV1"))
        .expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
    let track = data
        .load_track(tracks.iter().find(|t| t.id == "BELTANE").expect("track"))
        .expect("track");
    let difficulty = Difficulty::Normal;
    let world = CollisionWorld::from_track(&track, difficulty);
    let level = &track.forward.difficulties[difficulty.track_level()];
    let lines = AiTrack::new(
        &Script::new(&track),
        level.driving_lines.as_ref().expect("lines"),
    );
    let competitor = &track.competitors[difficulty.track_level()][0];

    let mut grid: Vec<Car> = track.forward.grid[..2]
        .iter()
        .map(|slot| {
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
            car.place(slot.position, slot.forward, &world);
            car
        })
        .collect();
    let (computer, human) = (0, 1);
    let mut driver = AiDriver::new(competitor, &grid[computer], &lines, world.graph.as_ref());
    let standings = [Standing { rank: 1, lap: 0 }, Standing { rank: 2, lap: 0 }];
    let mut shared = AiShared::default();
    let script = Script::new(&track);
    let mut state = ScriptState::new(&script);
    for _ in 0..4 * 60 {
        let race = RaceView {
            world: &world,
            track: &lines,
            standings: &standings,
            // Itself: no rubber band.
            reference: computer,
            countdown: false,
            difficulty,
            laps: 3,
            shortcut_reveals: 0,
        };
        drive(
            &mut driver,
            computer,
            &mut grid,
            &race,
            &mut shared,
            &script,
            &mut state,
        );
        grid[human].tick(Input(Input::ACCELERATE), &world, TICK_DT);
    }

    let speed = |car: &Car| car.vel.dot(car.rot[0]).to_f32();
    let (fast, slow) = (speed(&grid[computer]), speed(&grid[human]));
    // With the human share it would trail: the AI steers along its line.
    assert!(fast > 1.05 * slow, "computer {fast}, human {slow}");
}

/// Held through the 5.5 s countdown, a driver's stuck timer runs out; "GO!" clears it, so it drives
/// off forward, not in reverse.
#[test]
fn a_driver_held_through_the_countdown_drives_off_forward() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("no game data: skipped");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let cars = data.cars(AssetVariant::Voodoo).expect("cars");
    let loaded = data
        .load_car(cars.iter().find(|c| c.id == "AV1").expect("AV1"))
        .expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
    let track = data
        .load_track(tracks.iter().find(|t| t.id == "BELTANE").expect("track"))
        .expect("track");
    let difficulty = Difficulty::Normal;
    let world = CollisionWorld::from_track(&track, difficulty);
    let level = &track.forward.difficulties[difficulty.track_level()];
    let lines = AiTrack::new(
        &Script::new(&track),
        level.driving_lines.as_ref().expect("lines"),
    );
    let competitor = &track.competitors[difficulty.track_level()][0];
    let slot = &track.forward.grid[0];

    let mut car = Car::new(
        &loaded.params,
        &loaded.motor_curve,
        box_extents(&loaded.models),
    );
    car.apply_setup(&Setup::generate(
        &loaded.params,
        &difficulty.computer_settings(),
        difficulty,
    ));
    car.place(slot.position, slot.forward, &world);
    car.hold_for_countdown();
    let mut grid = vec![car];
    let mut driver = AiDriver::new(competitor, &grid[0], &lines, world.graph.as_ref());
    let standings = [Standing { rank: 1, lap: 0 }];
    let mut shared = AiShared::default();
    let script = Script::new(&track);
    let mut state = ScriptState::new(&script);
    let start = grid[0].pos;

    for tick in 0..COUNTDOWN + 2 * 60 {
        if tick == COUNTDOWN {
            grid[0].release();
            driver.start();
        }
        let race = RaceView {
            world: &world,
            track: &lines,
            standings: &standings,
            reference: 0,
            countdown: tick < COUNTDOWN,
            difficulty,
            laps: 3,
            shortcut_reveals: 0,
        };
        drive(
            &mut driver,
            0,
            &mut grid,
            &race,
            &mut shared,
            &script,
            &mut state,
        );
    }

    let along = (grid[0].pos - start).dot(slot.forward).to_f32();
    assert!(along > 10.0, "moved {along} along the grid");
}

/// Seven computer drivers and a parked player for `ticks`: each completes at least `laps` laps,
/// crossing the line forward once more than that.
fn race_a_grid(track_id: &str, ticks: u32, laps: usize) {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("no game data: skipped");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let cars = data.cars(AssetVariant::Voodoo).expect("cars");
    let loaded = data
        .load_car(cars.iter().find(|c| c.id == "AV1").expect("AV1"))
        .expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
    let track = data
        .load_track(tracks.iter().find(|t| t.id == track_id).expect("track"))
        .expect("track");
    let difficulty = Difficulty::Normal;
    let world = CollisionWorld::from_track(&track, difficulty);
    let level = &track.forward.difficulties[difficulty.track_level()];
    let lines = AiTrack::new(
        &Script::new(&track),
        level.driving_lines.as_ref().expect("lines"),
    );
    let competitors = &track.competitors[difficulty.track_level()];

    let mut grid: Vec<Car> = track
        .forward
        .grid
        .iter()
        .map(|slot| {
            let mut car = Car::new(
                &loaded.params,
                &loaded.motor_curve,
                box_extents(&loaded.models),
            );
            car.apply_setup(&Setup::generate(
                &loaded.params,
                &difficulty.computer_settings(),
                difficulty,
            ));
            car.hull = Hull::of(&loaded.models);
            car.set_damage_mode(DamageMode::Local);
            car.place(slot.position, slot.forward, &world);
            car
        })
        .collect();
    let mut drivers: Vec<AiDriver> = competitors
        .iter()
        .zip(&grid[1..])
        .map(|(c, car)| AiDriver::new(c, car, &lines, world.graph.as_ref()))
        .collect();

    let standings: Vec<Standing> = (0..grid.len())
        .map(|i| Standing {
            rank: i as u8 + 1,
            lap: 0,
        })
        .collect();
    let mut shared = AiShared::default();
    let script = Script::new(&track);
    let mut state = ScriptState::new(&script);
    let line = track
        .forward
        .beacons
        .as_ref()
        .expect("beacons")
        .sector_starts[0];
    let mut crossed_line = vec![0; grid.len()];
    for _ in 0..ticks {
        let race = RaceView {
            world: &world,
            track: &lines,
            standings: &standings,
            reference: PLAYER,
            countdown: false,
            difficulty,
            laps: 3,
            shortcut_reveals: 0,
        };
        grid[PLAYER].tick(Input(0), &world, TICK_DT);
        for (k, driver) in drivers.iter_mut().enumerate() {
            drive(
                driver,
                k + 1,
                &mut grid,
                &race,
                &mut shared,
                &script,
                &mut state,
            );
        }
        collide_all(&mut grid, &world, TICK_DT);
        for (count, car) in crossed_line.iter_mut().zip(&grid) {
            *count += car
                .crossings
                .iter()
                .filter(|c| c.beacon == line && c.direction == CrossingDirection::Forward)
                .count();
        }
    }

    println!("{track_id}: lap line crossed per car: {crossed_line:?}");
    for (car, &count) in crossed_line.iter().enumerate().skip(1) {
        assert!(count > laps, "car {car}: {crossed_line:?}");
    }
}

/// A computer driver's tick as the game runs it: the step, the crossings' chains, then the line
/// followed with the reveals the chains made.
fn drive(
    driver: &mut AiDriver,
    me: usize,
    cars: &mut [Car],
    race: &RaceView<'_>,
    shared: &mut AiShared,
    script: &Script,
    state: &mut ScriptState,
) {
    let step = driver.drive(me, cars, race, shared, TICK_DT);
    let racer = Racer {
        kind: RacerKind::Computer,
        lap: race.standings.get(me).map_or(0, |s| s.lap),
    };
    let graph = race.world.graph.as_ref();
    Scripting { script, state }.run_crossings(&mut cars[me], racer, graph);
    let race = RaceView {
        shortcut_reveals: state.shortcut_reveals(),
        ..*race
    };
    driver.follow(me, cars, &race, step.before, step.dt);
}
