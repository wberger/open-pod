// SPDX-License-Identifier: GPL-3.0-or-later
//! `.BRT` / `.BRE` / `.BRM` / `.BRH` track records.
//!
//! One block of `0xE5C` bytes, read and written whole.

use open_pod_math::Fixed;
use open_pod_pbdf::{BlockSize, PbdfBuilder, PbdfFile, PbdfKey, Reader, Writer};

use crate::{FormatError, Result};

const KEY: PbdfKey = PbdfKey(0xEAFA);
const BLOCK_SIZE: usize = 0x1000;
/// Entries of each table.
const ENTRIES: usize = 15;
const NAME_SIZE: usize = 20;
/// Laps and sectors kept per entry.
const SPLITS: usize = 8;
/// Sector tables.
pub const SECTORS: usize = 5;
/// Laps of the best race's detail (PODX3DFX).
pub const BEST_RACE_LAPS: usize = 3;
/// What a detail lap keeps before its sector times: 20 name bytes and a time, unread.
const DETAIL_HEAD: usize = NAME_SIZE + 4;

/// A best race: who, the total and its laps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TotalRecord {
    /// The driver.
    pub name: String,
    /// The race time.
    pub total: Fixed,
    /// The lap times.
    pub laps: [Fixed; SPLITS],
}

/// A best lap: who, the time and its sectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LapRecord {
    /// The driver.
    pub name: String,
    /// The lap time.
    pub lap: Fixed,
    /// The sector times.
    pub sectors: [Fixed; SPLITS],
}

/// A best sector time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectorRecord {
    /// The driver.
    pub name: String,
    /// The time.
    pub time: Fixed,
}

/// The names of the generated records.
pub const DEFAULT_NAMES: [&str; 21] = [
    "Jos", "Antonio", "Toshio", "Slider", "Val", "Rage", "Nitro", "Chris", "Blade", "Luigi",
    "Jackal", "Lazer", "Warp", "Viper", "Slate", "Ken-Ichi", "Diamond", "Marco", "Raze", "Shane",
    "Maverick",
];
/// A generated table's steps: the reference time over this many (15 · 4).
const STEPS: i32 = 60;
/// The laps of a generated best race.
const GENERATED_LAPS: usize = 3;

/// The records of a track, best first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    /// Best races.
    pub totals: Vec<TotalRecord>,
    /// Best laps.
    pub laps: Vec<LapRecord>,
    /// Best times per sector.
    pub sectors: [Vec<SectorRecord>; SECTORS],
    /// The sector times of each lap of the best race: Time Attack's gaps within a lap compare with
    /// them.
    pub best_race_splits: [[Fixed; SPLITS]; BEST_RACE_LAPS],
    /// The parts of the last total entered: its laps (`+0x349`).
    pub total_parts: u8,
    /// The parts of the last lap entered: its sectors.
    pub lap_parts: u8,
}

impl Records {
    /// Decrypts and parses a file.
    pub fn from_file_bytes(bytes: &[u8]) -> Result<Self> {
        let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
        let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
        Self::parse(&mut r)
    }

