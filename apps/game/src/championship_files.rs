// SPDX-License-Identifier: GPL-3.0-or-later
//! A championship's saves: the files in `ChShip`, and the cars' part of a save, which the front end
//! does not know: each racer's car, grid place, progress in the last race and damage, and the
//! player's stored setups as the race applies them.
//!
//! ```text
//! race start ─ cars and grid ─┐
//! race end ─ progress, marks ─┼─ CarsRecord ─┐
//! carried damage ─────────────┴──────────────┼─ save ─▶ ChShip/POD<slot>.NS
//!                     front end's part ──────┘
//! ```

use std::collections::HashMap;

use open_pod_data::{AssetSource, GameData, TrackRef};
use open_pod_formats::AssetVariant;
use open_pod_formats::championship_save::{
    CarriedRecord, ChampionshipSave, MarkRecord, ProgressRecord, SetupRecord,
};
use open_pod_formats::track::TrackDirection;
use open_pod_hud::DamageMark;
use open_pod_math::Fixed;
use open_pod_menu::{BestLap, Catalog, Finish, Grid, RaceResults, ResultRow};
use open_pod_physics::damage::{Mark, Piece};
use open_pod_physics::{Damage, Difficulty, Progress, RunKind, Setup, curve_points};

use crate::carry::CarriedDamage;
use crate::session::Session;

/// The progress record's status bit of a finisher.
const FINISHED: u8 = 1;
/// Forward gears of every generated setup.
const GEARS: u32 = 6;
/// Mark levels: intact, dented, wrecked.
const LEVELS: u8 = 3;
/// A mark's look when the HUD has none.
const NO_LOOK: (u8, (i32, i32)) = (b' ', (0, 0));

/// A racer of the last race as a save keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RacerRun {
    /// Its car slot.
    car: usize,
    /// Its place on the grid, from 0.
    start: u8,
    progress: ProgressRecord,
}

/// The cars' part of a save, from the last race.
#[derive(Debug, Default)]
pub(crate) struct CarsRecord {
    /// By racer slot.
    racers: Vec<RacerRun>,
    /// Each damage mark's glyph and place, by zone and level.
    looks: HashMap<(u8, u8), (u8, (i32, i32))>,
}

impl CarsRecord {
    /// A race begins: the racers' cars and grid places.
    pub(crate) fn start_race(&mut self, session: &Session, cars: &[usize]) {
        let order = session.ranking.order();
        self.racers = cars
            .iter()
            .enumerate()
            .map(|(racer, &car)| RacerRun {
                car,
                start: order.iter().position(|&r| r == racer).unwrap_or(racer) as u8,
                progress: ProgressRecord::default(),
            })
            .collect();
    }

    /// Each car's rank as the grid takes it, `last` naming each car's car in the race before: its
    /// rank there; on a restart `racers − slot`, so it keeps its slot.
    pub(crate) fn grid_ranks(&self, grid: Grid, last: &[Option<usize>]) -> Vec<Option<u8>> {
        let racers = self.racers.len();
        (last.iter())
            .map(|&car| {
                let run = self.racers.get(car?)?;
                match grid {
                    Grid::Again => u8::try_from(racers.checked_sub(run.start.into())?).ok(),
                    Grid::Standard | Grid::Reversed => Some(run.progress.rank),
                }
            })
            .collect()
    }

    /// The race ends: each racer's progress and rank; the HUD's mark looks.
    pub(crate) fn end_race(
        &mut self,
        session: &Session,
        look: impl Fn(DamageMark) -> Option<(u8, (i32, i32))>,
    ) {
        for (racer, run) in self.racers.iter_mut().enumerate() {
            if let Some(progress) = session.progress_of(racer) {
                run.progress = progress_record(progress, session.ranking.rank(racer));
            }
        }
        for zone in (0..open_pod_physics::damage::ZONES).map(|bit| 1 << bit) {
            for level in 0..LEVELS {
                if let Some(found) = look(DamageMark { zone, level }) {
                    self.looks.insert((zone, level), found);
                }
            }
        }
    }

    fn mark_record(&self, mark: Mark) -> MarkRecord {
        let (glyph, place) = self
            .looks
            .get(&(mark.zone, mark.level))
            .copied()
            .unwrap_or(NO_LOOK);
        MarkRecord {
            zone: mark.zone,
            glyph,
            level: mark.level,
            place: MarkRecord::pack_place(place),
        }
    }

