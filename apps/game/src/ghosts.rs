// SPDX-License-Identifier: GPL-3.0-or-later
//! A ghost run's ghosts and recording (§5): the chosen runs played back beside the player, the
//! player's run recorded at 10 frames a second.
//!
//! ```text
//! tick ─ recorder ◀── the player's place and wheels
//!      └ each ghost: replay advanced ─▶ its car placed ─▶ its pose
//! ```

use anyhow::Result;
use open_pod_data::{DirSource, GameData, OWN_GHOST, TrackRef};
use open_pod_formats::sequence::{Sequence, TIMED_LAPS, TIMED_SECTORS, Times};
use open_pod_hud::ModeWord;
use open_pod_math::Fixed;
use open_pod_menu::{GhostChoice, GhostTimes, OwnGhost};
use open_pod_mesh::CarPose;
use open_pod_physics::{
    Car, DamageMode, Difficulty, GhostFrame, GhostRecorder, GhostReplay, Progress, RunKind,
    RunTimes, WHEELS,
};

use crate::RaceSetup;

/// The info's track: the port does not number tracks as the game.
const TRACK_UNKNOWN: u32 = 0;

/// A ghost: its recording and the car it moves.
pub(crate) struct GhostCar {
    replay: GhostReplay,
    car: Car,
    /// The last two ticks' poses.
    pose: (CarPose, CarPose),
}

impl GhostCar {
    /// A ghost of a recording, driving a car built for it; `None` if the recording is none.
    pub(crate) fn new(sequence: Sequence, car: Car) -> Option<Self> {
        let mut replay = GhostReplay::new(sequence).ok()?;
        let mut car = car;
        let frame = replay.advance(Fixed::ZERO);
        car.place_ghost(&frame);
        let pose = ghost_pose(&car, frame.wheels.spin.to_f32());
        Some(Self {
            replay,
            car,
            pose: (pose, pose),
        })
    }

    /// Its run's lap and sector times, as its file keeps them.
    pub(crate) fn times(&self) -> Option<GhostTimes> {
        let times = self.replay.sequence().info.times?;
        Some(GhostTimes {
            lap_times: times.laps[1..].to_vec(),
            splits: times.splits.iter().map(|lap| lap.to_vec()).collect(),
        })
    }

    /// Its run's laps and sectors as the gaps compare with them.
    pub(crate) fn run_times(&self) -> Option<RunTimes> {
        let times = self.replay.sequence().info.times?;
        Some(RunTimes {
            laps: times.laps[1..].to_vec(),
            splits: times.splits.iter().map(|lap| lap.to_vec()).collect(),
        })
    }

    /// Its pose as of the newest tick.
    pub(crate) fn latest_pose(&self) -> CarPose {
        self.pose.1
    }

    /// Its car, as placed.
    pub(crate) fn car(&self) -> &Car {
        &self.car
    }

    fn step(&mut self, dt: Fixed) {
        let frame = self.replay.advance(dt);
        self.car.place_ghost(&frame);
        let spin = frame.wheels.spin.to_f32();
        self.pose = (self.pose.1, ghost_pose(&self.car, spin));
    }
}

/// A ghost's pose: no shadow, every wheel at the recording's turn.
fn ghost_pose(car: &Car, spin: f32) -> CarPose {
    crate::session::shadowless_pose(car, &[spin; WHEELS])
}

/// The ghosts of a run and its recording.
#[derive(Default)]
pub(crate) struct Ghosts {
    pub(crate) cars: Vec<GhostCar>,
    recorder: Option<GhostRecorder>,
}

impl Ghosts {
    /// A run's ghosts, each on a car of its own, and, in a ghost run, its recording.
    pub(crate) fn start(
        runs: &[(Sequence, open_pod_formats::car::Car)],
        setup: &RaceSetup,
        difficulty: Difficulty,
        damage: DamageMode,
    ) -> Self {
        let cars = runs
            .iter()
            .filter_map(|(run, data)| {
                let car = crate::race_start::race_car(data, &data.settings, difficulty, damage);
                GhostCar::new(run.clone(), car)
            })
            .collect();
        let recorder = (setup.ghosts != GhostChoice::None)
            .then(|| GhostRecorder::new(&setup.car, &setup.player, TRACK_UNKNOWN));
        Self { cars, recorder }
    }

