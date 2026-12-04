// SPDX-License-Identifier: GPL-3.0-or-later
//! Time Attack's gap messages (block `0x20`): at the player's crossings, the gap to a reference run
//! at the same point of the lap.
//!
//! ```text
//! ghost run    every ghost, at the player's lap and sector
//! three laps   the best race of the records
//! free         the best lap of the records
//! ```
//!
//! A gap is the player's time minus the reference's: positive behind, negative ahead.

use open_pod_formats::records::Records;
use open_pod_math::Fixed;

/// A run to compare with: its lap times and each lap's sector times, lap 1 first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunTimes {
    /// The lap times.
    pub laps: Vec<Fixed>,
    /// Each lap's sector times.
    pub splits: Vec<Vec<Fixed>>,
}

impl RunTimes {
    /// The run's time at the start of `lap` (from 1) plus its first `sectors` sectors there: its
    /// laps before, then that lap's sectors.
    #[must_use]
    pub fn at(&self, lap: u8, sectors: usize) -> Fixed {
        let done = usize::from(lap.saturating_sub(1));
        let laps = self.laps.iter().take(done).copied();
        let splits = self
            .splits
            .get(done)
            .into_iter()
            .flatten()
            .take(sectors)
            .copied();
        laps.chain(splits).fold(Fixed::ZERO, |sum, t| sum + t)
    }
}

/// Where the player is: lap (from 1), sectors done in it, and the clock at the crossing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crossed {
    /// The lap, from 1; past the race's laps at the finish.
    pub lap: u8,
    /// Sectors done in the lap.
    pub sector: usize,
    /// The race clock at the crossing.
    pub time: Fixed,
}

/// The gaps to the ghosts: the nearest ghost ahead of the player (a positive gap, the smallest) and
/// the nearest behind (negative, the largest). `None` where no ghost is.
#[must_use]
pub fn ghost_gaps(at: Crossed, ghosts: &[RunTimes]) -> (Option<Fixed>, Option<Fixed>) {
    let gaps = ghosts.iter().map(|g| at.time - g.at(at.lap, at.sector));
    let behind = gaps.clone().filter(|&g| g >= Fixed::ZERO).min();
    let ahead = gaps.filter(|&g| g < Fixed::ZERO).max();
    (behind, ahead)
}

/// The gap to the best race: its laps before the player's, then the player's lap's sectors of its
/// detail. A tie, as when the player just set it, compares with the second best total. `None`
/// before the line or without a record.
#[must_use]
pub fn three_laps_gap(at: Crossed, records: &Records) -> Option<Fixed> {
    let best = records.totals.first().filter(|_| at.lap > 0)?;
    let reference = RunTimes {
        laps: best.laps.to_vec(),
        splits: records
            .best_race_splits
            .iter()
            .map(|l| l.to_vec())
            .collect(),
    };
    let gap = at.time - reference.at(at.lap, at.sector);
    match records.totals.get(1) {
        Some(second) if gap == Fixed::ZERO => Some(at.time - second.total),
        _ => Some(gap),
    }
}

/// Free practice's gap to the best lap: at the line the lap just driven, within a lap its time so
/// far against the record's sectors. A tie, as when the player just set it, compares with the
/// second best lap. `None` before the line or without a record.
#[must_use]
pub fn practice_gap(
    at: Crossed,
    lap_start: Fixed,
    last_lap: Option<Fixed>,
    records: &Records,
) -> Option<Fixed> {
    let best = records.laps.first().filter(|_| at.lap > 0)?;
    let tie = |gap: Fixed, mine: Fixed| match records.laps.get(1) {
        Some(second) if gap == Fixed::ZERO => mine - second.lap,
        _ => gap,
    };
    if at.sector == 0 {
        let lap = last_lap.unwrap_or_default();
        return Some(tie(lap - best.lap, lap));
    }
    let record = best
        .sectors
        .iter()
        .take(at.sector)
        .fold(Fixed::ZERO, |sum, &t| sum + t);
    Some(at.time - lap_start - record)
}

