// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::fixtures::FRAME;
use open_pod_formats::car::{CAR_PARAMS_SIZE, CarParams};
use open_pod_menu::Finish;
use open_pod_physics::{AiDriver, Controller, Difficulty, Gear, Race, RunKind};

fn session() -> Session {
    let car = Car::new(
        &CarParams::from_bytes([0; CAR_PARAMS_SIZE]),
        &[],
        FixedVec3::ZERO,
    );
    let world = CollisionWorld {
        sectors: Vec::new(),
        graph: None,
        beacons: Vec::new(),
        repair_zones: Vec::new(),
        repair_time: Fixed::ZERO,
    };
    let mut s = Session::new(
        car,
        world,
        FixedVec3::ZERO,
        FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
        StartMode::Countdown,
    );
    s.viewers[PLAYER].view = (
        View {
            pos: Vec3::ZERO,
            right: Vec3::Y,
            forward: Vec3::X,
            up: Vec3::Z,
        },
        View {
            pos: Vec3::X,
            right: Vec3::Y,
            forward: Vec3::X,
            up: Vec3::Z,
        },
    );
    s
}

/// No shipped track has a "Fin Course" event, the only hand-over to the AI: The race over, the
/// computer drivers race on unseen to the line: the original shows every racer finished, none
/// with the penalty time.
#[test]
fn the_computer_drivers_finish_after_the_race() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Easy,
        &["AV1"],
        3,
    )
    .expect("rivals");
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &rivals,
        Difficulty::Easy,
        open_pod_physics::DamageMode::Local,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.go();

    s.finish_rivals();
    let finished: Vec<bool> = s
        .rivals
        .iter()
        .map(|rival| {
            rival
                .race
                .as_ref()
                .is_some_and(|r| r.progress.finish_time.is_some())
        })
        .collect();
    assert_eq!(finished, [true; 3]);
    let rows = s.results().rows;
    let rivals_finished = rows
        .iter()
        .filter(|row| row.racer != PLAYER)
        .all(|row| matches!(row.finish, Finish::Finished(_)));
    assert!(rivals_finished, "{rows:?}");
}

/// `RACE3`: racer 2 wins, every racer finishes, the race is over and the records locked.
#[test]
fn the_race_cheat_puts_a_racer_first() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Easy,
        &["AV1"],
        3,
    )
    .expect("rivals");
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &rivals,
        Difficulty::Easy,
        open_pod_physics::DamageMode::Local,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.go();
    let before = s.ranking.order().to_vec();

    s.win_race(2);
    assert!(s.race_over());
    assert_eq!(s.records_lock, RecordsLock::Locked);
    let rows = s.results().rows;
    let order: Vec<usize> = rows.iter().map(|row| row.racer).collect();
    let mut expected = before.clone();
    let k = before.iter().position(|&r| r == 2).unwrap();
    expected[..=k].rotate_right(1);
    assert_eq!(order, expected);
    assert!(
        rows.iter()
            .all(|row| row.finish == Finish::Finished(Fixed::ZERO)),
        "{rows:?}"
    );
}

/// A race of the player and three computer drivers, started.
fn race_with_rivals() -> Option<Session> {
    let data = crate::fixtures::game_data()?;
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Easy,
        &["AV1"],
        3,
    )
    .expect("rivals");
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &rivals,
        Difficulty::Easy,
        open_pod_physics::DamageMode::Local,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.go();
    Some(s)
}

/// Three points along a grid arc, lap distances counting down: its first.
fn arc_of_three_points(s: &Session) -> (usize, usize) {
    let graph = s.world.graph.as_ref().expect("graph");
    let place = |arc, index| GraphPosition { arc, index };
    let arcs: Vec<usize> = s
        .cars
        .iter()
        .filter_map(|car| Some(car.graph_position?.arc))
        .collect();
    arcs.into_iter()
        .flat_map(|arc| (0..64).map(move |index| (arc, index)))
        .find(|&(arc, index)| {
            let d = |k| graph.distance(place(arc, index + k));
            d(2) > Fixed::ZERO && d(2) < d(1) && d(1) < d(0)
        })
        .expect("an arc of three points")
}

/// Every racer's place on the track graph as last seen, with no check since.
fn seen_unchecked(s: &Session) -> Vec<Option<GraphSeen>> {
    (0..s.cars.len()).map(|racer| s.graph_seen(racer)).collect()
}

/// Puts a computer driver's own place on the track graph at `place`, its car's too.
fn place_driver(s: &mut Session, racer: usize, place: GraphPosition) {
    let competitor = open_pod_formats::track::Competitor {
        name: String::new(),
        level: 0,
        behaviour: 0,
        car: None,
        attacks: Vec::new(),
    };
    s.cars[racer].graph_position = Some(place);
    let track = &s.ai.as_ref().expect("drivers").track;
    let driver = AiDriver::new(&competitor, &s.cars[racer], track, s.world.graph.as_ref());
    s.rivals[racer - s.humans.len()].driver = driver;
}

/// A racer last seen at `place`, checked since.
fn checked(s: &Session, racer: usize, place: GraphPosition) -> GraphSeen {
    let checked_at = s.graph_seen(racer).expect("a place").checked_at
        + FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO);
    GraphSeen { place, checked_at }
}

/// Two computer drivers on one arc: the one behind steps on past the other inside the arc and
/// moves up at once.
#[test]
fn a_computer_driver_passing_inside_an_arc_moves_up_at_once() {
    let Some(mut s) = race_with_rivals() else {
        return;
    };
    let (arc, index) = arc_of_three_points(&s);
    let place = |arc, index| GraphPosition { arc, index };

    // The leading computer driver stays; the one behind it steps past.
    let order = s.ranking.order().to_vec();
    let k = order
        .iter()
        .position(|&r| r >= s.humans.len())
        .expect("a rival");
    let (ahead, behind) = (order[k], order[k + 1]);
    place_driver(&mut s, ahead, place(arc, index + 1));
    place_driver(&mut s, behind, place(arc, index + 2));
    s.graph_places = seen_unchecked(&s);
    s.graph_places[behind] = Some(checked(&s, behind, place(arc, index)));

    s.update_ranks_on_the_graph();
    let order = s.ranking.order();
    assert_eq!((order[k], order[k + 1]), (behind, ahead));
}

