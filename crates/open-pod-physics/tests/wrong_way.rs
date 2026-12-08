// SPDX-License-Identifier: GPL-3.0-or-later
//! The wrong-way count on a real track. Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_physics::{
    AiDriver, AiShared, AiTrack, Car, CollisionWorld, Difficulty, RaceView, Racer, RacerKind,
    Script, ScriptState, Scripting, Setup, Standing, TICK_DT, box_extents,
};

/// Long enough for the hairpin after SKYRACE's grid and the pipe.
const TICKS: u32 = 60 * 20;

/// SKYRACE's start turns from the grid's arc onto the next through a hairpin. Driven along the
/// line, no check counts as wrong way: the next arc's direction agrees.
#[test]
fn skyrace_start_hairpin_is_the_right_way() {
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
        .load_track(tracks.iter().find(|t| t.id == "SKYRACE").expect("track"))
        .expect("track");
    let difficulty = Difficulty::Normal;
    let world = CollisionWorld::from_track(&track, difficulty);
    let level = &track.forward.difficulties[difficulty.track_level()];
    let lines = AiTrack::new(
        &Script::new(&track),
        level.driving_lines.as_ref().expect("lines"),
    );
    let competitor = &track.competitors[difficulty.track_level()][0];
    // The player's slot behind the computer drivers.
    let slot = track.forward.grid.last().expect("grid");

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
    let mut grid = vec![car];
    let mut driver = AiDriver::new(competitor, &grid[0], &lines, world.graph.as_ref());
    let standings = [Standing { rank: 1, lap: 0 }];
    let mut shared = AiShared::default();
    let script = Script::new(&track);
    let mut state = ScriptState::new(&script);

    let mut most = 0;
    for _ in 0..TICKS {
        let race = RaceView {
            world: &world,
            track: &lines,
            standings: &standings,
            reference: 0,
            countdown: false,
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
        most = most.max(grid[0].wrong_way);
    }
    assert_eq!(most, 0, "wrong-way checks in a row");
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
