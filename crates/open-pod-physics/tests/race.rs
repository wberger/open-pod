// SPDX-License-Identifier: GPL-3.0-or-later
//! Laps of BELTANE, driven along the AI's line: what the race counts and times. Needs the game
//! data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::track::Track;
use open_pod_math::{Fixed, FixedVec3};
use open_pod_physics::{
    Action, BeaconCrossing, Car, CollisionWorld, CrossingDirection, Difficulty, Input, Race,
    RaceMessage, Racer, RacerKind, RunKind, Script, ScriptState, Scripting, Setup, TICK_DT, Timing,
    box_extents,
};

/// Ticks a driver gets for two laps: well over the game's reference times.
const MOST_TICKS: u32 = 60 * 300;
/// How far ahead the driver aims, and the speeds it keeps, in units and units per second.
const LOOK_AHEAD: f32 = 16.0;
const TOP_SPEED: f32 = 45.0;
const CORNER_SPEED: f32 = 18.0;
/// Below this share of sideways to ahead, the line counts as straight.
const STRAIGHT: f32 = 0.2;
const DEAD_ZONE: f32 = 0.05;

/// AV1 on BELTANE's grid, at normal difficulty, and the track.
fn start() -> Option<(Car, CollisionWorld, Track)> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let cars = data.cars(AssetVariant::Voodoo).ok()?;
    let loaded = data.load_car(cars.iter().find(|c| c.id == "AV1")?).ok()?;
    let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
    let track = data
        .load_track(tracks.iter().find(|t| t.id == "BELTANE")?)
        .ok()?;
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
    Some((car, world, track))
}

/// The steady driver of the recorded runs: aims at a point on the line
/// ahead, and keeps one speed on straights and another in corners.
struct LineDriver {
    points: Vec<[f32; 2]>,
    at: Option<usize>,
}

impl LineDriver {
    /// The line in driving order, from the grid, by the track graph: its arcs name the trail of
    /// each section to follow, and each ends at a node whose first outgoing arc comes next.
    fn new(track: &Track, grid: [f32; 2]) -> Self {
        let level = &track.forward.difficulties[0];
        let (graph, lines) = (
            level.graph.as_ref().expect("graph"),
            level.driving_lines.as_ref().expect("lines"),
        );
        let arc_points = |arc: usize| -> Vec<[f32; 2]> {
            let arc = &graph.arcs[arc];
            let trail = usize::try_from(arc.trails[arc.reference]).expect("trail");
            lines
                .points(&lines.sections[arc.parent][trail])
                .iter()
                .map(|p: &FixedVec3| {
                    let [x, y, _] = p.to_f32_array();
                    [x, y]
                })
                .collect()
        };
        let gap = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
        let first = (0..graph.arcs.len())
            .min_by(|&a, &b| {
                let near = |k: usize| {
                    arc_points(k)
                        .iter()
                        .map(|&p| gap(p, grid))
                        .fold(f32::MAX, f32::min)
                };
                near(a).total_cmp(&near(b))
            })
            .expect("an arc");

        let mut points = Vec::new();
        let mut arc = first;
        for _ in 0..graph.arcs.len() {
            points.extend(arc_points(arc));
            let Some(&next) = graph.nodes[graph.arcs[arc].child].outgoing.first() else {
                break;
            };
            if next == first {
                break;
            }
            arc = next;
        }
        Self { points, at: None }
    }

    fn input(&mut self, car: &Car) -> Input {
        let [px, py, _] = car.pos.to_f32_array();
        let n = self.points.len();
        let distance = |k: usize| {
            let [x, y] = self.points[k % n];
            (x - px).powi(2) + (y - py).powi(2)
        };
        let from = *self.at.get_or_insert_with(|| {
            (0..n)
                .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
                .unwrap_or(0)
        });
        let nearest = (0..40)
            .map(|k| (from + k) % n)
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)));
        let nearest = nearest.unwrap_or(from);
        self.at = Some(nearest);
        let target = (0..60)
            .map(|k| (nearest + k) % n)
            .find(|&k| distance(k) > LOOK_AHEAD * LOOK_AHEAD)
            .unwrap_or(nearest);

        let [tx, ty] = self.points[target];
        let (dx, dy) = (tx - px, ty - py);
        let [xx, xy, _] = car.rot[0].to_f32_array();
        let [yx, yy, _] = car.rot[1].to_f32_array();
        let (ahead, left) = (dx * xx + dy * xy, dx * yx + dy * yy);
        let speed = car.vel.length().to_f32();

        let mut input = Input::NONE;
        if left > DEAD_ZONE * ahead.abs() {
            input |= Input::LEFT;
        } else if left < -DEAD_ZONE * ahead.abs() {
            input |= Input::RIGHT;
        }
        let limit = if left.abs() / ahead.abs().max(1.0) < STRAIGHT {
            TOP_SPEED
        } else {
            CORNER_SPEED
        };
        input
            | if speed > limit {
                Input::BRAKE
            } else {
                Input::ACCELERATE
            }
    }
}