/// The ranking reads a computer driver's own place, not its car's: past the driver ahead on its
/// own, it moves up while its car's place still lags.
#[test]
fn the_ranking_reads_a_computer_drivers_own_place() {
    let Some(mut s) = race_with_rivals() else {
        return;
    };
    let (arc, index) = arc_of_three_points(&s);
    let place = |index| GraphPosition { arc, index };

    let order = s.ranking.order().to_vec();
    let k = order
        .iter()
        .position(|&r| r >= s.humans.len())
        .expect("a rival");
    let (ahead, behind) = (order[k], order[k + 1]);
    place_driver(&mut s, ahead, place(index + 1));
    place_driver(&mut s, behind, place(index + 2));
    s.cars[behind].graph_position = Some(place(index));
    s.graph_places = seen_unchecked(&s);
    s.graph_places[behind] = Some(checked(&s, behind, place(index)));

    s.update_ranks_on_the_graph();
    let order = s.ranking.order();
    assert_eq!((order[k], order[k + 1]), (behind, ahead));
}

/// With a computer driver at the player's wheel, the ranking reads that driver's place; handed
/// back, the car goes on from it.
#[test]
fn a_pilot_at_the_wheel_ranks_by_its_own_place() {
    let Some(mut s) = race_with_rivals() else {
        return;
    };
    let (arc, index) = arc_of_three_points(&s);
    let place = |index| GraphPosition { arc, index };

    // A computer driver ranked first, behind the pilot's place but ahead of the car's.
    let rival = s.humans.len();
    let mut slots: Vec<usize> = (0..s.cars.len()).collect();
    slots.swap(PLAYER, rival);
    s.ranking = Ranking::on_grid(&slots);
    place_driver(&mut s, rival, place(index + 1));
    s.cars[rival].pos =
        s.cars[PLAYER].pos + FixedVec3::new(Fixed::from_int(500), Fixed::ZERO, Fixed::ZERO);
    s.cars[PLAYER].graph_position = Some(place(index + 2));
    s.hand_over(PLAYER, Controller::Computer);
    s.cars[PLAYER].graph_position = Some(place(index));
    s.graph_places = seen_unchecked(&s);
    s.graph_places[PLAYER] = Some(checked(&s, PLAYER, place(index + 2)));

    s.update_ranks_on_the_graph();
    assert_eq!(&s.ranking.order()[..2], [PLAYER, rival]);

    s.hand_over(PLAYER, Controller::Human);
    assert_eq!(s.cars[PLAYER].graph_position, Some(place(index + 2)));
}

/// The player, checked without a new place, is already further along than the computer
/// driver ahead: the check alone moves it up.
#[test]
fn a_human_checked_in_place_moves_up() {
    let Some(mut s) = race_with_rivals() else {
        return;
    };
    let (arc, index) = arc_of_three_points(&s);
    let place = |index| GraphPosition { arc, index };

    // A computer driver ranked first, behind the player on the arc and well apart.
    let rival = s.humans.len();
    let mut slots: Vec<usize> = (0..s.cars.len()).collect();
    slots.swap(PLAYER, rival);
    s.ranking = Ranking::on_grid(&slots);
    place_driver(&mut s, rival, place(index));
    s.cars[PLAYER].graph_position = Some(place(index + 2));
    s.cars[rival].pos =
        s.cars[PLAYER].pos + FixedVec3::new(Fixed::from_int(500), Fixed::ZERO, Fixed::ZERO);
    s.graph_places = seen_unchecked(&s);
    s.graph_places[PLAYER] = Some(checked(&s, PLAYER, place(index + 2)));

    s.update_ranks_on_the_graph();
    assert_eq!(&s.ranking.order()[..2], [PLAYER, rival]);
}

/// A car whose lap just counted ranks behind those that crossed the line well before it: its
/// place on the track graph counts as past the line, though the nearest point may still be
/// before it. BELTANE's start, seven computer drivers.
#[test]
fn a_car_just_over_the_line_does_not_lead() {
    const RACE_FRAMES: usize = 10 * 60;
    let just = Fixed::from_raw(Fixed::ONE.raw() / 4);
    let well_before = Fixed::ONE;

    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Normal,
        &["AV1"],
        7,
    )
    .expect("rivals");
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &rivals,
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        crate::race_start::Run::race(3),
    )
    .expect("session");
    s.go();

    for _ in 0..RACE_FRAMES {
        s.frame(&[], FRAME);
        let progress: Vec<_> = s
            .ranking
            .order()
            .iter()
            .map(|&r| {
                let race = s.race_of(r).expect("a race");
                (r, race.progress.clone(), race.clock)
            })
            .collect();
        for (k, (r, p, clock)) in progress.iter().enumerate() {
            if p.lap == 0 || *clock - p.lap_start > just {
                continue;
            }
            let passed = progress[k + 1..]
                .iter()
                .find(|(_, q, _)| q.lap == p.lap && p.lap_start - q.lap_start > well_before);
            assert!(
                passed.is_none(),
                "racer {r} leads {:?} {} s after its crossing",
                passed.map(|(q, ..)| q),
                (*clock - p.lap_start).to_f32()
            );
        }
    }
}

/// `CRASH` turns hits off on every car and back on; `HOLIGAN` wrecks every car,
/// `GARAG` mends it.
#[test]
fn crash_wreck_and_mend_act_on_every_car() {
    let mut s = session();
    s.toggle_collisions();
    assert_eq!(s.collisions, Collisions::Off);
    assert!(
        s.cars
            .iter()
            .all(|c| c.damage.collisions == Collisions::Off)
    );
    s.toggle_collisions();
    assert!(s.cars.iter().all(|c| c.damage.collisions == Collisions::On));

    s.wreck_all();
    assert!(
        s.cars
            .iter()
            .all(|c| c.damage.marks.len() == open_pod_physics::damage::ZONES)
    );
    s.mend_all();
    assert!(s.cars.iter().all(|c| c.damage.marks.is_empty()));
}