    fn carried_record(&self, damage: &Damage) -> CarriedRecord {
        CarriedRecord {
            marks: damage.marks.iter().map(|&m| self.mark_record(m)).collect(),
            hit_points: damage.pieces.map(|piece| piece.hit_points),
        }
    }
}

/// A racer's progress as the game keeps it: lap times by lap from 1, lap 0 the run up to the line,
/// which the port does not time.
fn progress_record(progress: &Progress, rank: u8) -> ProgressRecord {
    let mut record = ProgressRecord {
        status: if progress.finish_time.is_some() {
            FINISHED
        } else {
            0
        },
        rank,
        lap: progress.lap,
        sector: progress.sector as u8,
        lap_start: progress.finish_time.unwrap_or(progress.lap_start),
        sector_start: progress.finish_time.unwrap_or(progress.sector_start),
        ..ProgressRecord::default()
    };
    for (entry, &time) in record.lap_times[1..].iter_mut().zip(&progress.lap_times) {
        *entry = time;
    }
    for (lap, times) in record.splits.iter_mut().zip(&progress.splits) {
        for (entry, &time) in lap.iter_mut().zip(times) {
            *entry = time;
        }
    }
    record
}

/// A car's damage from its record: the pieces' states are their marks' levels.
fn damage_of(record: &CarriedRecord) -> Damage {
    let mut damage = Damage::default();
    for (piece, &hit_points) in damage.pieces.iter_mut().zip(&record.hit_points) {
        *piece = Piece {
            state: 0,
            hit_points,
        };
    }
    for mark in &record.marks {
        if let Some(piece) = damage.pieces.get_mut(mark.zone.trailing_zeros() as usize) {
            piece.state = mark.level;
        }
        damage.marks.push(Mark {
            zone: mark.zone,
            level: mark.level,
        });
    }
    damage
}

/// A stored setup as the race applies it.
fn setup_record(setup: &Setup, settings: open_pod_formats::car::CarSettings) -> SetupRecord {
    let mut record = SetupRecord {
        gears: GEARS,
        steer_max: setup.steer_max,
        steer_speed: setup.steer_speed,
        steer_recall: setup.steer_recall,
        brake_rate: setup.brake_rate,
        mean_radius: setup.mean_radius,
        brake_max: setup.brake_max,
        grip: [(setup.grip, setup.grip); open_pod_formats::championship_save::WHEELS],
        settings,
        ..SetupRecord::default()
    };
    for (entry, &torque) in record.motor_curve.iter_mut().zip(&setup.motor_curve) {
        *entry = torque;
    }
    // Reverse stays 0, then the six forward gears.
    record.ratios[1..=setup.ratios.len()].copy_from_slice(&setup.ratios);
    let points = curve_points(settings.accelerate);
    for (pair, (rpm, torque)) in record.curve_parameters.chunks_mut(2).zip(points) {
        pair.copy_from_slice(&[rpm, torque]);
    }
    record
}

/// The save completed with the cars' part: the racers' cars, progress and damage, the
/// stored setups.
pub(crate) fn complete<S: AssetSource>(
    save: &mut ChampionshipSave,
    data: &GameData<S>,
    catalog: &Catalog,
    cars: &CarsRecord,
    carried: &CarriedDamage,
) {
    let (start, end) = carried.damages();
    for (racer, record) in save.racers.iter_mut().enumerate() {
        let run = cars.racers.get(racer).cloned().unwrap_or_default();
        record.car = run.car as u32;
        record.car_name = catalog
            .cars
            .get(run.car)
            .map(|c| c.file.to_ascii_lowercase())
            .unwrap_or_default();
        record.team = racer as u32 + 1;
        record.start = run.start;
        record.progress = run.progress;
        let damage = |list: &[Damage]| list.get(racer).cloned().unwrap_or_default();
        record.end = cars.carried_record(&damage(end));
        record.start_damage = cars.carried_record(&damage(start));
    }

    let difficulty = saved_difficulty(save);
    let entries = data.race_cars(AssetVariant::Voodoo).unwrap_or_default();
    // Each player's table.
    for table in &mut save.setups {
        for (car, (record, &stored)) in table.cars.iter_mut().zip(&table.stored).enumerate() {
            if !stored {
                continue;
            }
            match entries.get(car).map(|entry| data.load_car(entry)) {
                Some(Ok(file)) => {
                    let setup = Setup::generate(&file.params, &record.settings, difficulty);
                    *record = setup_record(&setup, record.settings);
                }
                _ => log::warn!("car slot {car}: no setup saved"),
            }
        }
    }
}

