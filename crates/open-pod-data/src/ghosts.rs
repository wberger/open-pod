// SPDX-License-Identifier: GPL-3.0-or-later
//! Time Attack's ghost files: each track's best five runs and the session's own ghost, in
//! `Fantome\` of the save folder (the original's beside `DATA`).
//!
//! ```text
//! Fantome\BELTANE1.seq … BELTANE5.seq   the track's five best, rank 1 fastest
//! Fantome\FaJoueur.seq                  this session's own ghost
//! ```

use std::io;

use open_pod_formats::ghost_pack::{GhostPack, PackedGhost};
use open_pod_formats::records::Records;
use open_pod_formats::sequence::Sequence;
use open_pod_math::Fixed;

use crate::{AssetSource, DataError, GameData, RecordTable, TrackRef};

/// The ghosts' folder.
const GHOST_DIR: &str = "FANTOME";
const EXTENSION: &str = "seq";
/// Ghost packs: read from `Load\`, written to `Export\`, beside the ghosts' folder.
const IMPORT_DIR: &str = "Load";
const EXPORT_DIR: &str = "Export";
const PACK_EXTENSION: &str = "ght";
/// A track's ghosts.
pub const GHOST_RANKS: usize = 5;
/// The session's own ghost.
pub const OWN_GHOST: &str = "FaJoueur";

/// A run's time: its total, or none when it has none, unfinished.
#[must_use]
pub fn run_time(run: &Sequence) -> Option<Fixed> {
    run.info
        .times
        .map(|times| times.total)
        .filter(|&total| total > Fixed::ZERO)
}

/// Whether `a` beats `b`: both timed and `a` faster.
fn beats(a: &Sequence, b: &Sequence) -> bool {
    matches!((run_time(a), run_time(b)), (Some(a), Some(b)) if a < b)
}

/// The rank a run takes among ranked ghosts: the first it beats, else after the last; past
/// [`GHOST_RANKS`] none.
#[must_use]
pub fn rank_of(run: &Sequence, ranked: &[Sequence]) -> Option<usize> {
    let rank = ranked
        .iter()
        .position(|ghost| beats(run, ghost))
        .unwrap_or(ranked.len())
        + 1;
    (rank <= GHOST_RANKS).then_some(rank)
}

/// The ghosts sorted as the game re-sorts them: by time, the untimed last, ties in their order.
fn sorted(mut ghosts: Vec<Sequence>) -> Vec<Sequence> {
    ghosts.sort_by_key(|ghost| run_time(ghost).map_or((1, Fixed::ZERO), |t| (0, t)));
    ghosts
}

/// The track's ghosts with a run entered: re-sorted, the run at its rank, five at most. Gives them
/// and the run's rank.
#[must_use]
pub fn ranked_with(ghosts: Vec<Sequence>, run: Sequence) -> (Vec<Sequence>, Option<usize>) {
    let mut ghosts = sorted(ghosts);
    let rank = rank_of(&run, &ghosts);
    if let Some(rank) = rank {
        ghosts.insert(rank - 1, run);
        ghosts.truncate(GHOST_RANKS);
    }
    (ghosts, rank)
}

/// Whether the session's own ghost is new (`0x2000`): its first run then becomes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnGhost {
    /// None yet: a timed run becomes it.
    First,
    /// Kept: a faster run replaces it.
    Kept,
}

/// A ghost's times entered into records: each lap's sectors and the lap, then the total with its
/// laps, by the ghost's driver. Its sectors are those it timed.
fn enter_times(records: &mut Records, run: &Sequence) {
    let (Some(times), Some(racer)) = (run.info.times, run.info.racers.first()) else {
        return;
    };
    let name = &racer.name;
    let laps = &times.laps[1..];
    let splits: Vec<Vec<Fixed>> = times
        .splits
        .iter()
        .map(|lap| lap.iter().copied().filter(|&t| t > Fixed::ZERO).collect())
        .collect();
    for (lap, sectors) in laps.iter().zip(&splits) {
        for (sector, &time) in sectors.iter().enumerate() {
            records.insert_sector(sector, name, time);
        }
        records.insert_lap(name, *lap, sectors);
    }
    records.insert_total(name, times.total, laps, &splits);
}