/// A race of one lap with a rival, "Ann" one sector from the finish.
fn ann_before_the_finish(data: &open_pod_data::GameData<open_pod_data::DirSource>) -> Session {
    let car = crate::fixtures::car(data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(data, crate::fixtures::TEST_TRACK);
    // A rival, so that the session has its AI.
    let (rivals, _) = crate::race_start::load_rivals(
        data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Normal,
        &["AV1"],
        1,
    )
    .expect("rivals");
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &rivals,
        Difficulty::Normal,
        open_pod_physics::DamageMode::Local,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.go();
    s.humans[PLAYER].name = "Ann".into();
    let race = s.humans[PLAYER].race.as_mut().expect("race");
    race.progress.lap = 1;
    race.progress.sector = race.best_sectors.len() - 1;
    // The sectors before, done.
    race.progress
        .splits
        .push(vec![Fixed::ONE; race.progress.sector]);
    s
}

/// After the finish the player keeps the car. Let go, it rolls to a stop on its line.
#[test]
fn a_finished_player_keeps_the_car() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let mut s = ann_before_the_finish(&data);

    let finished = |s: &Session| {
        s.race()
            .is_some_and(|race| race.progress.finish_time.is_some())
    };
    for _ in 0..10 * 60 {
        if finished(&s) {
            break;
        }
        s.frame(&[Driving::held(open_pod_physics::Input::ACCELERATE)], FRAME);
    }
    assert!(finished(&s), "the line was not crossed");
    assert!(!s.race_over(), "over at the finish");

    // The lap entered the race's records at the line, the first one: a new record, the HUD's
    // best lap.
    let lap = s
        .race()
        .and_then(|race| race.progress.lap_times.last().copied());
    assert_eq!(s.records.laps.first().map(|best| best.lap), lap);
    // The last sector, the lap and the total took the empty tables' first places, live.
    let ann = || "Ann".to_owned();
    assert_eq!(
        s.take_new_bests(),
        [
            NewBest::Sector(ann()),
            NewBest::Lap(ann()),
            NewBest::Session(ann()),
            NewBest::Total(ann()),
        ]
    );
    assert_eq!(s.hud_state(PLAYER).race.lap_record, lap);
    let total = s.race().and_then(|race| race.progress.finish_time);
    assert_eq!(s.hud_state(PLAYER).race.total_record, total);
    let last = s
        .records
        .sectors
        .len()
        .min(s.race().map_or(0, Race::sectors))
        - 1;
    assert!(s.hud_state(PLAYER).race.sector_records[last].is_some());

    let heading = s.cars[PLAYER].rot[0];
    for _ in 0..3 * 60 {
        s.frame(&[], FRAME);
    }
    let car = &s.cars[PLAYER];
    assert!(car.rot[0].dot(heading) > Fixed::from_f32(0.9), "turned");
    // 3 s of race time after the finish the race is left.
    for _ in 0..30 {
        s.frame(&[], FRAME);
    }
    assert!(s.race_over(), "not over 3.5 s after the finish");

    // The results: the player's finished row, the best lap, the total entered.
    let results = s.results();
    let row = results.rows.iter().find(|row| row.player).expect("player");
    assert_eq!(row.name, "Ann");
    let open_pod_menu::Finish::Finished(total) = row.finish else {
        panic!("not finished");
    };
    assert_eq!(results.records, [("Ann".to_owned(), total)]);
    assert!(results.best_lap.is_some() || results.player_best.is_none());
}

/// `Fin Course` puts a computer driver at a human's wheel, `Fin Dep L` takes it away.
#[test]
fn hand_over_switches_the_driver() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &[],
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        crate::race_start::Run::race(3),
    )
    .expect("session");

    // Without driving lines there is no one to hand over to.
    s.hand_over(PLAYER, Controller::Computer);
    assert!(s.humans[PLAYER].pilot.is_none());

    assert!(s.engage_autopilot(&track, Difficulty::Normal));
    s.hand_over(PLAYER, Controller::Human);
    assert!(s.humans[PLAYER].pilot.is_none());
    s.hand_over(PLAYER, Controller::Computer);
    assert!(s.humans[PLAYER].pilot.is_some());
}

/// The autopilot drives the player along the line: a lap of BELTANE alone, which takes the
/// track's best lap.
#[test]
fn the_autopilot_drives_a_lap() {
    const MOST_FRAMES: usize = 150 * 60;

    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &[],
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        crate::race_start::Run::race(3),
    )
    .expect("session");
    assert!(s.engage_autopilot(&track, Difficulty::Normal));
    s.start_at_once();

    let lapped = |s: &Session| s.race().is_some_and(|r| !r.progress.lap_times.is_empty());
    for _ in 0..MOST_FRAMES {
        if lapped(&s) {
            break;
        }
        s.frame(&[], FRAME);
    }
    assert!(lapped(&s), "no lap in {} s", MOST_FRAMES / 60);
    assert!(
        s.take_new_bests()
            .contains(&NewBest::Lap(s.humans[PLAYER].name.clone()))
    );
    assert!(s.hud_state(PLAYER).race.lap_record.is_some());
}

/// The autopilot waits for "GO!" and then drives off forward: the countdown holds its
/// throttle, and its standstill is not taken for being stuck, as for the computer drivers.
#[test]
fn the_autopilot_drives_off_forward_after_the_countdown() {
    /// Frames after "GO!": past the stuck time and a reverse's start.
    const AFTER_GO: usize = 4 * 60;

    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let session = || {
        crate::race_start::start_session(
            &track,
            &[player],
            &[],
            Difficulty::Easy,
            open_pod_physics::DamageMode::Off,
            crate::race_start::Run::race(1),
        )
        .expect("session")
    };
    // How far a car goes in the countdown: it settles on its wheels, nothing more.
    let countdown_drift = |s: &mut Session| {
        let start = s.cars[PLAYER].parts[open_pod_physics::CHASSIS].pos;
        while s.start.counting_down() {
            s.frame(&[], FRAME);
        }
        (s.cars[PLAYER].parts[open_pod_physics::CHASSIS].pos - start).length()
    };

    let settled = countdown_drift(&mut session());
    let mut s = session();
    assert!(s.engage_autopilot(&track, Difficulty::Easy));
    // As a computer driver's, its gear may show reverse while it waits: the hold keeps it.
    let moved = countdown_drift(&mut s);
    // Its steered wheels may shift it a little; a reverse ran off 23 units.
    let most = Fixed::ONE / Fixed::from_int(10);
    assert!(
        (moved - settled).abs() < most,
        "the autopilot moved {moved:?} in the countdown, an idle car {settled:?}"
    );
    for _ in 0..AFTER_GO {
        s.frame(&[], FRAME);
        let car = &s.cars[PLAYER];
        assert_ne!(car.gear, Gear::Reverse, "reversing at tick {}", s.ticks);
    }
    let car = &s.cars[PLAYER];
    assert!(car.vel.dot(car.rot[0]) > Fixed::ZERO, "not driving forward");
}