    /// A tick: the player's frame recorded, each ghost moved on. The ghosts wait on the line until
    /// the player crosses it.
    pub(crate) fn tick(&mut self, player: &Car, spin: f32, lap: u8, dt: Fixed) {
        if let Some(recorder) = &mut self.recorder {
            recorder.tick(&GhostFrame::of(player, Fixed::from_f32(spin)), lap, dt);
        }
        let step = if lap > 0 { dt } else { Fixed::ZERO };
        for ghost in &mut self.cars {
            ghost.step(step);
        }
    }

    /// A ghost run: the run is recorded, and its gaps are to the ghosts, if any.
    pub(crate) fn ghost_run(&self) -> bool {
        self.recorder.is_some()
    }

    /// The ghosts' poses between the last two ticks.
    pub(crate) fn poses(&self, blend: f32) -> impl Iterator<Item = CarPose> + '_ {
        self.cars
            .iter()
            .map(move |ghost| ghost.pose.0.lerp(&ghost.pose.1, blend))
    }

    /// The recording, with the run's times: its laps and splits, three laps of four sectors at
    /// most, and its total, 0 if unfinished.
    pub(crate) fn finish(&mut self, progress: Option<&Progress>) -> Option<Sequence> {
        let recorder = self.recorder.take()?;
        let mut times = Times::default();
        if let Some(p) = progress {
            for (lap, &time) in p.lap_times.iter().take(TIMED_LAPS).enumerate() {
                times.laps[lap + 1] = time;
            }
            for (lap, splits) in p.splits.iter().take(TIMED_LAPS).enumerate() {
                for (sector, &split) in splits.iter().take(TIMED_SECTORS).enumerate() {
                    times.splits[lap][sector] = split;
                }
            }
            times.total = p.finish_time.unwrap_or_default();
        }
        Some(recorder.finish(times))
    }
}

/// The runs a ghost run races, each with its car's data: the own ghost once it is kept, a new own
/// ghost's run none (the old one goes), else the chosen ranks. A run whose car is not found is left
/// out.
pub(crate) fn load(
    data: &GameData<DirSource>,
    style: open_pod_menu::Style,
    track: TrackRef<'_>,
    choice: &GhostChoice,
) -> Result<Vec<(Sequence, open_pod_formats::car::Car)>> {
    let runs: Vec<Sequence> = match choice {
        GhostChoice::None => Vec::new(),
        GhostChoice::Own(OwnGhost::First) => {
            data.remove_ghost(OWN_GHOST)?;
            Vec::new()
        }
        GhostChoice::Own(OwnGhost::Kept) => data.load_ghost(OWN_GHOST)?.into_iter().collect(),
        GhostChoice::Ranks(ranks) => {
            data.sort_track_ghosts(track)?;
            let mut runs = Vec::new();
            for &rank in ranks {
                runs.extend(data.load_ghost(&track.rank_name(rank))?);
            }
            runs
        }
    };
    let cars = data.cars(crate::look::variant(style))?;
    let mut loaded = Vec::new();
    for run in runs {
        let Some(stem) = run.info.racers.first().map(|racer| racer.car.clone()) else {
            continue;
        };
        match cars.iter().find(|c| c.id.eq_ignore_ascii_case(&stem)) {
            Some(entry) => loaded.push((run, crate::look::load_car(data, style, entry)?)),
            None => log::warn!("ghost car {stem} not found: ghost left out"),
        }
    }
    Ok(loaded)
}

/// The game-mode word the HUD's layout sees.
pub(crate) fn mode_word(kind: RunKind, choice: &GhostChoice) -> ModeWord {
    match (kind, choice) {
        (RunKind::Race, _) => ModeWord::SINGLE_RACE,
        (RunKind::FreePractice, _) => ModeWord::FREE_PRACTICE,
        (RunKind::TimeAttack, GhostChoice::None) => ModeWord::THREE_LAPS,
        (RunKind::TimeAttack, GhostChoice::Own(OwnGhost::First)) => ModeWord::OWN_GHOST_FIRST,
        (RunKind::TimeAttack, GhostChoice::Own(OwnGhost::Kept)) => ModeWord::OWN_GHOST,
        (RunKind::TimeAttack, GhostChoice::Ranks(_)) => ModeWord::TOP_5,
    }
}