#[cfg(test)]
mod tests {
    use open_pod_formats::records::{LapRecord, TotalRecord};

    use super::*;

    fn s(seconds: i32) -> Fixed {
        Fixed::from_int(seconds)
    }

    fn run(laps: &[i32], splits: &[&[i32]]) -> RunTimes {
        RunTimes {
            laps: laps.iter().map(|&t| s(t)).collect(),
            splits: splits
                .iter()
                .map(|lap| lap.iter().map(|&t| s(t)).collect())
                .collect(),
        }
    }

    fn at(lap: u8, sector: usize, time: i32) -> Crossed {
        Crossed {
            lap,
            sector,
            time: s(time),
        }
    }

    #[test]
    fn a_run_s_time_at_a_point_is_its_laps_then_its_sectors() {
        let ghost = run(&[60, 58], &[&[20, 20, 20], &[19, 19, 20]]);
        assert_eq!(ghost.at(1, 0), s(0));
        assert_eq!(ghost.at(1, 2), s(40));
        assert_eq!(ghost.at(2, 1), s(79));
        assert_eq!(ghost.at(3, 0), s(118));
    }

    /// Behind one ghost and ahead of another: each line gets the nearest.
    #[test]
    fn the_nearest_ghost_each_way() {
        let fast = run(&[50], &[&[15, 15, 20]]);
        let slow = run(&[70], &[&[25, 25, 20]]);
        let slower = run(&[80], &[&[30, 30, 20]]);
        let (behind, ahead) = ghost_gaps(at(1, 2, 40), &[slower, fast, slow]);
        assert_eq!(behind, Some(s(10)));
        assert_eq!(ahead, Some(s(-10)));
        assert_eq!(ghost_gaps(at(1, 1, 10), &[]), (None, None));
    }

    fn records() -> Records {
        let mut splits = [[s(0); 8]; 3];
        splits[1] = [s(20), s(21), s(19), s(0), s(0), s(0), s(0), s(0)];
        Records {
            totals: vec![
                TotalRecord {
                    name: "A".into(),
                    total: s(180),
                    laps: [s(61), s(60), s(59), s(0), s(0), s(0), s(0), s(0)],
                },
                TotalRecord {
                    name: "B".into(),
                    total: s(185),
                    laps: [s(0); 8],
                },
            ],
            laps: vec![
                LapRecord {
                    name: "A".into(),
                    lap: s(59),
                    sectors: [s(19), s(20), s(20), s(0), s(0), s(0), s(0), s(0)],
                },
                LapRecord {
                    name: "B".into(),
                    lap: s(60),
                    sectors: [s(0); 8],
                },
            ],
            best_race_splits: splits,
            ..Records::default()
        }
    }

    #[test]
    fn three_laps_compare_with_the_best_race() {
        let records = records();
        assert_eq!(three_laps_gap(at(2, 1, 83), &records), Some(s(2)));
        assert_eq!(three_laps_gap(at(4, 0, 178), &records), Some(s(-2)));
        // Equal to the best, as when it was just set: against the second.
        assert_eq!(three_laps_gap(at(4, 0, 180), &records), Some(s(-5)));
        assert_eq!(three_laps_gap(at(0, 0, 3), &records), None);
        assert_eq!(three_laps_gap(at(1, 1, 3), &Records::default()), None);
    }

    #[test]
    fn free_practice_compares_with_the_best_lap() {
        let records = records();
        // In the lap: 45 s since its start against the record's first two sectors, 39 s.
        assert_eq!(
            practice_gap(at(1, 2, 145), s(100), None, &records),
            Some(s(6))
        );
        // At the line: the lap just driven.
        assert_eq!(
            practice_gap(at(1, 0, 160), s(160), Some(s(61)), &records),
            Some(s(2))
        );
        assert_eq!(
            practice_gap(at(1, 0, 160), s(160), Some(s(59)), &records),
            Some(s(-1))
        );
    }
}