/// A ghost run records the player at 10 frames a second; replayed, the ghost drives the same
/// path from the line on, between the frames blended.
#[test]
fn a_recorded_run_replays_as_a_ghost() {
    const SECONDS: usize = 12;
    // The last 0.1 s lies past the recording's last frame, where the ghost stops.
    const LAST_FRAME_TICKS: usize = 6;
    use open_pod_menu::GhostChoice;

    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let session = |ghosts: &[(
        open_pod_formats::sequence::Sequence,
        open_pod_formats::car::Car,
    )]| {
        let mut s = crate::race_start::start_session(
            &track,
            &[player],
            &[],
            Difficulty::Normal,
            open_pod_physics::DamageMode::Off,
            crate::race_start::Run {
                kind: RunKind::TimeAttack,
                laps: 3,
                play: crate::race_start::Play::Alone,
            },
        )
        .expect("session");
        let mut setup = crate::tests::setup(crate::RaceMode::Race, RunKind::TimeAttack);
        setup.car = "AV1".into();
        setup.ghosts = GhostChoice::Ranks(Vec::new());
        s.ghosts = crate::ghosts::Ghosts::start(
            ghosts,
            &setup,
            Difficulty::Normal,
            open_pod_physics::DamageMode::Off,
        );
        s
    };

    let lap = |s: &Session| s.race().map_or(0, |race| race.progress.lap);
    let mut s = session(&[]);
    assert!(s.engage_autopilot(&track, Difficulty::Normal));
    let mut path = Vec::new();
    for _ in 0..SECONDS * 60 {
        s.frame(&[], FRAME);
        if lap(&s) > 0 {
            path.push(s.cars[PLAYER].pos);
        }
    }
    let run = s.ghosts.finish(None).expect("recording");
    assert!(
        run.frame_count() >= SECONDS * 10 - 2,
        "{}",
        run.frame_count()
    );

    // The same drive again: from the player's line crossing the ghost runs beside it.
    let mut s = session(&[(run, car.clone())]);
    assert!(s.engage_autopilot(&track, Difficulty::Normal));
    while lap(&s) == 0 {
        s.frame(&[], FRAME);
    }
    let mut worst = Fixed::ZERO;
    for &at in &path[..path.len() - LAST_FRAME_TICKS] {
        let ghost = s.ghosts.cars[0].car().pos;
        worst = worst.max((ghost - at).length());
        s.frame(&[], FRAME);
    }
    let travelled = (path[path.len() - 1] - path[0]).length();
    assert!(travelled > Fixed::from_int(50), "travelled {travelled:?}");
    assert!(worst < Fixed::from_int(3), "worst {worst:?}");
}

/// The test drive: the TEST track has no beacons and no driving lines. The race starts at once
/// (no countdown), its clock runs, and the position is not shown.
#[test]
fn a_test_drive_starts_at_once_with_the_clock_running() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, "TEST");
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &[],
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.start_at_once();
    assert!(s.humans[PLAYER].race.is_none());
    assert_eq!(s.hud_state(PLAYER).countdown, None);
    assert!(!s.cars[PLAYER].is_held());

    for _ in 0..60 {
        s.frame(&[], FRAME);
    }
    let race = s.hud_state(PLAYER).race;
    assert!(race.clock > Fixed::from_f32(0.9), "clock {:?}", race.clock);
    assert_eq!(race.driving_lines, open_pod_hud::DrivingLines::Absent);
}

/// Time Attack asks for its gap at each checkpoint, not at the start's line, and compares with
/// the best race's sectors.
#[test]
fn time_attack_gives_the_gap_at_each_checkpoint() {
    const MOST_FRAMES: usize = 60 * 60;
    use open_pod_data::RecordTable;

    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let mut s = crate::race_start::start_session(
        &track,
        &[player],
        &[],
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        crate::race_start::Run {
            kind: RunKind::TimeAttack,
            laps: 3,
            play: crate::race_start::Play::Alone,
        },
    )
    .expect("session");
    s.records = data
        .load_records("BELTANE", RecordTable::TimeAttack)
        .expect("records")
        .expect("BELTANE.BRT");
    assert!(s.engage_autopilot(&track, Difficulty::Normal));

    let sector = |s: &Session| s.race().map_or(0, |r| r.progress.sector);
    for _ in 0..MOST_FRAMES {
        s.frame(&[], FRAME);
        if sector(&s) > 0 {
            break;
        }
        assert_eq!(
            s.take_gap_requests(PLAYER),
            GapRequests::default(),
            "before a checkpoint"
        );
    }
    assert_eq!(sector(&s), 1, "no checkpoint");
    assert_eq!(
        s.take_gap_requests(PLAYER),
        GapRequests {
            ahead: true,
            behind: false
        }
    );
    let crossed = s.race().expect("race").progress.sector_start;
    let expected = crossed - s.records.best_race_splits[0][0];
    let gap = s.hud_state(PLAYER).race.gap_ahead.expect("gap");
    assert_eq!(gap.time, expected);
    assert_ne!(gap.time, Fixed::ZERO);
}

/// Time Attack runs alone from grid slot 7, at once, timed from the line.
#[test]
fn a_time_attack_starts_alone_from_slot_seven() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let player = crate::race_start::Player {
        car: &car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let s = crate::race_start::start_session(
        &track,
        &[player],
        &[],
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        crate::race_start::Run {
            kind: RunKind::TimeAttack,
            laps: 3,
            play: crate::race_start::Play::Alone,
        },
    )
    .expect("session");
    // No countdown: the clock starts at the line.
    assert_eq!(s.hud_state(PLAYER).countdown, None);
    assert!(!s.cars[PLAYER].is_held());
    // Above its slot, at the slot's place.
    let (at, slot) = (s.cars[PLAYER].pos, track.forward.grid[7].position);
    assert_eq!((at.x, at.y), (slot.x, slot.y));
    let race = s.race().expect("race");
    assert_eq!(race.kind(), RunKind::TimeAttack);
    assert_eq!(race.laps(), 3);
    // On Normal too, the full top speed.
    let hard = open_pod_physics::Setup::generate(&car.params, &car.settings, Difficulty::Hard);
    assert_eq!(s.cars[PLAYER].ratio[6], hard.ratios[5]);
}

/// The countdown runs on ticks: "GO!" frees the car on tick 330.
#[test]
fn the_countdown_holds_the_car_until_go() {
    let mut s = session();
    s.cars[PLAYER].hold_for_countdown();
    let shown = |s: &Session| s.hud_state(PLAYER).countdown;
    (0..61).for_each(|_| s.tick_countdown());
    assert_eq!(shown(&s), Some(open_pod_hud::Countdown::Number(4)));
    (61..329).for_each(|_| s.tick_countdown());
    assert!(s.cars[PLAYER].is_held());
    assert_eq!(shown(&s), None, "no 0 in the last half second");

    s.tick_countdown();
    assert!(!s.cars[PLAYER].is_held());
    assert!(!s.start.counting_down());
    assert_eq!(shown(&s), Some(open_pod_hud::Countdown::Go));
}

