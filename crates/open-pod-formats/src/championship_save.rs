// SPDX-License-Identifier: GPL-3.0-or-later
//! `Data\ChShip\POD<slot>.<type>`: a saved championship. The game's own memory, written as it is.
//! ```text
//! char    name[0x20]
//! state   0x68 bytes              "POD Cshp", races, done, humans, AI, mode, laps,
//!                                 difficulty, damage, tracks[16]
//! setup   cars[8] (0x1A8 each)    player 1's, then u8 stored[8]
//! setup   cars[8]                 player 2's, then u8 stored[8]
//! u8      gearbox[2]              racer +0xC4 of players 1 and 2
//! racer   [humans + AI]           0x18C bytes, then the start's marks, then the end's
//! u16     mirrored                bit i: race i mirrored
//! ```

use open_pod_math::Fixed;
use open_pod_pbdf::{Reader, Writer};

use crate::car::CarSettings;
use crate::{FormatError, Result};

/// Save slots.
pub const SLOTS: usize = 16;
/// The name's bytes; the menus type at most 8 characters.
pub const NAME_SIZE: usize = 0x20;
/// The state's mark, never checked on reading.
const SIGNATURE: &[u8; 8] = b"POD Cshp";
/// The track list's length.
pub const RACES: usize = 16;
/// Car slots per player.
pub const CARS: usize = 8;
/// Players with a car table.
pub const PLAYERS: usize = 2;
/// A racer's name and car name bytes.
const RACER_NAME_SIZE: usize = 0x40;
/// Damage marks a racer keeps at most.
pub const MOST_MARKS: usize = 10;
/// Damage zones, each with its piece's hit points.
pub const ZONES: usize = 6;
/// The motor curve's entries.
pub const CURVE: usize = 64;
/// Gear ratios: reverse, then up to seven forward.
pub const RATIOS: usize = 8;
/// Wheels with their grip.
pub const WHEELS: usize = 4;
/// Laps the progress record keeps times of (`+0x18 + lap·4`); lap 0 is the run up to the line.
pub const PROGRESS_LAPS: usize = 9;
/// Laps the progress record keeps splits of (`+0x3C`).
pub const SPLIT_LAPS: usize = 8;
/// Sectors per lap.
pub const SECTORS: usize = 4;

/// Sizes the reader checks.
const SETUP_SIZE: usize = 0x1A8;
const RACER_SIZE: usize = 0x18C;
const PROGRESS_SIZE: usize = 0xBC;
/// The setting curves' parameters (+0x15C).
pub const CURVE_PARAMETERS: usize = (0x194 - 0x15C) / 4;

/// The kinds of championship, by file extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    /// `.NS`.
    Simple,
    /// `.CS`.
    Custom,
    /// `.TS`.
    RandomTracks,
    /// `.VS`.
    RandomCars,
    /// `.RS`.
    RandomBoth,
}

impl SaveKind {
    /// The file name of a slot: `POD3.NS`.
    #[must_use]
    pub fn file_name(self, slot: usize) -> String {
        let extension = match self {
            Self::Simple => "NS",
            Self::Custom => "CS",
            Self::RandomTracks => "TS",
            Self::RandomCars => "VS",
            Self::RandomBoth => "RS",
        };
        format!("POD{slot}.{extension}")
    }
}

/// A car's stored setup: what the game puts into the race car.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupRecord {
    /// Torque per RPM/256.
    pub motor_curve: [Fixed; CURVE],
    /// Reverse, then the forward gears.
    pub ratios: [Fixed; RATIOS],
    /// Forward gears.
    pub gears: u32,
    /// Largest steering angle.
    pub steer_max: Fixed,
    /// Steering rate.
    pub steer_speed: Fixed,
    /// Steering return factor.
    pub steer_recall: Fixed,
    /// Brake build-up rate.
    pub brake_rate: Fixed,
    /// The wheels' mean radius, which scales the brakes.
    pub mean_radius: Fixed,
    /// Largest brake torque.
    pub brake_max: Fixed,
    /// Each wheel's grip, x then y.
    pub grip: [(Fixed, Fixed); WHEELS],
    /// The setting curves' parameters, as the game sets them.
    pub curve_parameters: [i32; CURVE_PARAMETERS],
    /// The five values it was made from (+0x194).
    pub settings: CarSettings,
}