    fn parse(r: &mut Reader<'_>) -> Result<Self> {
        let totals = (0..ENTRIES)
            .map(|_| {
                Ok(TotalRecord {
                    name: r.fixed_string(NAME_SIZE)?,
                    total: r.fixed()?,
                    laps: splits(r)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let [total_count, total_parts, _, _] = r.array()?;
        let mut best_race_splits = [[Fixed::ZERO; SPLITS]; BEST_RACE_LAPS];
        for lap in &mut best_race_splits {
            r.skip(DETAIL_HEAD)?;
            *lap = splits(r)?;
        }

        let laps = (0..ENTRIES)
            .map(|_| {
                Ok(LapRecord {
                    name: r.fixed_string(NAME_SIZE)?,
                    lap: r.fixed()?,
                    sectors: splits(r)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let [lap_count, lap_parts, _, _] = r.array()?;

        let mut sectors: [Vec<SectorRecord>; SECTORS] = Default::default();
        for table in &mut sectors {
            let entries = (0..ENTRIES)
                .map(|_| {
                    Ok(SectorRecord {
                        name: r.fixed_string(NAME_SIZE)?,
                        time: r.fixed()?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            let [count, _, _, _] = r.array()?;
            *table = kept(entries, count);
        }
        Ok(Self {
            totals: kept(totals, total_count),
            laps: kept(laps, lap_count),
            sectors,
            best_race_splits,
            total_parts,
            lap_parts,
        })
    }
}

impl Records {
    /// The file, encrypted, as the game writes it at a race's end: the whole block, entries past a
    /// table's count zero.
    #[must_use]
    pub fn to_file_bytes(&self) -> Vec<u8> {
        let block = BlockSize::new(BLOCK_SIZE).expect("the records' block size");
        PbdfBuilder::new(KEY, block).section(self.payload()).build()
    }

    fn payload(&self) -> Vec<u8> {
        let mut w = Writer::new();
        for k in 0..ENTRIES {
            match self.totals.get(k) {
                Some(e) => entry(&mut w, &e.name, e.total, &e.laps),
                None => blank(&mut w, SPLITS),
            }
        }
        w.bytes(&[count(&self.totals), self.total_parts, 0, 0]);
        for lap in &self.best_race_splits {
            w.bytes(&[0; DETAIL_HEAD]);
            times(&mut w, lap);
        }
        for k in 0..ENTRIES {
            match self.laps.get(k) {
                Some(e) => entry(&mut w, &e.name, e.lap, &e.sectors),
                None => blank(&mut w, SPLITS),
            }
        }
        w.bytes(&[count(&self.laps), self.lap_parts, 0, 0]);
        for table in &self.sectors {
            for k in 0..ENTRIES {
                match table.get(k) {
                    Some(e) => entry(&mut w, &e.name, e.time, &[]),
                    None => blank(&mut w, 0),
                }
            }
            w.bytes(&[count(table), 0, 0, 0]);
        }
        w.into_bytes()
    }
}

fn count<T>(entries: &[T]) -> u8 {
    entries.len().min(ENTRIES) as u8
}

/// `{name[20], time, times[]}`.
fn entry(w: &mut Writer, name: &str, time: Fixed, parts: &[Fixed]) {
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(NAME_SIZE, 0);
    w.bytes(&bytes).fixed(time);
    times(w, parts);
}

fn blank(w: &mut Writer, parts: usize) {
    w.bytes(&vec![0; NAME_SIZE + 4 + parts * 4]);
}

fn times(w: &mut Writer, parts: &[Fixed]) {
    for &t in parts {
        w.fixed(t);
    }
}

impl Records {
    /// The Time Attack records of a track without a file, from its reference times (`.tim`): the
    /// average lap and each sector's average.
    ///
    /// ```text
    /// lap k     = avg + k · (avg / 60)                      k = 0 … 14
    /// total k   = 3 · lap + 3 · (lap >> 4), in three equal laps, the last the rest
    /// sector s k = part[s] + k · (part[s] / 60)
    /// a lap's sectors: lap · part[s] / Σ part, the last the rest
    /// ```
    ///
    /// Names come from [`DEFAULT_NAMES`] by `draw() % 21`, repeats allowed; `draw` is the game's
    /// `rand`, seeded from the clock. The shipped `.BRT` files are such tables.
    #[must_use]
    pub fn generated(lap_avg: Fixed, part_avg: &[Fixed], mut draw: impl FnMut() -> u32) -> Self {
        let mut name = || DEFAULT_NAMES[draw() as usize % DEFAULT_NAMES.len()].to_owned();
        let parts = &part_avg[..part_avg.len().min(SECTORS)];
        let mut records = Self {
            total_parts: GENERATED_LAPS as u8,
            lap_parts: parts.len() as u8,
            ..Self::default()
        };
        let (base, step) = (lap_avg.raw(), lap_avg.raw() / STEPS);
        for k in 0..ENTRIES as i32 {
            let lap = base + k * step;
            let total = 3 * lap + 3 * (lap >> 4);
            let even = total / GENERATED_LAPS as i32;
            let mut laps = [Fixed::ZERO; SPLITS];
            laps[..GENERATED_LAPS].fill(Fixed::from_raw(even));
            laps[GENERATED_LAPS - 1] = Fixed::from_raw(total - 2 * even);
            records.laps.push(LapRecord {
                name: name(),
                lap: Fixed::from_raw(lap),
                sectors: spread(lap, parts),
            });
            records.totals.push(TotalRecord {
                name: name(),
                total: Fixed::from_raw(total),
                laps,
            });
        }
        for (s, part) in parts.iter().enumerate() {
            let (base, step) = (part.raw(), part.raw() / STEPS);
            records.sectors[s] = (0..ENTRIES as i32)
                .map(|k| SectorRecord {
                    name: name(),
                    time: Fixed::from_raw(base + k * step),
                })
                .collect();
        }
        records.best_race_splits = [records.laps[0].sectors; BEST_RACE_LAPS];
        records
    }

    /// Enters a race total where it ranks, with each lap's sector times. A new best also becomes
    /// the best race's detail. Gives the rank from 1, or `None` when it does not rank.
    pub fn insert_total(
        &mut self,
        name: &str,
        total: Fixed,
        laps: &[Fixed],
        splits: &[Vec<Fixed>],
    ) -> Option<usize> {
        let entry = TotalRecord {
            name: name.to_owned(),
            total,
            laps: split_times(laps),
        };
        let rank = insert(&mut self.totals, entry, |e| (e.total, e.name.as_str()));
        if rank.is_some() {
            self.total_parts = parts(laps);
        }
        if rank == Some(1) {
            for (detail, lap) in self.best_race_splits.iter_mut().zip(splits) {
                *detail = split_times(lap);
            }
        }
        rank
    }

    /// Enters a lap where it ranks, with its sector times.
    pub fn insert_lap(&mut self, name: &str, lap: Fixed, sectors: &[Fixed]) -> Option<usize> {
        let entry = LapRecord {
            name: name.to_owned(),
            lap,
            sectors: split_times(sectors),
        };
        let rank = insert(&mut self.laps, entry, |e| (e.lap, e.name.as_str()));
        if rank.is_some() {
            self.lap_parts = parts(sectors);
        }
        rank
    }

    /// Enters a sector's time where it ranks in that sector's table; `None` for a sector past the
    /// tables.
    pub fn insert_sector(&mut self, sector: usize, name: &str, time: Fixed) -> Option<usize> {
        let entry = SectorRecord {
            name: name.to_owned(),
            time,
        };
        insert(self.sectors.get_mut(sector)?, entry, |e| {
            (e.time, e.name.as_str())
        })
    }
}

/// The list stays fastest first and at most 15 long; a time placed before a slower one is not
/// entered twice by the same name; a negative time is not entered.
fn insert<T>(list: &mut Vec<T>, entry: T, key: impl Fn(&T) -> (Fixed, &str)) -> Option<usize> {
    let (time, name) = key(&entry);
    if time < Fixed::ZERO {
        return None;
    }
    let at = match list.iter().position(|e| key(e).0 > time) {
        None if list.len() >= ENTRIES => return None,
        // Slower than all: appended, unchecked.
        None => list.len(),
        Some(at)
            if at
                .checked_sub(1)
                .is_some_and(|above| key(&list[above]) == (time, name)) =>
        {
            return None;
        }
        Some(at) => at,
    };
    list.insert(at, entry);
    list.truncate(ENTRIES);
    Some(at + 1)
}

/// A lap spread over its sectors by their averages: each truncated, the last the rest.
fn spread(lap: i32, parts: &[Fixed]) -> [Fixed; SPLITS] {
    let mut out = [Fixed::ZERO; SPLITS];
    let sum: i32 = parts.iter().map(|p| p.raw()).sum();
    let Some(last) = parts.len().checked_sub(1) else {
        return out;
    };
    let mut given = 0;
    for (slot, part) in out.iter_mut().zip(&parts[..last]) {
        let share = (f64::from(part.raw()) / f64::from(sum) * f64::from(lap)) as i32;
        *slot = Fixed::from_raw(share);
        given += share;
    }
    out[last] = Fixed::from_raw(lap - given);
    out
}

/// The parts an entry keeps.
fn parts(times: &[Fixed]) -> u8 {
    times.len().min(SPLITS) as u8
}

/// The first times, the rest zero.
fn split_times(times: &[Fixed]) -> [Fixed; SPLITS] {
    let mut out = [Fixed::ZERO; SPLITS];
    for (slot, &time) in out.iter_mut().zip(times) {
        *slot = time;
    }
    out
}

fn splits(r: &mut Reader<'_>) -> Result<[Fixed; SPLITS]> {
    let mut times = [Fixed::ZERO; SPLITS];
    for time in &mut times {
        *time = r.fixed()?;
    }
    Ok(times)
}

/// The first `count` entries: the rest is stale.
fn kept<T>(mut entries: Vec<T>, count: u8) -> Vec<T> {
    entries.truncate(usize::from(count));
    entries
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::{PbdfBuilder, Writer};

    use super::*;

    /// The game's block size.
    const PAYLOAD: usize = 0xE5C;

    #[test]
    fn totals_enter_where_they_rank() {
        let mut records = Records::default();
        let second = |s: i32| Fixed::from_int(s);
        assert_eq!(records.insert_total("Ann", second(100), &[], &[]), Some(1));
        assert_eq!(
            records.insert_total("Bob", second(90), &[second(30)], &[]),
            Some(1)
        );
        assert_eq!(records.insert_total("Cid", second(95), &[], &[]), Some(2));
        // The same time by the same name just above is not entered twice.
        assert_eq!(records.insert_total("Cid", second(95), &[], &[]), None);
        let names: Vec<&str> = records.totals.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Bob", "Cid", "Ann"]);
        assert_eq!(records.totals[0].laps[0], second(30));

        for k in 0..20 {
            records.insert_total("Fast", second(k), &[], &[]);
        }
        assert_eq!(records.totals.len(), ENTRIES);
        assert_eq!(records.insert_total("Slow", second(500), &[], &[]), None);
    }

    /// Laps enter as totals do, with their sector times (the lap line).
    #[test]
    fn laps_enter_where_they_rank() {
        let mut records = Records::default();
        let second = |s: i32| Fixed::from_int(s);
        assert_eq!(
            records.insert_lap("Ann", second(50), &[second(20)]),
            Some(1)
        );
        assert_eq!(records.insert_lap("Bob", second(55), &[]), Some(2));
        assert_eq!(records.insert_lap("Cid", second(45), &[]), Some(1));
        // Placed before a slower lap, the same lap by the same name is not entered twice;
        // appended after all, it is.
        assert_eq!(records.insert_lap("Cid", second(45), &[]), None);
        assert_eq!(records.insert_lap("Bob", second(55), &[]), Some(4));
        let laps: Vec<(&str, Fixed)> = records
            .laps
            .iter()
            .map(|l| (l.name.as_str(), l.lap))
            .collect();
        let expected = [("Cid", 45), ("Ann", 50), ("Bob", 55), ("Bob", 55)];
        assert_eq!(laps, expected.map(|(n, t)| (n, second(t))));
        assert_eq!(records.laps[1].sectors[0], second(20));
    }

    /// Sectors keep a table each, ranked as laps.
    #[test]
    fn sector_times_enter_their_sectors_table() {
        let mut records = Records::default();
        let second = |s: i32| Fixed::from_int(s);
        assert_eq!(records.insert_sector(2, "Ann", second(14)), Some(1));
        assert_eq!(records.insert_sector(2, "Bob", second(13)), Some(1));
        assert_eq!(records.insert_sector(0, "Bob", second(20)), Some(1));
        assert_eq!(records.sectors[2][1].name, "Ann");
        assert_eq!(records.sectors[1], []);
        assert_eq!(records.insert_sector(SECTORS, "Bob", second(1)), None);
    }

    fn entry(w: &mut Writer, name: &str, time: i32, splits: usize) {
        let mut bytes = name.as_bytes().to_vec();
        bytes.resize(NAME_SIZE, 0);
        w.bytes(&bytes).i32(time);
        for k in 0..splits {
            w.i32(k as i32);
        }
    }

    #[test]
    fn keeps_the_counted_entries() {
        let mut w = Writer::new();
        for k in 0..ENTRIES {
            entry(&mut w, "Luigi", 100 + k as i32, SPLITS);
        }
        w.bytes(&[2, 3, 0, 0]);
        for lap in 0..BEST_RACE_LAPS {
            entry(&mut w, "Luigi", 30 + lap as i32, SPLITS);
        }
        for k in 0..ENTRIES {
            entry(&mut w, "Jos", 50 + k as i32, SPLITS);
        }
        w.bytes(&[1, 4, 0, 0]);
        for _ in 0..SECTORS {
            for k in 0..ENTRIES {
                entry(&mut w, "Val", 10 + k as i32, 0);
            }
            w.bytes(&[3, 0, 0, 0]);
        }
        let payload = w.into_bytes();
        assert_eq!(payload.len(), PAYLOAD);
        let file = PbdfBuilder::new(KEY, BlockSize::new(BLOCK_SIZE).unwrap())
            .section(payload)
            .build();

        let records = Records::from_file_bytes(&file).unwrap();
        assert_eq!(records.totals.len(), 2);
        assert_eq!(records.totals[1].total, Fixed::from_raw(101));
        assert_eq!(records.laps.len(), 1);
        assert_eq!(records.laps[0].name, "Jos");
        assert_eq!(records.sectors[4].len(), 3);
        assert_eq!(records.best_race_splits[2][5], Fixed::from_raw(5));
    }

    /// A new best race becomes the detail; a slower one leaves it.
    #[test]
    fn a_new_best_race_keeps_its_sectors() {
        let mut records = Records::default();
        let second = |s: i32| Fixed::from_int(s);
        let splits = vec![vec![second(20), second(21)], vec![second(19)]];
        records.insert_total("Ann", second(100), &[], &splits);
        records.insert_total("Bob", second(110), &[], &[vec![second(1)]]);
        assert_eq!(records.best_race_splits[0][1], second(21));
        assert_eq!(records.best_race_splits[1][0], second(19));
    }
}