#[test]
fn the_display_blends_between_the_last_two_ticks() {
    let s = session();
    // Half a tick pending: halfway from the older to the newer view.
    let mut clock = FrameClock::default();
    assert_eq!(clock.advance(0), 0);
    let view = &s.viewers[PLAYER].view;
    assert_eq!(view.0.lerp(&view.1, 0.5).pos, Vec3::new(0.5, 0.0, 0.0));
}

/// Two humans on BELTANE, AV1 and SABER, with as many computer drivers as fit.
pub(crate) fn two_humans() -> Option<(Session, Track)> {
    two_humans_on(None)
}

/// Two humans and six computer drivers, on `places` (by racer) or the usual grid.
fn two_humans_on(places: Option<&[usize]>) -> Option<(Session, Track)> {
    let data = crate::fixtures::game_data()?;
    let first = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
    let second = crate::fixtures::car(&data, "SABER");
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Normal,
        &["AV1", "SABER"],
        usize::MAX,
    )
    .expect("rivals");
    let player = |car| crate::race_start::Player {
        car,
        settings: &car.settings,
        gearbox: open_pod_physics::Gearbox::Automatic,
    };
    let run = crate::race_start::Run::race(1);
    let humans = [player(&first), player(&second)];
    let usual = crate::grid::standard(run.kind, humans.len(), rivals.len());
    let s = crate::race_start::start_session_on(
        &track,
        crate::race_start::Field {
            humans: &humans,
            rivals: &rivals,
            places: places.unwrap_or(&usual),
        },
        Difficulty::Normal,
        open_pod_physics::DamageMode::Off,
        run,
    )
    .expect("session");
    Some((s, track))
}

/// A shortcut reveal is race state: the checksum tells it, a rollback takes it back.
#[test]
fn a_rollback_takes_a_reveal_back() {
    use open_pod_physics::{BeaconCrossing, CrossingDirection, Racer, RacerKind};
    let (Some(data), Some((mut session, _))) = (crate::fixtures::game_data(), two_humans()) else {
        eprintln!("no game data: skipped");
        return;
    };
    // CANYON's beacon 8 runs `Pistes cachees` forward.
    let canyon = Script::new(&crate::fixtures::track(&data, "CANYON"));
    let mut revealed = ScriptState::new(&canyon);
    let crossing = BeaconCrossing {
        beacon: 8,
        direction: CrossingDirection::Forward,
    };
    let racer = Racer {
        kind: RacerKind::Computer,
        lap: 1,
    };
    let _ = canyon.crossing(crossing, racer, &mut revealed);
    assert_eq!(revealed.shortcut_reveals(), 1);

    let saved = session.snapshot();
    let before = session.checksum();
    session.script_state = revealed;
    assert_ne!(session.checksum(), before);

    session.restore(&saved);
    assert_eq!(session.script_state.shortcut_reveals(), 0);
    assert_eq!(session.checksum(), before);
}