fn ghost_path(name: &str) -> String {
    format!("{GHOST_DIR}/{name}.{EXTENSION}")
}

/// A track's pack in a folder: `Load/BELTANE.ght`, mirrored `Load/BELTANEM.ght`.
fn pack_path(dir: &str, track: TrackRef<'_>) -> String {
    format!("{dir}/{}.{PACK_EXTENSION}", track.pack_stem())
}

impl<S: AssetSource> GameData<S> {
    /// A ghost by name; `None` if there is none or it is no sequence.
    pub fn load_ghost(&self, name: &str) -> Result<Option<Sequence>, DataError> {
        let path = ghost_path(name);
        match self.saves().read(&path) {
            Ok(data) => Ok(Sequence::parse(&data).ok()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(DataError::Io { path, source }),
        }
    }

    /// Writes a ghost.
    pub fn save_ghost(&self, name: &str, ghost: &Sequence) -> Result<(), DataError> {
        let path = ghost_path(name);
        self.saves()
            .write(&path, &ghost.to_bytes())
            .map_err(|source| DataError::Io { path, source })
    }

    /// Deletes a ghost, if there is one.
    pub fn remove_ghost(&self, name: &str) -> Result<(), DataError> {
        let path = ghost_path(name);
        match self.saves().remove(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(DataError::Io {
                path,
                source: error,
            }),
            _ => Ok(()),
        }
    }

    /// A track's five ghosts by rank, `None` where there is none.
    pub fn track_ghosts(&self, track: TrackRef<'_>) -> Result<Vec<Option<Sequence>>, DataError> {
        (1..=GHOST_RANKS)
            .map(|rank| self.load_ghost(&track.rank_name(rank)))
            .collect()
    }

    /// Re-sorts a track's ghosts.
    pub fn sort_track_ghosts(&self, track: TrackRef<'_>) -> Result<(), DataError> {
        let ghosts: Vec<Sequence> = self.track_ghosts(track)?.into_iter().flatten().collect();
        self.write_track_ghosts(track, &sorted(ghosts))
    }

    /// Enters a run into a track's ghosts; gives its rank, if it took one.
    pub fn rank_ghost(
        &self,
        track: TrackRef<'_>,
        run: Sequence,
    ) -> Result<Option<usize>, DataError> {
        let ghosts: Vec<Sequence> = self.track_ghosts(track)?.into_iter().flatten().collect();
        let (ghosts, rank) = ranked_with(ghosts, run);
        self.write_track_ghosts(track, &ghosts)?;
        Ok(rank)
    }

    /// Keeps a run as the session's own ghost: the first timed one, then a faster one. Gives
    /// whether it was kept.
    pub fn keep_own_ghost(&self, run: &Sequence, own: OwnGhost) -> Result<bool, DataError> {
        let keep = match own {
            OwnGhost::First => run_time(run).is_some(),
            OwnGhost::Kept => self
                .load_ghost(OWN_GHOST)?
                .is_none_or(|ghost| beats(run, &ghost)),
        };
        if keep {
            self.save_ghost(OWN_GHOST, run)?;
        }
        Ok(keep)
    }

    /// Imports a track's pack: each ghost takes its rank among the track's five, as a run does.
    /// With all five taken it first replaces one of the `replace` ranks (from 1, the player's
    /// choice), the lowest first; a ghost it brings is not replaced by the pack's next; with none
    /// to replace the ghost is left out. Gives how many took a rank; none without a pack.
    pub fn import_ghosts(
        &self,
        track: TrackRef<'_>,
        replace: &[usize],
    ) -> Result<usize, DataError> {
        let path = pack_path(IMPORT_DIR, track);
        let data = match self.saves().read(&path) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(source) => return Err(DataError::Io { path, source }),
        };
        let pack = GhostPack::parse(&data).map_err(|source| DataError::Format {
            path: path.clone(),
            source,
        })?;

        // The ranks as listed, and which of them stay: a ghost not chosen.
        let mut ghosts: Vec<Sequence> = self.track_ghosts(track)?.into_iter().flatten().collect();
        ghosts = sorted(ghosts);
        let mut kept: Vec<bool> = (1..=ghosts.len())
            .map(|rank| !replace.contains(&rank))
            .collect();
        let mut imported = Vec::new();
        for ghost in pack.ghosts {
            let Ok(run) = Sequence::parse(&ghost.sequence) else {
                log::warn!("{path}: a ghost that is no sequence left out");
                continue;
            };
            if ghosts.len() >= GHOST_RANKS {
                let Some(room) = kept.iter().rposition(|&kept| !kept) else {
                    continue;
                };
                ghosts.remove(room);
                kept.remove(room);
            }
            let (ranked, rank) = ranked_with(std::mem::take(&mut ghosts), run.clone());
            ghosts = ranked;
            if let Some(rank) = rank {
                kept.insert(rank - 1, true);
                kept.truncate(GHOST_RANKS);
                imported.push(run);
            }
        }
        self.write_track_ghosts(track, &ghosts)?;
        if !imported.is_empty() {
            self.enter_ghost_times(track, &imported)?;
        }
        Ok(imported.len())
    }