impl Default for SetupRecord {
    fn default() -> Self {
        Self {
            motor_curve: [Fixed::ZERO; CURVE],
            ratios: [Fixed::ZERO; RATIOS],
            gears: 0,
            steer_max: Fixed::ZERO,
            steer_speed: Fixed::ZERO,
            steer_recall: Fixed::ZERO,
            brake_rate: Fixed::ZERO,
            mean_radius: Fixed::ZERO,
            brake_max: Fixed::ZERO,
            grip: [(Fixed::ZERO, Fixed::ZERO); WHEELS],
            curve_parameters: [0; CURVE_PARAMETERS],
            settings: CarSettings::default(),
        }
    }
}

/// A player's car slots: each car's setup and whether it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupTable {
    /// By car slot.
    pub cars: [SetupRecord; CARS],
    /// The car has a setup: the race uses it, not its file's values.
    pub stored: [bool; CARS],
}

/// A damage mark as the HUD keeps it: zone, glyph, level, packed place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarkRecord {
    /// Its zone bit.
    pub zone: u8,
    /// The `/sd` glyph.
    pub glyph: u8,
    /// 0 to 2: the piece's state.
    pub level: u8,
    /// `((x + 1000) & 0xFFF) << 16 | ((y + 1000) & 0xFFF)`.
    pub place: u32,
}

/// A car's damage carried between races: its marks and its pieces' hit points.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CarriedRecord {
    /// In the HUD's order.
    pub marks: Vec<MarkRecord>,
    /// By zone bit index.
    pub hit_points: [i32; ZONES],
}

/// A racer's progress in the last race.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgressRecord {
    /// −1: detection off.
    pub wrong_way: i32,
    /// Bits 0–3: bit 0 finished, bit 1 retired.
    pub status: u8,
    /// From 1.
    pub rank: u8,
    /// 0 before the first crossing, laps + 1 finished.
    pub lap: u8,
    /// The sector of the lap.
    pub sector: u8,
    /// The split slot: a pointer of the game that wrote it.
    pub split_slot: u32,
    /// When the lap started; the total once finished.
    pub lap_start: Fixed,
    /// When the sector started.
    pub sector_start: Fixed,
    /// By lap from 1; entry 0 the run up to the line, outside the total.
    pub lap_times: [Fixed; PROGRESS_LAPS],
    /// By lap from 1.
    pub splits: [[Fixed; SECTORS]; SPLIT_LAPS],
}

impl Default for ProgressRecord {
    fn default() -> Self {
        Self {
            wrong_way: 0,
            status: 0,
            rank: 0,
            lap: 0,
            sector: 0,
            split_slot: 0,
            lap_start: Fixed::ZERO,
            sector_start: Fixed::ZERO,
            lap_times: [Fixed::ZERO; PROGRESS_LAPS],
            splits: [[Fixed::ZERO; SECTORS]; SPLIT_LAPS],
        }
    }
}

/// A racer and its championship.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RacerRecord {
    /// The driver.
    pub name: String,
    /// The car's name.
    pub car_name: String,
    /// The grid slot a restart puts it back on.
    pub start: u8,
    /// Its car's slot (+0xC0).
    pub car: u32,
    /// Its team (+0xC8).
    pub team: u32,
    /// Championship points and time.
    pub points: i32,
    /// The race times' sum.
    pub time: Fixed,
    /// The damage the last race ended with.
    pub end: CarriedRecord,
    /// The damage the last race started with.
    pub start_damage: CarriedRecord,
    /// Its last race.
    pub progress: ProgressRecord,
}

/// The championship's state (0x68 bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChampionshipState {
    /// The races of the championship.
    pub races: u32,
    /// The races done.
    pub done: u32,
    /// Human players.
    pub humans: u32,
    /// Computer drivers.
    pub computers: u32,
    /// The championship's mode flags.
    pub mode: u32,
    /// Laps of each race.
    pub laps: u32,
    /// 1 Easy, 2 Normal, 4 Hard.
    pub difficulty: u32,
    /// The damage mode.
    pub damage: u32,
    /// Track indices; −1 unused.
    pub tracks: [i32; RACES],
}

/// A saved championship.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChampionshipSave {
    /// As typed in the slot.
    pub name: String,
    /// Races, rules and tracks.
    pub state: ChampionshipState,
    /// The players' car slots.
    pub setups: [SetupTable; PLAYERS],
    /// Racer +0xC4 of the players: 2 manual, 4 automatic.
    pub gearboxes: [u8; PLAYERS],
    /// Humans first, then the computer drivers.
    pub racers: Vec<RacerRecord>,
    /// Bit i: race i mirrored.
    pub mirrored: u16,
}