/// A car put back on the track takes its watchers' views behind it at once, as the game's
/// put-back resets player 1's and 2's view: no glide from where they were.
#[test]
fn a_put_back_cuts_the_view_behind_the_car() {
    use open_pod_math::Fixed;
    use open_pod_physics::Input;
    let Some((mut session, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    let driving = [Driving::held(Input::ACCELERATE); 2];
    for _ in 0..300 {
        session.step_tick(&driving, &[], TickRun::First);
    }
    // A view left ahead of the car, as after a spin or a fall.
    let car = &session.cars[PLAYER];
    let ahead =
        car.pos + car.rot[0].scale(Fixed::from_int(10)) + car.rot[2].scale(Fixed::from_int(3));
    session.viewers[PLAYER].camera.pose.pos = ahead;

    session.respawn(PLAYER);
    session.step_tick(&driving, &[], TickRun::First);
    let car = &session.cars[PLAYER];
    let gap = session.viewers[PLAYER].camera.pose.pos - car.pos;
    assert!(gap.dot(car.rot[0]) < Fixed::ZERO, "{gap:?}");
}

/// The least difference, anywhere in the simulation, changes the checksum: machines out of step
/// are told at once. The scripts: `a_rollback_takes_a_reveal_back`.
#[test]
fn the_least_difference_changes_the_checksum() {
    /// A change of one unit, and its name.
    type Change = (&'static str, fn(&mut Session));
    let changes: [Change; 6] = [
        ("a car's place", |s| s.cars[7].pos.x += Fixed::from_raw(1)),
        ("a wheel's speed", |s| {
            s.cars[0].parts[3].vel.z += Fixed::from_raw(1);
        }),
        // BELTANE has no objects: one slot more.
        ("an object", |s| s.decorations.objects.moving.push(true)),
        ("the order", |s| s.ranking = Ranking::new(s.cars.len())),
        ("the race time", |s| s.race_time += Fixed::from_raw(1)),
        ("the tick", |s| s.ticks += 1),
    ];
    let Some((mut session, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    let saved = session.snapshot();
    let before = session.checksum();
    for (name, change) in changes {
        change(&mut session);
        assert_ne!(session.checksum(), before, "{name}");
        session.restore(&saved);
        assert_eq!(session.checksum(), before, "{name}, taken back");
    }
}

/// A rollback's ground: the state saved, ticks run on wrong controls, the state restored
/// and the ticks resimulated on the right ones give the race of the right ones. What the
/// resimulated ticks tell is dropped: their first run told it.
#[test]
fn a_restored_race_runs_on_as_never_left() {
    use open_pod_physics::Input;
    let (Some((mut a, _)), Some((mut b, _))) = (two_humans(), two_humans()) else {
        eprintln!("no game data: skipped");
        return;
    };
    let right = [
        Driving::held(Input::ACCELERATE | Input::LEFT),
        Driving::held(Input::ACCELERATE),
    ];
    let wrong = [right[0], Driving::held(Input::BRAKE | Input::RIGHT)];
    for _ in 0..600 {
        a.step_tick(&right, &[], TickRun::First);
        b.step_tick(&right, &[], TickRun::First);
    }

    let saved = a.snapshot();
    for _ in 0..30 {
        a.step_tick(&wrong, &[], TickRun::First);
        b.step_tick(&right, &[], TickRun::First);
    }
    assert_ne!(a.checksum(), b.checksum());
    a.humans[PLAYER].announcements = vec![RaceMessage::Lap(9)];
    a.notices = vec![Notice::Left(vec!["X".into()])];

    a.restore(&saved);
    for _ in 0..30 {
        a.step_tick(&right, &[], TickRun::Resimulated);
    }
    assert_eq!(a.checksum(), b.checksum());
    assert_eq!(a.ticks, b.ticks);
    assert_eq!(a.humans[PLAYER].announcements, [RaceMessage::Lap(9)]);
    assert_eq!(a.notices, [Notice::Left(vec!["X".into()])]);
    assert_eq!(saved.checksum(), {
        let mut c = two_humans().expect("data").0;
        for _ in 0..600 {
            c.step_tick(&right, &[], TickRun::First);
        }
        c.checksum()
    });
}

/// The computer drivers' trails lie where their cars would lay them, and the race never sees them:
/// not its checksum, and a rollback lays none twice.
#[test]
fn the_computer_drivers_trails_are_the_displays_only() {
    use crate::trails::{VisibleTrails, mark_quads, smoke_quads};
    use open_pod_physics::{Input, SkidMarks, TyreSmoke};
    /// The followed marks may miss a tick's last corrections of the car, in world units.
    const TOLERANCE: f32 = 0.1;
    let (Some(data), Some((mut a, _)), Some((mut b, _))) =
        (crate::fixtures::game_data(), two_humans(), two_humans())
    else {
        eprintln!("no game data: skipped");
        return;
    };
    let widths = open_pod_physics::wheel_half_widths(
        &crate::fixtures::car(&data, crate::fixtures::TEST_CAR).models,
    );
    let rivals = a.rivals.len();
    a.trail_rivals(std::iter::repeat_n(widths, rivals));
    b.trail_rivals(std::iter::empty());

    // The same trails laid by the physics, on cars of a third race.
    let mut c = two_humans().expect("data").0;
    for car in &mut c.cars[2..] {
        car.skid_marks = Some(SkidMarks::new(widths));
        car.smoke = Some(TyreSmoke::new());
    }

    let driving = [Driving::held(Input::ACCELERATE); 2];
    let (mut marked, mut smoked) = (0, 0);
    for tick in 0..1500 {
        for session in [&mut a, &mut b, &mut c] {
            session.step_tick(&driving, &[], TickRun::First);
        }

        // A rollback of the tick just run.
        if tick % 100 == 0 {
            let saved = a.snapshot();
            a.step_tick(&driving, &[], TickRun::First);
            let owned = |t: VisibleTrails<'_>| {
                let marks: Vec<_> = t.marks.into_iter().flat_map(mark_quads).collect();
                let smoke: Vec<_> = t.smoke.into_iter().flat_map(smoke_quads).collect();
                (marks, smoke)
            };
            let shown: Vec<_> = a.trails().skip(2).map(owned).collect();
            a.restore(&saved);
            a.step_tick(&driving, &[], TickRun::Resimulated);
            assert!(
                shown.into_iter().eq(a.trails().skip(2).map(owned)),
                "laid twice at {tick}"
            );
            b.step_tick(&driving, &[], TickRun::First);
            c.step_tick(&driving, &[], TickRun::First);
        }

        for shown in a.trails().skip(2) {
            marked += usize::from(shown.marks.is_some());
            smoked += usize::from(shown.smoke.is_some());
        }
    }
    assert!(marked > 0 && smoked > 0, "{marked} {smoked}");
    assert_eq!(a.checksum(), b.checksum());

    // One more tick shows the state `c` has now. A quad may close a tick apart, so corners are
    // matched by place, not by index.
    a.step_tick(&driving, &[], TickRun::First);
    let (mut corners, mut matched) = (0, 0);
    for (shown, car) in a.trails().skip(2).zip(&c.cars[2..]) {
        let laid: Vec<_> = car.skid_marks.iter().flat_map(mark_quads).collect();
        for corner in shown.marks.into_iter().flat_map(mark_quads).flatten() {
            let near = |other: &[f32; 3]| Vec3::from(corner).distance(Vec3::from(*other));
            corners += 1;
            matched += usize::from(laid.iter().flatten().any(|other| near(other) < TOLERANCE));
        }
    }
    assert!(matched * 100 >= corners * 95, "{matched} of {corners}");
}

/// Lockstep's ground: two races loaded apart and fed the same controls stay the same, tick
/// for tick, computer drivers, collisions and objects included.
#[test]
fn the_same_controls_give_the_same_race() {
    const TICKS: u32 = 10_000;
    let (Some((mut a, _)), Some((mut b, _))) = (two_humans(), two_humans()) else {
        eprintln!("no game data: skipped");
        return;
    };
    // Full throttle, weaving: some seconds left, some right, some straight.
    let driving = |tick: u32| {
        use open_pod_physics::Input;
        let phase = (tick / 90 % 3) as usize;
        [
            Driving::held(Input::ACCELERATE | [Input::LEFT, Input::RIGHT, Input::NONE][phase]),
            Driving::held(Input::ACCELERATE | [Input::RIGHT, Input::NONE, Input::LEFT][phase]),
        ]
    };
    while a.ticks < TICKS {
        let controls = driving(a.ticks);
        a.frame(&controls, FRAME);
        b.frame(&controls, FRAME);
        assert_eq!(a.ticks, b.ticks);
        // Once a second, as the network compares them.
        if a.ticks % 60 == 0 {
            assert_eq!(a.checksum(), b.checksum(), "apart at tick {}", a.ticks);
        }
    }
    assert!(!a.start.counting_down(), "the race started");

    // A computer driver a little off: the checksum sees it.
    b.cars[2].parts[CHASSIS].pos.x += Fixed::from_raw(1);
    assert_ne!(a.checksum(), b.checksum());
}

/// A network race: a retired human's race is over at once and ranks as `-------`; the first
/// finish leaves the others a minute.
#[test]
fn a_network_race_ends_a_minute_after_the_first_finish() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    s.ending = Ending::Network(None);
    s.start_at_once();
    s.retire(&[1]);
    assert!(s.humans[1].race.as_ref().is_some_and(|race| race.over));
    assert_eq!(s.notices, [Notice::Left(vec![s.humans[1].name.clone()])]);
    let ranked = s.hud_state(PLAYER).race.ranking;
    assert!(
        ranked
            .iter()
            .any(|racer| racer.number == 2 && racer.retired)
    );

    let neutral = [Driving::default(); 2];
    s.step_tick(&neutral, &[], TickRun::First);
    let race = s.humans[PLAYER].race.as_mut().expect("race");
    race.progress.finish_time = Some(race.clock);
    for _ in 0..59 * 60 {
        s.step_tick(&neutral, &[], TickRun::First);
    }
    assert!(!s.race_over(), "a minute not passed");
    for _ in 0..2 * 60 {
        s.step_tick(&neutral, &[], TickRun::First);
    }
    assert!(s.race_over());
}

/// A network race's results tint only the humans viewed here.
#[test]
fn network_results_tint_this_machines_humans() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    s.show(&[1]);
    let tinted: Vec<usize> = (s.results().rows.iter())
        .filter(|row| row.player)
        .map(|row| row.racer)
        .collect();
    assert_eq!(tinted, [1]);
}

/// Two humans leave six computer drivers (`8 − humans`) and start behind them, human `i` on
/// slot `rivals + i`.
#[test]
fn two_humans_start_behind_the_computer_drivers() {
    let Some((s, track)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    assert_eq!((s.humans.len(), s.rivals.len(), s.cars.len()), (2, 6, 8));
    assert_eq!(s.ranking.order(), [2, 3, 4, 5, 6, 7, 0, 1]);
    for (human, slot) in [(0, 6), (1, 7)] {
        let (at, slot) = (s.cars[human].pos, track.forward.grid[slot].position);
        assert_eq!((at.x, at.y), (slot.x, slot.y), "human {human}");
        assert!(s.humans[human].race.is_some());
    }
}

/// A championship race after the first: every racer on its slot, ranked by it.
#[test]
fn every_racer_starts_on_its_slot() {
    let places = [1, 0, 7, 6, 5, 4, 3, 2];
    let Some((s, track)) = two_humans_on(Some(&places)) else {
        eprintln!("no game data: skipped");
        return;
    };
    assert_eq!(s.ranking.order(), [1, 0, 7, 6, 5, 4, 3, 2]);
    for (racer, &slot) in places.iter().enumerate() {
        let (at, slot) = (s.cars[racer].pos, track.forward.grid[slot].position);
        assert_eq!((at.x, at.y), (slot.x, slot.y), "racer {racer}");
    }
}

/// Ctrl+E: the view watches the next racer, round to its own; its camera follows that
/// car.
#[test]
fn a_view_watches_the_next_racer() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    // Racer 2 is the first computer driver, on the grid's first slot.
    for _ in 0..2 {
        s.watch_next(0, ViewSwitch::ByCar);
    }
    assert_eq!(s.watched(0), 2);
    let neutral = [Driving::default(); 2];
    for _ in 0..60 {
        s.step_tick(&neutral, &[], TickRun::First);
    }
    let from = |racer: usize| (s.camera(0).pose.pos - s.cars[racer].pos).length();
    assert!(from(2) < from(0), "{:?} {:?}", from(2), from(0));
    for _ in 0..6 {
        s.watch_next(0, ViewSwitch::Direct);
    }
    assert_eq!(s.watched(0), 0);
}

/// A view's HUD shows the racer it watches: the first computer driver starts first.
#[test]
fn the_hud_shows_the_watched_racer() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    assert_eq!(s.view_hud_state(0).race.rank, 7);
    for _ in 0..2 {
        s.watch_next(0, ViewSwitch::ByCar);
    }
    assert_eq!(s.view_hud_state(0).race.rank, 1);
}

/// Ctrl+F / V / G / B move a lone view's camera every tick; two views' not.
#[test]
fn the_camera_keys_move_a_lone_view_per_tick() {
    const TICKS: i32 = 10;
    let step = Fixed::from_raw(3276);
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    let neutral = [Driving::default(); 2];
    let before = s.camera(0).distance();
    s.nudge = (step, Fixed::ZERO);
    s.step_tick(&neutral, &[], TickRun::First);
    assert_eq!(s.camera(0).distance(), before, "two views");

    s.show(&[0]);
    for _ in 0..TICKS {
        s.step_tick(&neutral, &[], TickRun::First);
    }
    assert_eq!(
        s.camera(0).distance(),
        before + step * Fixed::from_int(TICKS)
    );
}

/// Each human drives with their own controls.
#[test]
fn each_human_drives_their_car() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    s.start_at_once();
    let start = [s.cars[0].pos, s.cars[1].pos];
    // Player 2 starts behind: player 1 drives off, away from it. The grid slopes: player
    // 2 brakes, or the car would roll.
    let driving = [
        Driving::held(open_pod_physics::Input::ACCELERATE),
        Driving::held(open_pod_physics::Input::BRAKE),
    ];
    for _ in 0..2 * 60 {
        s.frame(&driving, FRAME);
    }
    // On the ground plane: a car settles onto the road at the start.
    let moved = |human: usize| {
        let by = s.cars[human].pos - start[human];
        FixedVec3::new(by.x, by.y, Fixed::ZERO).length()
    };
    assert!(
        moved(0) > Fixed::from_int(5),
        "player 1 moved {:?}",
        moved(0)
    );
    assert!(moved(1) < Fixed::ONE, "player 2 moved {:?}", moved(1));
}