    /// The imported ghosts' times entered into the Time Attack records, then saved. *The game reads
    /// rank k's file for the pack's k-th ghost; the port enters the imported ghost.*
    fn enter_ghost_times(&self, track: TrackRef<'_>, runs: &[Sequence]) -> Result<(), DataError> {
        let table = RecordTable::TimeAttack;
        let stem = track.records_stem();
        let mut records = self.load_records(&stem, table)?.unwrap_or_default();
        for run in runs {
            enter_times(&mut records, run);
        }
        self.save_records(&stem, table, &records)
    }

    /// Exports a track's ghosts of these ranks: the finished ones, as they are filed. Gives how
    /// many; without any no pack is written.
    pub fn export_ghosts(
        &self,
        track: TrackRef<'_>,
        track_index: u32,
        ranks: &[usize],
    ) -> Result<usize, DataError> {
        let mut pack = GhostPack {
            track: track_index,
            ghosts: Vec::new(),
        };
        for &rank in ranks {
            let path = ghost_path(&track.rank_name(rank));
            let Ok(sequence) = self.saves().read(&path) else {
                continue;
            };
            let total = Sequence::parse(&sequence).ok().as_ref().and_then(run_time);
            if let Some(total) = total {
                pack.ghosts.push(PackedGhost { total, sequence });
            }
        }
        if pack.ghosts.is_empty() {
            return Ok(0);
        }
        let path = pack_path(EXPORT_DIR, track);
        self.saves()
            .write(&path, &pack.to_bytes())
            .map_err(|source| DataError::Io { path, source })?;
        Ok(pack.ghosts.len())
    }