/// The name alone, for the slot lists.
///
/// # Errors
///
/// When the file is shorter than its name.
pub fn read_name(bytes: &[u8]) -> Result<String> {
    Ok(Reader::new(bytes).fixed_string(NAME_SIZE)?)
}

fn fixeds<const N: usize>(r: &mut Reader<'_>) -> Result<[Fixed; N]> {
    let mut values = [Fixed::ZERO; N];
    for value in &mut values {
        *value = r.fixed()?;
    }
    Ok(values)
}

fn count(value: u32, most: usize, what: &'static str) -> Result<usize> {
    usize::try_from(value)
        .ok()
        .filter(|&n| n <= most)
        .ok_or_else(|| FormatError::invalid(what, value))
}

impl SetupRecord {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let start = r.position();
        let motor_curve = fixeds(r)?;
        let ratios = fixeds(r)?;
        let gears = r.u32()?;
        let [
            steer_max,
            steer_speed,
            steer_recall,
            brake_rate,
            mean_radius,
            brake_max,
        ] = fixeds(r)?;
        let mut grip = [(Fixed::ZERO, Fixed::ZERO); WHEELS];
        for wheel in &mut grip {
            *wheel = (r.fixed()?, r.fixed()?);
        }
        let mut curve_parameters = [0; CURVE_PARAMETERS];
        for value in &mut curve_parameters {
            *value = r.i32()?;
        }
        let [accelerate, brakes, grip_value, handling, speed] =
            [r.i32()?, r.i32()?, r.i32()?, r.i32()?, r.i32()?];
        debug_assert_eq!(r.position(), start + SETUP_SIZE);
        Ok(Self {
            motor_curve,
            ratios,
            gears,
            steer_max,
            steer_speed,
            steer_recall,
            brake_rate,
            mean_radius,
            brake_max,
            grip,
            curve_parameters,
            settings: CarSettings {
                accelerate,
                brakes,
                grip: grip_value,
                handling,
                speed,
            },
        })
    }

    fn write(&self, w: &mut Writer) {
        let start = w.len();
        for &value in self.motor_curve.iter().chain(&self.ratios) {
            w.fixed(value);
        }
        w.u32(self.gears);
        for value in [
            self.steer_max,
            self.steer_speed,
            self.steer_recall,
            self.brake_rate,
            self.mean_radius,
            self.brake_max,
        ] {
            w.fixed(value);
        }
        for &(x, y) in &self.grip {
            w.fixed(x).fixed(y);
        }
        let s = &self.settings;
        let settings = [s.accelerate, s.brakes, s.grip, s.handling, s.speed];
        for &value in self.curve_parameters.iter().chain(&settings) {
            w.i32(value);
        }
        debug_assert_eq!(w.len(), start + SETUP_SIZE);
    }
}

impl SetupTable {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut table = Self::default();
        for car in &mut table.cars {
            *car = SetupRecord::read(r)?;
        }
        for stored in &mut table.stored {
            *stored = r.u8()? != 0;
        }
        Ok(table)
    }

    fn write(&self, w: &mut Writer) {
        for car in &self.cars {
            car.write(w);
        }
        for &stored in &self.stored {
            w.u8(u8::from(stored));
        }
    }
}

/// A mark's place is kept 1000 up, in 12 bits.
const PLACE_OFFSET: i32 = 1000;
const PLACE_MASK: u32 = 0xFFF;

impl MarkRecord {
    /// A place packed: `(25, -47)` → `0x0401_03B9`.
    #[must_use]
    pub fn pack_place((x, y): (i32, i32)) -> u32 {
        let packed = |v: i32| (v + PLACE_OFFSET) as u32 & PLACE_MASK;
        packed(x) << 16 | packed(y)
    }

    /// The place unpacked.
    #[must_use]
    pub fn point(self) -> (i32, i32) {
        let unpacked = |v: u32| (v & PLACE_MASK) as i32 - PLACE_OFFSET;
        (unpacked(self.place >> 16), unpacked(self.place))
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let [zone, glyph, _, level] = r.array()?;
        Ok(Self {
            zone,
            glyph,
            level,
            place: r.u32()?,
        })
    }