#[test]
fn two_laps_along_the_line_are_counted_and_timed() {
    let Some((mut car, world, track)) = start() else {
        eprintln!("no game data: skipped");
        return;
    };
    let mut race = Race::new(&track, 2, RunKind::Race).expect("BELTANE has beacons");
    let [gx, gy, _] = track.forward.grid[0].position.to_f32_array();
    let mut driver = LineDriver::new(&track, [gx, gy]);
    println!("line of {} points", driver.points.len());
    let mut messages = Vec::new();
    let script = Script::new(&track);
    let mut state = ScriptState::new(&script);

    for _ in 0..MOST_TICKS {
        let input = driver.input(&car);

        car.tick(input, &world, TICK_DT);
        let racer = Racer {
            kind: RacerKind::Human,
            lap: race.progress.lap,
        };
        let mut scripting = Scripting {
            script: &script,
            state: &mut state,
        };
        scripting.run_crossings(&mut car, racer, world.graph.as_ref());
        car.check_wrong_way(&world);
        race.update(&car.effects, TICK_DT);

        messages.extend(race.messages.iter().copied());
        if race.progress.finish_time.is_some() {
            break;
        }
    }

    let progress = &race.progress;
    println!(
        "lap {} sector {}, laps {:?}, splits {:?}, finish {:?}",
        progress.lap,
        progress.sector,
        progress
            .lap_times
            .iter()
            .map(|t| t.to_f32())
            .collect::<Vec<_>>(),
        progress
            .splits
            .iter()
            .map(|lap| lap.iter().map(|t| t.to_f32()).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        progress.finish_time.map(open_pod_math::Fixed::to_f32)
    );
    assert_eq!(
        messages,
        [
            RaceMessage::Lap(1),
            RaceMessage::LastLap,
            RaceMessage::Finished
        ]
    );
    assert_eq!(progress.lap_times.len(), 2);
    for lap in &progress.splits {
        assert_eq!(lap.len(), race.sectors());
    }
    // The sectors of a lap add up to it.
    for (lap, splits) in progress.lap_times.iter().zip(&progress.splits) {
        let sum = splits
            .iter()
            .fold(open_pod_math::Fixed::ZERO, |a, &b| a + b);
        assert_eq!(*lap, sum);
    }
    assert_eq!(race.best_lap, progress.lap_times.iter().copied().min());
}

/// The lap line counts forward only: crossed backward, its chain times nothing.
#[test]
fn the_lap_line_counts_forward_only() {
    /// BELTANE's lap line.
    const LINE: usize = 35;
    let Some((_, _, track)) = start() else {
        eprintln!("no game data: skipped");
        return;
    };
    let script = Script::new(&track);
    let racer = Racer {
        kind: RacerKind::Human,
        lap: 1,
    };
    let crossed = |direction| {
        let crossing = BeaconCrossing {
            beacon: LINE,
            direction,
        };
        let mut state = ScriptState::new(&script);
        (script.crossing(crossing, racer, &mut state)).contains(&Action::Timing(Timing::LapLine))
    };
    assert!(crossed(CrossingDirection::Forward));
    assert!(!crossed(CrossingDirection::Backward));
}

/// Crossed backwards, the lap line moves the graph place back over it.
#[test]
fn the_lap_line_backwards_moves_the_place_back() {
    /// BELTANE's lap line.
    const LINE: usize = 35;
    let Some((_, _, track)) = start() else {
        eprintln!("no game data: skipped");
        return;
    };
    let script = Script::new(&track);
    let racer = Racer {
        kind: RacerKind::Human,
        lap: 1,
    };
    let actions = |direction| {
        let crossing = BeaconCrossing {
            beacon: LINE,
            direction,
        };
        let mut state = ScriptState::new(&script);
        script.crossing(crossing, racer, &mut state)
    };
    assert!(actions(CrossingDirection::Backward).contains(&Action::LineBackwards));
    assert!(!actions(CrossingDirection::Forward).contains(&Action::LineBackwards));
}

/// A place on the grid, just before the line, moves past it to the next lap's start; a place
/// past it stays.
#[test]
fn a_place_before_the_line_moves_past_it() {
    let Some((car, world, _)) = start() else {
        return;
    };
    let graph = world.graph.as_ref().expect("graph");
    let half = graph.length() / Fixed::from_int(2);

    let on_grid = car.graph_position.expect("a place");
    assert!(graph.distance(on_grid) < Fixed::from_int(500));
    let past = graph.past_the_line(on_grid);
    assert!(graph.distance(past) >= half);
    assert_eq!(graph.past_the_line(past), past);
}

/// A place just past the line moves back before it, to the lap's end; a place before it stays.
#[test]
fn a_place_past_the_line_moves_back_before_it() {
    let Some((car, world, _)) = start() else {
        return;
    };
    let graph = world.graph.as_ref().expect("graph");
    let half = graph.length() / Fixed::from_int(2);

    let on_grid = car.graph_position.expect("a place");
    let past = graph.past_the_line(on_grid);
    let back = graph.before_the_line(past);
    assert!(graph.distance(back) <= half);
    assert_eq!(graph.before_the_line(on_grid), on_grid);
}