/// The recorded run kept: as the own ghost in the own view, then among the track's five. Gives
/// whether it became the own ghost.
pub(crate) fn keep(
    data: &GameData<DirSource>,
    track: TrackRef<'_>,
    choice: &GhostChoice,
    run: Sequence,
) -> Result<bool> {
    let own = match choice {
        GhostChoice::Own(OwnGhost::First) => {
            data.keep_own_ghost(&run, open_pod_data::OwnGhost::First)?
        }
        GhostChoice::Own(OwnGhost::Kept) => {
            data.keep_own_ghost(&run, open_pod_data::OwnGhost::Kept)?
        }
        GhostChoice::None | GhostChoice::Ranks(_) => false,
    };
    if let Some(rank) = data.rank_ghost(track, run)? {
        log::info!("the run is ghost {rank} of {}", track.name);
    }
    Ok(own)
}

#[cfg(test)]
mod tests {
    use open_pod_data::locate_data_dir;
    use open_pod_physics::DamageMode;

    use super::*;
    use crate::session::PLAYER;
    use crate::session::Session;

    /// The own ghost: a finished run of the own view is kept as `FaJoueur` and raced in the next
    /// run.
    #[test]
    fn a_finished_run_is_the_next_runs_ghost() {
        /// A 60 Hz frame.
        const FRAME: u64 = 16_667;
        const MOST_FRAMES: usize = 8 * 60 * 60;
        let Some(real) = locate_data_dir(None) else {
            eprintln!("no game data: skipped");
            return;
        };
        let saves = std::env::temp_dir().join(format!("open-pod-own-ghost-{}", std::process::id()));
        std::fs::create_dir_all(&saves).unwrap();
        let data = GameData::new(DirSource::new(real)).with_saves(DirSource::new(&saves));
        let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
        let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
        let run = |choice: GhostChoice| -> Session {
            let mut setup = crate::tests::setup(crate::RaceMode::Race, RunKind::TimeAttack);
            setup.car = "AV1".into();
            setup.laps = 3;
            setup.ghosts = choice;
            let runs = load(
                &data,
                open_pod_menu::Style::Voodoo,
                TrackRef::forward("BELTANE"),
                &setup.ghosts,
            )
            .unwrap();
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
                DamageMode::Off,
                crate::race_start::Run {
                    kind: RunKind::TimeAttack,
                    laps: 3,
                    play: crate::race_start::Play::Alone,
                },
            )
            .unwrap();
            s.ghosts = Ghosts::start(&runs, &setup, Difficulty::Normal, DamageMode::Off);
            s
        };

        let mut first = run(GhostChoice::Own(OwnGhost::First));
        assert!(first.engage_autopilot(&track, Difficulty::Normal));
        for _ in 0..MOST_FRAMES {
            if first.race_over() {
                break;
            }
            first.frame(&[], FRAME);
        }
        assert!(first.race_over(), "the autopilot did not finish");
        let progress = first.humans[PLAYER]
            .race
            .as_ref()
            .map(|race| &race.progress);
        let recorded = first.ghosts.finish(progress).expect("recording");
        let own = GhostChoice::Own(OwnGhost::First);
        assert!(
            keep(&data, TrackRef::forward("BELTANE"), &own, recorded).unwrap(),
            "not kept"
        );

        let mut second = run(GhostChoice::Own(OwnGhost::Kept));
        assert_eq!(second.ghosts.cars.len(), 1, "no ghost in the next run");

        // The ghost waits on the line, ahead of the player's grid place, until the player crosses
        // it.
        let waiting = second.ghosts.cars[0].latest_pose().chassis;
        for _ in 0..60 {
            second.frame(&[], FRAME);
        }
        assert_eq!(second.ghosts.cars[0].latest_pose().chassis, waiting);
        let grid = second.car_pose(PLAYER).chassis;
        assert!(glam::Vec3::from(waiting).distance(grid.into()) > 1.0);
        std::fs::remove_dir_all(saves).unwrap();
    }
}