    fn write(self, w: &mut Writer) {
        w.bytes(&[self.zone, self.glyph, 0, self.level])
            .u32(self.place);
    }
}

impl ProgressRecord {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let start = r.position();
        let wrong_way = r.i32()?;
        let [status, ..] = r.array::<4>()?;
        let [position, ..] = r.array::<4>()?;
        let split_slot = r.u32()?;
        let lap_start = r.fixed()?;
        let sector_start = r.fixed()?;
        let lap_times = fixeds(r)?;
        let mut splits = [[Fixed::ZERO; SECTORS]; SPLIT_LAPS];
        for lap in &mut splits {
            *lap = fixeds(r)?;
        }
        debug_assert_eq!(r.position(), start + PROGRESS_SIZE);
        Ok(Self {
            wrong_way,
            status: status & 0xF,
            rank: status >> 4,
            lap: position & 0xF,
            sector: position >> 4,
            split_slot,
            lap_start,
            sector_start,
            lap_times,
            splits,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.i32(self.wrong_way)
            .u32(u32::from(self.status & 0xF | self.rank << 4))
            .u32(u32::from(self.lap & 0xF | self.sector << 4))
            .u32(self.split_slot)
            .fixed(self.lap_start)
            .fixed(self.sector_start);
        for &time in self.lap_times.iter().chain(self.splits.iter().flatten()) {
            w.fixed(time);
        }
    }
}

impl RacerRecord {
    /// The record, then the start's marks, then the end's.
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let start = r.position();
        let name = r.fixed_string(RACER_NAME_SIZE)?;
        let car_name = r.fixed_string(RACER_NAME_SIZE)?;
        let [start_slot, ..] = r.array::<4>()?;
        let car = r.u32()?;
        r.skip(4)?;
        let team = r.u32()?;
        let mut end_points = [0; ZONES];
        for value in &mut end_points {
            *value = r.i32()?;
        }
        let mut start_points = [0; ZONES];
        for value in &mut start_points {
            *value = r.i32()?;
        }
        let points = r.i32()?;
        let time = r.fixed()?;
        let end_marks = count(r.u32()?, MOST_MARKS, "end marks")?;
        let start_marks = count(r.u32()?, MOST_MARKS, "start marks")?;
        let progress = ProgressRecord::read(r)?;
        debug_assert_eq!(r.position(), start + RACER_SIZE);
        let mut marks = |n: usize| {
            (0..n)
                .map(|_| MarkRecord::read(r))
                .collect::<Result<Vec<_>>>()
        };
        let start_damage = CarriedRecord {
            marks: marks(start_marks)?,
            hit_points: start_points,
        };
        let end = CarriedRecord {
            marks: marks(end_marks)?,
            hit_points: end_points,
        };
        Ok(Self {
            name,
            car_name,
            start: start_slot,
            car,
            team,
            points,
            time,
            end,
            start_damage,
            progress,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.fixed_string(&self.name, RACER_NAME_SIZE);
        w.fixed_string(&self.car_name, RACER_NAME_SIZE);
        w.bytes(&[self.start, 0, 0, 0])
            .u32(self.car)
            .u32(0)
            .u32(self.team);
        for &value in self
            .end
            .hit_points
            .iter()
            .chain(&self.start_damage.hit_points)
        {
            w.i32(value);
        }
        w.i32(self.points)
            .fixed(self.time)
            .u32(self.end.marks.len() as u32)
            .u32(self.start_damage.marks.len() as u32);
        self.progress.write(w);
        for &mark in self.start_damage.marks.iter().chain(&self.end.marks) {
            mark.write(w);
        }
    }
}

impl ChampionshipState {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        r.skip(SIGNATURE.len())?;
        let [
            races,
            done,
            humans,
            computers,
            mode,
            laps,
            difficulty,
            damage,
        ] = [
            r.u32()?,
            r.u32()?,
            r.u32()?,
            r.u32()?,
            r.u32()?,
            r.u32()?,
            r.u32()?,
            r.u32()?,
        ];
        let mut tracks = [0; RACES];
        for track in &mut tracks {
            *track = r.i32()?;
        }
        Ok(Self {
            races,
            done,
            humans,
            computers,
            mode,
            laps,
            difficulty,
            damage,
            tracks,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.bytes(SIGNATURE);
        for value in [
            self.races,
            self.done,
            self.humans,
            self.computers,
            self.mode,
            self.laps,
            self.difficulty,
            self.damage,
        ] {
            w.u32(value);
        }
        for &track in &self.tracks {
            w.i32(track);
        }
    }

    /// Humans and computer drivers: the racer records.
    fn racers(&self) -> Result<usize> {
        count(self.humans + self.computers, CARS, "racers")
    }
}

impl ChampionshipSave {
    /// Reads a save.
    ///
    /// # Errors
    ///
    /// When the file ends early or counts more racers or marks than the game keeps.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let name = r.fixed_string(NAME_SIZE)?;
        let state = ChampionshipState::read(&mut r)?;
        let setups = [SetupTable::read(&mut r)?, SetupTable::read(&mut r)?];
        let gearboxes = r.array()?;
        let racers = (0..state.racers()?)
            .map(|_| RacerRecord::read(&mut r))
            .collect::<Result<Vec<_>>>()?;
        let mirrored = r.u16()?;
        Ok(Self {
            name,
            state,
            setups,
            gearboxes,
            racers,
            mirrored,
        })
    }