/// A loaded save's cars: their damage carried on, their progress kept for the next save.
pub(crate) fn take_cars(
    save: &ChampionshipSave,
    cars: &mut CarsRecord,
    carried: &mut CarriedDamage,
) {
    cars.racers = save
        .racers
        .iter()
        .map(|r| RacerRun {
            car: r.car as usize,
            start: r.start,
            progress: r.progress.clone(),
        })
        .collect();
    for mark in save
        .racers
        .iter()
        .flat_map(|r| r.end.marks.iter().chain(&r.start_damage.marks))
    {
        cars.looks
            .insert((mark.zone, mark.level), (mark.glyph, mark.point()));
    }
    let start = save
        .racers
        .iter()
        .map(|r| damage_of(&r.start_damage))
        .collect();
    let end = save.racers.iter().map(|r| damage_of(&r.end)).collect();
    carried.restore(start, end);
}

/// The last race's results from a save's progress records, with its track's records.
pub(crate) fn results<S: AssetSource>(
    save: &ChampionshipSave,
    data: &GameData<S>,
    catalog: &Catalog,
) -> RaceResults {
    let laps = save.state.laps as usize;
    let best = |progress: &ProgressRecord| {
        progress.lap_times[1..=laps.min(progress.lap_times.len() - 1)]
            .iter()
            .copied()
            .filter(|&t| t > Fixed::ZERO)
            .min()
    };
    let mut order: Vec<usize> = (0..save.racers.len()).collect();
    order.sort_by_key(|&racer| save.racers[racer].progress.rank);
    let rows: Vec<ResultRow> = order
        .iter()
        .map(|&racer| {
            let r = &save.racers[racer];
            ResultRow {
                racer,
                name: r.name.clone(),
                player: racer == 0,
                finish: if r.progress.status & FINISHED == 0 {
                    Finish::Running
                } else {
                    Finish::Finished(r.progress.lap_start)
                },
                best_lap: best(&r.progress),
            }
        })
        .collect();
    let best_lap = (0..save.racers.len())
        .filter_map(|racer| Some((racer, best(&save.racers[racer].progress)?)))
        .min_by_key(|&(_, time)| time)
        .map(|(racer, time)| BestLap {
            name: save.racers[racer].name.clone(),
            time,
            player: racer == 0,
        });

    let difficulty = saved_difficulty(save);
    let done = save.state.done as usize;
    let track = usize::try_from(save.state.tracks[done])
        .ok()
        .and_then(|t| catalog.tracks.get(t));
    // The race's direction: bit `done` of the mirror mask.
    let direction = if save.mirrored >> done & 1 == 0 {
        TrackDirection::Forward
    } else {
        TrackDirection::Mirrored
    };
    let records = track
        .and_then(|track| {
            let course = TrackRef::new(&track.file, direction);
            let table = crate::hud::record_table(RunKind::Race, difficulty);
            data.load_records(&course.records_stem(), table)
                .ok()
                .flatten()
        })
        .unwrap_or_default();

    RaceResults {
        rows,
        best_lap,
        player_best: save.racers.first().and_then(|r| best(&r.progress)),
        second: None,
        records: records
            .totals
            .iter()
            .map(|entry| (entry.name.clone(), entry.total))
            .collect(),
        lap_record: records.laps.first().map(|entry| entry.lap),
        player: save
            .racers
            .first()
            .map(|r| r.name.clone())
            .unwrap_or_default(),
        laps: save.state.laps as u8,
        attack: None,
    }
}