/// The race is over once every human's is (all humans finished, then 3 s); the results mark
/// both humans' rows.
#[test]
fn the_race_is_over_when_both_humans_are_done() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    let over = |s: &mut Session, human: usize| {
        s.humans[human].race.as_mut().expect("race").over = true;
    };
    over(&mut s, 0);
    assert!(!s.race_over());
    over(&mut s, 1);
    assert!(s.race_over());

    let humans: Vec<usize> = s
        .results()
        .rows
        .iter()
        .filter(|row| row.player)
        .map(|row| row.racer)
        .collect();
    assert_eq!(humans, [0, 1]);
}

/// The results name player 2 with their best lap; the race's best is player 1's only if they
/// drove it.
#[test]
fn the_results_hold_player_two() {
    let Some((mut s, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    let lap = Fixed::from_int(40);
    s.humans[1].name = "Second".to_owned();
    s.humans[1].race.as_mut().expect("race").best_lap = Some(lap);

    let results = s.results();
    let second = results.second.expect("player 2");
    assert_eq!(
        (second.name.as_str(), second.best_lap),
        ("Second", Some(lap))
    );
    let best = results.best_lap.expect("best lap");
    assert_eq!((best.name.as_str(), best.player), ("Second", false));
}

/// Another racer for a view leaves its camera where it was, as the game's `set_view_car`: the
/// chase swings round to the new car from there.
#[test]
fn a_new_racer_keeps_the_camera_where_it_was() {
    let Some((mut s, _)) = two_humans() else {
        return;
    };
    let before = s.camera(0).pose;
    s.watch_racer(0, 1, ViewSwitch::ByCar);
    assert_eq!(s.watched(0), 1);
    assert_eq!(s.camera(0).pose, before);
}

/// The demo's race: computer drivers only, a view of nobody's watching one of them.
#[test]
fn the_countdown_holds_the_drivers_out_of_reverse() {
    // The countdown's 5.5 s, less a little.
    const HELD_TICKS: usize = 320;

    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Easy,
        &[],
        3,
    )
    .expect("rivals");
    let mut s = crate::race_start::start_session(
        &track,
        &[],
        &rivals,
        Difficulty::Easy,
        open_pod_physics::DamageMode::Local,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.watch(0);

    for tick in 0..HELD_TICKS {
        s.step_tick(&[], &[], TickRun::First);
        assert!(
            s.start.counting_down(),
            "the countdown ended at tick {tick}"
        );
        assert!(
            s.cars.iter().all(|car| car.gear != Gear::Reverse),
            "a held car reversed at tick {tick}"
        );
    }
}

#[test]
fn a_race_without_humans_runs_on_its_computer_drivers() {
    let Some(data) = crate::fixtures::game_data() else {
        return;
    };
    let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
    let (rivals, _) = crate::race_start::load_rivals(
        &data,
        open_pod_menu::Style::Voodoo,
        &track,
        Difficulty::Easy,
        &[],
        3,
    )
    .expect("rivals");
    let mut s = crate::race_start::start_session(
        &track,
        &[],
        &rivals,
        Difficulty::Easy,
        open_pod_physics::DamageMode::Local,
        crate::race_start::Run::race(1),
    )
    .expect("session");
    s.watch(1);
    let start: Vec<FixedVec3> = s.cars.iter().map(|car| car.pos).collect();

    s.go();
    for _ in 0..300 {
        s.step_tick(&[], &[], TickRun::First);
    }

    assert_eq!(s.locals(), Vec::<usize>::new());
    assert_eq!(s.cars.len(), 3);
    for (car, start) in s.cars.iter().zip(start) {
        assert!(
            (car.pos - start).length() > Fixed::from_int(10),
            "a car stood"
        );
    }
    assert_eq!(s.watched(0), 1);
    let gap = (s.camera(0).pose.pos - s.cars[1].pos).length();
    assert!(gap < Fixed::from_int(30), "camera {gap:?} from the car");
    assert!(!s.race_over());
}

#[test]
fn gears_have_their_names() {
    let mut s = session();
    assert_eq!(s.gear_name(), "N");
    s.cars[PLAYER].gear = Gear::Forward(3);
    assert_eq!(s.gear_name(), "3");
    s.cars[PLAYER].gear = Gear::Reverse;
    assert_eq!(s.gear_name(), "R");
}

/// The humans' cars steered into each other rumble; a rollback runs those ticks again, silent:
/// their rumble came with their first run.
#[test]
fn resimulated_ticks_do_not_rumble_again() {
    use open_pod_physics::Input;
    const TICKS: usize = 600;
    let Some((mut session, _)) = two_humans() else {
        eprintln!("no game data: skipped");
        return;
    };
    let into_each_other = [
        Driving::held(Input::ACCELERATE | Input::LEFT),
        Driving::held(Input::ACCELERATE | Input::RIGHT),
    ];
    let saved = session.snapshot();
    for _ in 0..TICKS {
        session.step_tick(&into_each_other, &[], TickRun::First);
    }
    let first = session.rumble.drain().count();
    assert!(first > 0, "no rumble");

    session.restore(&saved);
    for _ in 0..TICKS {
        session.step_tick(&into_each_other, &[], TickRun::Resimulated);
    }
    assert_eq!(session.rumble.drain().count(), 0);
}

/// Long enough for some wrong-way checks: 5 s.
const CHECKED_TICKS: usize = 5 * 60;

/// The wrong-way check runs for the humans only, as the game's: a computer driver's car never
/// moves its check position.
#[test]
fn only_the_humans_are_checked() {
    let Some(mut s) = race_with_rivals() else {
        return;
    };
    let start: Vec<FixedVec3> = s.cars.iter().map(Car::graph_checked_at).collect();
    let driving = [Driving::held(open_pod_physics::Input::ACCELERATE)];
    for _ in 0..CHECKED_TICKS {
        s.step_tick(&driving, &[], TickRun::First);
    }
    let humans = s.humans.len();
    assert_ne!(s.cars[PLAYER].graph_checked_at(), start[PLAYER]);
    for (car, start) in s.cars.iter().zip(start).skip(humans) {
        assert_eq!(car.graph_checked_at(), start);
    }
}

/// The check runs after the whole step, as the game's after its frame: it reads the car where
/// the collisions left it.
#[test]
fn a_check_reads_the_car_after_the_collisions() {
    let Some((mut s, _)) = two_humans() else {
        return;
    };
    let driving = [Driving::held(open_pod_physics::Input::ACCELERATE); 2];
    for _ in 0..CHECKED_TICKS {
        s.step_tick(&driving, &[], TickRun::First);
    }

    // A check due, with the other human's car in the way.
    let ahead = s.cars[PLAYER].rot[0].scale(Fixed::from_int(20));
    let other = s.humans.len() - 1;
    s.cars[PLAYER].pos += ahead;
    s.cars[other].pos = s.cars[PLAYER].pos;
    s.step_tick(&driving, &[], TickRun::First);
    assert_eq!(s.cars[PLAYER].graph_checked_at(), s.cars[PLAYER].pos);
}

/// A human's car under a pilot is still checked, as the game checks the humans' racers.
#[test]
fn a_pilot_at_the_wheel_is_still_checked() {
    let Some(mut s) = race_with_rivals() else {
        return;
    };
    s.hand_over(PLAYER, Controller::Computer);
    assert!(s.humans[PLAYER].pilot.is_some());
    let start = s.cars[PLAYER].graph_checked_at();
    for _ in 0..CHECKED_TICKS {
        s.step_tick(&[Driving::default()], &[], TickRun::First);
    }
    assert_ne!(s.cars[PLAYER].graph_checked_at(), start);
}