    /// Writes a save.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.fixed_string(&self.name, NAME_SIZE);
        self.state.write(&mut w);
        for table in &self.setups {
            table.write(&mut w);
        }
        w.bytes(&self.gearboxes);
        for racer in &self.racers {
            racer.write(&mut w);
        }
        w.u16(self.mirrored);
        w.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ChampionshipSave {
        let mark = MarkRecord {
            zone: 0x10,
            glyph: b'=',
            level: 1,
            place: 0x0400_0420,
        };
        let mut save = ChampionshipSave {
            name: "SPRING".to_owned(),
            state: ChampionshipState {
                races: 12,
                done: 3,
                humans: 1,
                computers: 1,
                mode: 0x0A,
                laps: 3,
                difficulty: 2,
                damage: 2,
                tracks: [-1; RACES],
            },
            gearboxes: [4, 2],
            mirrored: 0b100,
            ..ChampionshipSave::default()
        };
        save.state.tracks[..4].copy_from_slice(&[0, 1, 2, 3]);
        save.setups[0].stored[2] = true;
        save.setups[0].cars[2].settings.speed = 61;
        save.setups[0].cars[2].motor_curve[33] = Fixed::from_int(9);
        assert_eq!(MarkRecord::pack_place((25, -47)), 0x0401_03B9);
        let packed = MarkRecord {
            place: 0x03F3_03E7,
            ..mark
        };
        assert_eq!(packed.point(), (11, -1));
        save.racers = vec![
            RacerRecord {
                name: "Player".to_owned(),
                car_name: "ARC".to_owned(),
                car: 2,
                points: 21,
                time: Fixed::from_int(400),
                end: CarriedRecord {
                    marks: vec![mark, mark],
                    hit_points: [1, 2, 3, 4, 5, 6],
                },
                start_damage: CarriedRecord {
                    marks: vec![mark],
                    hit_points: [6; ZONES],
                },
                progress: ProgressRecord {
                    status: 1,
                    rank: 2,
                    lap: 4,
                    lap_start: Fixed::from_int(150),
                    ..ProgressRecord::default()
                },
                ..RacerRecord::default()
            },
            RacerRecord {
                name: "Viper".to_owned(),
                start: 1,
                ..RacerRecord::default()
            },
        ];
        save
    }

    /// The sizes the reader checks, and every field back as written.
    #[test]
    fn a_save_reads_back_as_written() {
        let save = sample();
        let bytes = save.to_bytes();
        let marks = 3 * 8;
        let expected = NAME_SIZE
            + 0x68
            + PLAYERS * (CARS * SETUP_SIZE + CARS)
            + PLAYERS
            + 2 * RACER_SIZE
            + marks
            + 2;
        assert_eq!(bytes.len(), expected);
        assert_eq!(&bytes[NAME_SIZE..NAME_SIZE + 8], SIGNATURE);
        assert_eq!(ChampionshipSave::parse(&bytes).unwrap(), save);
        assert_eq!(read_name(&bytes).unwrap(), "SPRING");
        assert_eq!(SaveKind::Simple.file_name(3), "POD3.NS");
    }

    #[test]
    fn a_short_file_is_refused() {
        let bytes = sample().to_bytes();
        assert!(ChampionshipSave::parse(&bytes[..bytes.len() - 1]).is_err());
    }
}