/// The save's difficulty; normal for a flag the game does not know.
fn saved_difficulty(save: &ChampionshipSave) -> Difficulty {
    Difficulty::from_flag(save.state.difficulty).unwrap_or(Difficulty::Normal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(s: i32) -> Fixed {
        Fixed::from_int(s)
    }

    /// Three cars ended 2nd, 3rd, 1st from slots 2, 0, 1.
    fn three_cars() -> CarsRecord {
        let run = |start, rank| RacerRun {
            car: 0,
            start,
            progress: ProgressRecord {
                rank,
                ..ProgressRecord::default()
            },
        };
        CarsRecord {
            racers: vec![run(2, 2), run(0, 3), run(1, 1)],
            looks: HashMap::new(),
        }
    }

    /// The next race takes the ranks, by car of the race before; a restart its slots back.
    #[test]
    fn the_grid_takes_the_last_ranks_or_the_slots() {
        let cars = three_cars();
        let last = [Some(2), Some(0), None];
        assert_eq!(
            cars.grid_ranks(Grid::Reversed, &last),
            [Some(1), Some(2), None]
        );
        let same = [Some(0), Some(1), Some(2)];
        let ranks = cars.grid_ranks(Grid::Again, &same);
        assert_eq!(ranks, [Some(1), Some(3), Some(2)]);
        assert_eq!(crate::grid::reversed(&ranks), [2, 0, 1]);
    }

    /// The original's save after race 4 (`POD0.NS`, not in the repository): the port's setup
    /// for its player's car, and its race read back as the results showed it.
    #[test]
    fn the_originals_save_matches_the_port() {
        use open_pod_data::{DirSource, locate_data_dir};
        let Some(dir) = locate_data_dir(None) else {
            return;
        };
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../context/comparisons/data_reference_3dfx/ChShip/POD0.NS"
        );
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("POD0.NS not found; skipped");
            return;
        };
        let data = GameData::new(DirSource::new(dir));
        let save = ChampionshipSave::parse(&bytes).expect("a save");

        let player = &save.racers[0];
        let car = player.car as usize;
        let entries = data.race_cars(AssetVariant::Voodoo).expect("cars");
        assert!(entries[car].id.eq_ignore_ascii_case(&player.car_name));
        let file = data.load_car(&entries[car]).expect("car");
        let stored = &save.setups[0].cars[car];
        let setup = Setup::generate(&file.params, &stored.settings, Difficulty::Easy);
        assert_eq!(setup_record(&setup, stored.settings), *stored);
        assert_ne!(stored.gears, 0, "the stored setup is empty");

        let results = results(
            &save,
            &data,
            &Catalog {
                tracks: Vec::new(),
                cars: Vec::new(),
                bonus_cars: Vec::new(),
                factory_cars: Vec::new(),
                features: open_pod_data::Features::default(),
            },
        );
        let first = &results.rows[0];
        assert_eq!((first.racer, first.name.as_str()), (0, "Player 1"));
        assert_eq!(results.rows[1].name, "Slate");
        let best = results.best_lap.expect("a best lap");
        assert_eq!(
            (
                best.name.as_str(),
                (best.time * Fixed::from_int(100)).to_int()
            ),
            ("Diamond", 4440)
        );
    }

    /// Laps by lap from 1, splits by lap; a finisher's lap start is its total.
    #[test]
    fn progress_is_kept_as_the_game_keeps_it() {
        let progress = Progress {
            lap: 4,
            sector: 0,
            lap_start: seconds(140),
            sector_start: seconds(140),
            lap_times: vec![seconds(50), seconds(45), seconds(46)],
            splits: vec![vec![seconds(20), seconds(30)]],
            finish_time: Some(seconds(141)),
        };
        let record = progress_record(&progress, 2);
        assert_eq!((record.status, record.rank), (FINISHED, 2));
        assert_eq!(
            record.lap_times[..4],
            [Fixed::ZERO, seconds(50), seconds(45), seconds(46)]
        );
        assert_eq!(record.splits[0][..2], [seconds(20), seconds(30)]);
        assert_eq!(record.lap_start, seconds(141));
    }

    /// A dented zone's mark keeps its look and level; read back, its piece is dented.
    #[test]
    fn damage_reads_back_from_its_record() {
        let mut cars = CarsRecord::default();
        cars.looks.insert((0x20, 1), (b'*', (11, -47)));
        let mut damage = Damage::default();
        damage.pieces[5] = Piece {
            state: 1,
            hit_points: 900,
        };
        damage.marks.push(Mark {
            zone: 0x20,
            level: 1,
        });
        let record = cars.carried_record(&damage);
        assert_eq!(record.marks[0].glyph, b'*');
        assert_eq!(record.marks[0].point(), (11, -47));
        let back = damage_of(&record);
        assert_eq!((back.pieces, back.marks), (damage.pieces, damage.marks));
    }
}
