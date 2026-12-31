// SPDX-License-Identifier: GPL-3.0-or-later
//! The wrong-way count on a real track. Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::{Fixed, FixedVec3};
use open_pod_physics::{
    AiDriver, AiShared, AiTrack, Car, CollisionWorld, Difficulty, Input, RaceView, Racer,
    RacerKind, Script, ScriptState, Scripting, Setup, Standing, TICK_DT, box_extents,
};

/// Long enough for the hairpin after SKYRACE's grid and the pipe.
const SKYRACE_TICKS: u32 = 60 * 20;

/// Long enough for DOWNTOWN's first lap and the turn after the line.
const DOWNTOWN_TICKS: u32 = 60 * 60;

/// SKYRACE's start turns from the grid's arc onto the next through a hairpin. Driven along the
/// line, no check counts as wrong way: the next arc's direction agrees.
#[test]
fn skyrace_start_hairpin_is_the_right_way() {
    if let Some(most) = most_wrong_way("SKYRACE", SKYRACE_TICKS) {
        assert_eq!(most, 0, "wrong-way checks in a row");
    }
}

/// DOWNTOWN's line turns right after the lap line, where the lap distance starts again. Crossing
/// the line moves the place past it; else the place stays at the lap's end, and the turn counts as
/// wrong way.
#[test]
fn downtown_turn_after_the_line_is_the_right_way() {
    if let Some(most) = most_wrong_way("DOWNTOWN", DOWNTOWN_TICKS) {
        assert_eq!(most, 0, "wrong-way checks in a row");
    }
}

/// SKYRACE's lower branch (arc 6) comes back from its hairpin under the upper road (arc 14), which
/// runs the other way. Driven at 275 km/h beside the line, on either side, the place keeps up with
/// the car on arc 6: the upper road never takes it, and no check counts as wrong way.
#[test]
fn skyrace_return_lane_under_the_upper_road_is_the_right_way() {
    /// Arc 6's points of the return lane, from the hairpin's exit to before the climb.
    const LANE: std::ops::RangeInclusive<usize> = 21..=38;
    const LOWER_BRANCH: usize = 6;
    /// 275 km/h, in units a tick.
    const STEP: f32 = 76.0 / 60.0;
    /// Beside the line: right, left.
    const BESIDE: [f32; 2] = [-6.0, 6.0];
    /// Farthest the place's point lies from the car, flat: half the lane's longest segment, and
    /// the offset.
    const KEEP_UP: f32 = 50.0;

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
    let (graph, lines) = (
        level.graph.as_ref().expect("graph"),
        level.driving_lines.as_ref().expect("lines"),
    );
    let arc = &graph.arcs[LOWER_BRANCH];
    let trail = usize::try_from(arc.trails[arc.reference]).expect("trail");
    let points = lines.points(&lines.sections[arc.parent][trail]);

    for beside in BESIDE {
        // The lane resampled a tick apart: position and heading.
        let mut path = Vec::new();
        for pair in points[LANE].windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let (dx, dy, dz) = (
                (to.x - from.x).to_f32(),
                (to.y - from.y).to_f32(),
                (to.z - from.z).to_f32(),
            );
            let length = dx.hypot(dy);
            let (hx, hy) = (dx / length, dy / length);
            let mut along = 0.0;
            while along < length {
                let share = along / length;
                let at = FixedVec3::new(
                    Fixed::from_f32(from.x.to_f32() + dx * share - hy * beside),
                    Fixed::from_f32(from.y.to_f32() + dy * share + hx * beside),
                    Fixed::from_f32(from.z.to_f32() + dz * share),
                );
                let heading = FixedVec3::new(Fixed::from_f32(hx), Fixed::from_f32(hy), Fixed::ZERO);
                path.push((at, heading));
                along += STEP;
            }
        }

        let mut car = Car::new(
            &loaded.params,
            &loaded.motor_curve,
            box_extents(&loaded.models),
        );
        let (start, heading) = path[0];
        car.place(start, heading, &world);
        car.graph_position = Some(world.graph.as_ref().expect("graph").nearest(start));

        // Moved along the path each tick, as a car driven there.
        let mut most = 0;
        for &(at, x) in &path[1..] {
            car.rot = [
                x,
                FixedVec3::new(-x.y, x.x, Fixed::ZERO),
                FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::ONE),
            ];
            car.pos = at;
            car.tick(Input::default(), &world, TICK_DT);
            car.pos = at;
            car.check_wrong_way(&world);

            let place = car.graph_position.expect("a place");
            assert_eq!(place.arc, LOWER_BRANCH, "{beside} beside, at {at:?}");
            let point = points[place.index];
            let gap = (point.x - at.x).abs().max((point.y - at.y).abs()).to_f32();
            assert!(gap < KEEP_UP, "{beside} beside, {gap} behind at {at:?}");
            most = most.max(car.wrong_way);
        }
        assert_eq!(most, 0, "{beside} beside: wrong-way checks in a row");
    }
}

/// The most wrong-way checks in a row of a computer driver from the player's grid slot, on a
/// track with the given id, for the given ticks. `None` without the game data.
fn most_wrong_way(track_id: &str, ticks: u32) -> Option<u32> {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("no game data: skipped");
        return None;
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
    for _ in 0..ticks {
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
    Some(most)
}

/// A computer driver's tick as the game runs it: the step, the crossings' chains, the wrong-way
/// check, then the line followed with the reveals the chains made.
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
    // Checked as a human's car would be: its path stands in for a player's.
    cars[me].check_wrong_way(race.world);
    let race = RaceView {
        shortcut_reveals: state.shortcut_reveals(),
        ..*race
    };
    driver.follow(me, cars, &race, step.before, step.dt);
}