    fn write_track_ghosts(
        &self,
        track: TrackRef<'_>,
        ghosts: &[Sequence],
    ) -> Result<(), DataError> {
        for rank in 1..=GHOST_RANKS {
            let name = track.rank_name(rank);
            match ghosts.get(rank - 1) {
                Some(ghost) => self.save_ghost(&name, ghost)?,
                None => self.remove_ghost(&name)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use open_pod_formats::sequence::{Info, Times};

    use super::*;

    const BELTANE: TrackRef<'static> = TrackRef::forward("BELTANE");
    const CANYON: TrackRef<'static> = TrackRef::forward("CANYON");

    fn run(seconds: i32) -> Sequence {
        let info = Info {
            version: 3,
            track: 0,
            duration: Fixed::ZERO,
            unknown: -1,
            delta_channel: -1,
            time_channel: 0,
            skip_globals: 1,
            skip_racers: 1,
            times: Some(Times {
                total: Fixed::from_int(seconds),
                ..Times::default()
            }),
            globals: Vec::new(),
            racers: Vec::new(),
        };
        Sequence::new(Vec::new(), info)
    }

    fn times(ghosts: &[Sequence]) -> Vec<i32> {
        ghosts
            .iter()
            .map(|g| run_time(g).map_or(0, |t| t.to_f32() as i32))
            .collect()
    }

    #[test]
    fn a_run_takes_the_first_rank_it_beats() {
        let ghosts = vec![run(60), run(70), run(80)];
        let (ghosts, rank) = ranked_with(ghosts, run(65));
        assert_eq!(rank, Some(2));
        assert_eq!(times(&ghosts), [60, 65, 70, 80]);
    }

    #[test]
    fn five_at_most_the_slowest_drops() {
        let ghosts = (1..=5).map(|k| run(60 + k)).collect();
        let (ghosts, rank) = ranked_with(ghosts, run(60));
        assert_eq!(rank, Some(1));
        assert_eq!(times(&ghosts), [60, 61, 62, 63, 64]);
        let (_, rank) = ranked_with(ghosts, run(90));
        assert_eq!(rank, None);
    }

    /// An untimed run beats none: it goes after the last ghost.
    #[test]
    fn an_untimed_run_goes_last() {
        let (ghosts, rank) = ranked_with(vec![run(70), run(60)], run(0));
        assert_eq!(rank, Some(3));
        assert_eq!(times(&ghosts), [60, 70, 0]);
        let (_, rank) = ranked_with(Vec::new(), run(0));
        assert_eq!(rank, Some(1));
    }

    /// Ranked runs land in `Fantome\` of the save folder, fastest first, and read back.
    #[test]
    fn ranked_runs_are_saved() {
        let root = std::env::temp_dir().join(format!("pod-ghosts-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let data =
            GameData::new(crate::MemorySource::new()).with_saves(crate::DirSource::new(&root));
        for seconds in [70, 60, 80] {
            data.rank_ghost(BELTANE, run(seconds)).unwrap();
        }
        let ghosts: Vec<Sequence> = data
            .track_ghosts(BELTANE)
            .unwrap()
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(times(&ghosts), [60, 70, 80]);
        assert!(root.join("FANTOME").join("BELTANE1.seq").exists());

        assert!(data.keep_own_ghost(&run(90), OwnGhost::First).unwrap());
        assert!(!data.keep_own_ghost(&run(95), OwnGhost::Kept).unwrap());
        assert!(data.keep_own_ghost(&run(85), OwnGhost::Kept).unwrap());
        let own = data.load_ghost(OWN_GHOST).unwrap().expect("own ghost");
        assert_eq!(times(&[own]), [85]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Export packs the chosen finished ghosts into `Export/`; imported from `Load/` into another
    /// install they take their ranks.
    #[test]
    fn exported_ghosts_import_elsewhere() {
        let dir = |name: &str| {
            let root =
                std::env::temp_dir().join(format!("pod-ghost-pack-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&root).unwrap();
            root
        };
        let (from, to) = (dir("from"), dir("to"));
        let saves = |root: &std::path::Path| {
            GameData::new(crate::MemorySource::new()).with_saves(crate::DirSource::new(root))
        };
        let source = saves(&from);
        for seconds in [60, 70, 0] {
            source.rank_ghost(BELTANE, run(seconds)).unwrap();
        }
        // Ranks 1 and 3: the unfinished third stays out.
        assert_eq!(source.export_ghosts(BELTANE, 3, &[1, 3]).unwrap(), 1);
        assert_eq!(source.export_ghosts(BELTANE, 3, &[3]).unwrap(), 0);

        let target = saves(&to);
        std::fs::create_dir_all(to.join("Load")).unwrap();
        std::fs::copy(from.join("Export/BELTANE.ght"), to.join("Load/BELTANE.ght")).unwrap();
        target.rank_ghost(BELTANE, run(65)).unwrap();
        assert_eq!(target.import_ghosts(BELTANE, &[]).unwrap(), 1);
        let ghosts: Vec<Sequence> = target
            .track_ghosts(BELTANE)
            .unwrap()
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(times(&ghosts), [60, 65]);
        assert_eq!(target.import_ghosts(CANYON, &[]).unwrap(), 0);
        for root in [from, to] {
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    /// With all five ranks taken, an import replaces the chosen ghosts, the lowest first; the ghost
    /// it brings is kept for the pack's next. Without a chosen one it is left out (the manual:
    /// select the ones to replace, then ADD).
    #[test]
    fn a_full_list_makes_room_at_the_chosen_ranks() {
        let root = std::env::temp_dir().join(format!("pod-ghost-room-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Load")).unwrap();
        let data =
            GameData::new(crate::MemorySource::new()).with_saves(crate::DirSource::new(&root));
        let pack = |seconds: &[i32]| GhostPack {
            track: 0,
            ghosts: seconds
                .iter()
                .map(|&s| PackedGhost {
                    total: Fixed::from_int(s),
                    sequence: run(s).to_bytes(),
                })
                .collect(),
        };
        let track_times = || {
            let ghosts: Vec<Sequence> = data
                .track_ghosts(BELTANE)
                .unwrap()
                .into_iter()
                .flatten()
                .collect();
            times(&ghosts)
        };
        for seconds in 60..65 {
            data.rank_ghost(BELTANE, run(seconds)).unwrap();
        }
        std::fs::write(root.join("Load/BELTANE.ght"), pack(&[70, 50]).to_bytes()).unwrap();

        assert_eq!(data.import_ghosts(BELTANE, &[]).unwrap(), 0);
        assert_eq!(track_times(), [60, 61, 62, 63, 64]);

        // 61 goes for 70; then 50 finds no chosen rank left.
        assert_eq!(data.import_ghosts(BELTANE, &[2]).unwrap(), 1);
        assert_eq!(track_times(), [60, 62, 63, 64, 70]);

        // Two chosen: 70 replaces the lower, 50 the other.
        assert_eq!(data.import_ghosts(BELTANE, &[1, 5]).unwrap(), 2);
        assert_eq!(track_times(), [50, 62, 63, 64, 70]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An imported ghost's laps, sectors and total enter the Time Attack records, which are saved.
    #[test]
    fn imported_ghosts_enter_the_records() {
        use open_pod_formats::sequence::Racer;
        let root = std::env::temp_dir().join(format!("pod-ghost-records-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Load")).unwrap();
        let data =
            GameData::new(crate::MemorySource::new()).with_saves(crate::DirSource::new(&root));
        let s = Fixed::from_int;
        let mut ghost = run(150);
        let times = ghost.info.times.as_mut().unwrap();
        times.laps = [s(0), s(50), s(49), s(51)];
        times.splits = [
            [s(25), s(25), s(0), s(0)],
            [s(24), s(25), s(0), s(0)],
            [s(26), s(25), s(0), s(0)],
        ];
        ghost.info.racers.push(Racer {
            index: 0,
            car: "av1".into(),
            name: "Viper".into(),
            stamp: Default::default(),
            masked: Default::default(),
            settings: Default::default(),
            channels: Vec::new(),
        });
        let pack = GhostPack {
            track: 0,
            ghosts: vec![PackedGhost {
                total: s(150),
                sequence: ghost.to_bytes(),
            }],
        };
        std::fs::write(root.join("Load/BELTANE.ght"), pack.to_bytes()).unwrap();
        assert_eq!(data.import_ghosts(BELTANE, &[]).unwrap(), 1);

        let records = data
            .load_records("BELTANE", RecordTable::TimeAttack)
            .unwrap()
            .unwrap();
        assert_eq!(
            (records.totals[0].name.as_str(), records.totals[0].total),
            ("Viper", s(150))
        );
        assert_eq!(records.laps[0].lap, s(49));
        assert_eq!(records.lap_parts, 2);
        assert_eq!(records.sectors[0][0].time, s(24));
        assert_eq!(records.sectors[2], []);
        std::fs::remove_dir_all(root).unwrap();
    }
}
