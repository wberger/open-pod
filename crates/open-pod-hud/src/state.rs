// SPDX-License-Identifier: GPL-3.0-or-later
//! What one frame of the HUD shows: the player's car and race.

use open_pod_math::{Fixed, FixedVec3};

/// The gear the game stores for reverse.
pub const REVERSE: u8 = 8;

/// The player's car.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CarState {
    /// Speed along the heading, units per second (`dot(X, velocity)`).
    pub speed: Fixed,
    /// Engine speed.
    pub rpm: Fixed,
    /// Highest engine speed: the rev counter's full scale.
    pub max_rpm: Fixed,
    /// 0 neutral, 1–6, [`REVERSE`].
    pub gear: u8,
}

/// One racer in the ranking.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Racer {
    /// Its name.
    pub name: String,
    /// Its slot, 1 up: picks its colour.
    pub number: u8,
    /// Its lap, 0 before the line.
    pub lap: u8,
    /// Its sector in the lap.
    pub sector: u8,
    /// Finished the race.
    pub finished: bool,
    /// Out of the race: `-------` (status bit 1).
    pub retired: bool,
    /// When its lap started; at the finish its total.
    pub lap_start: Fixed,
    /// Its gap to the leader.
    pub gap: RacerGap,
}

/// A gap to the leader: laps when one or more down, else seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RacerGap {
    /// Laps behind.
    pub laps: i32,
    /// Seconds behind.
    pub time: Fixed,
}

/// Whether the track has driving lines: ranks need them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrivingLines {
    /// As on every race track.
    #[default]
    Present,
    /// The TEST track.
    Absent,
}

/// The kind of run: which blocks the time panel shows and where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Run {
    /// A race: total, laps, lap record (`0x87`).
    #[default]
    Race,
    /// Time Attack over laps: also the total record (`0x187`).
    TimeAttack,
    /// Free practice: the lap's splits, the session's best, the lap and sector records
    /// (`0x2C9`).
    FreePractice,
}

/// Who drives a Time Attack run: one player, or two taking turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Players {
    /// One player.
    #[default]
    One,
    /// Two players, a run each in turn.
    TakingTurns,
}

/// The player's race.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RaceState {
    /// 0 before the line, then 1 up; past [`Self::laps`] when finished.
    pub lap: u8,
    /// The sector in the lap, 0 up.
    pub sector: u8,
    /// Laps of the race.
    pub laps: u8,
    /// Finished the race.
    pub finished: bool,
    /// 1 up.
    pub rank: u8,
    /// The racers in rank order; the player among them.
    pub ranking: Vec<Racer>,
    /// When the current lap started; at the finish the total.
    pub lap_start: Fixed,
    /// The times of the laps done, lap 1 first.
    pub lap_times: Vec<Fixed>,
    /// The race clock.
    pub clock: Fixed,
    /// A network race's last minute, after the first finish: the seconds left.
    pub network_end: Option<u8>,
    /// Driving the wrong way long enough to show the sign.
    pub wrong_way: bool,
    /// The track's best lap, if the records have one.
    pub lap_record: Option<Fixed>,
    /// The player's lap distance on the track graph: counts down to the line.
    pub lap_distance: Fixed,
    /// The player's car.
    pub position: FixedVec3,
    /// Its X axis: where it points.
    pub heading: FixedVec3,
    /// The player's damage marks, in the order the game keeps them.
    pub damage: Vec<DamageMark>,
    /// The player's gap to the car one place ahead, if there is one.
    pub gap_ahead: Option<RacerGap>,
    /// The gap of the car one place behind to the player, if there is one.
    pub gap_behind: Option<RacerGap>,
    /// The other racers, in racer order.
    pub others: Vec<OtherRacer>,
    /// The track's driving lines.
    pub driving_lines: DrivingLines,
    /// The kind of run.
    pub run: Run,
    /// One player, or two taking turns.
    pub players: Players,
    /// When the current sector started.
    pub sector_start: Fixed,
    /// The sector times of each lap begun, lap 1 first.
    pub splits: Vec<Vec<Fixed>>,
    /// In free practice, the lap driven, 1 up.
    pub practice_lap: Option<usize>,
    /// In free practice, the session's best lap (progress +0x20).
    pub session_best: Option<Fixed>,
    /// The track's best total, if the records have one.
    pub total_record: Option<Fixed>,
    /// Each sector's record, if any.
    pub sector_records: Vec<Option<Fixed>>,
}

/// Another racer as the radar and the map show it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OtherRacer {
    /// Its car.
    pub position: FixedVec3,
    /// Its car's X axis.
    pub heading: FixedVec3,
    /// Its slot, 1 up: picks its colour.
    pub number: u8,
    /// 1 up.
    pub rank: u8,
}

/// A damaged zone as the HUD's diagram shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamageMark {
    /// Its zone bit: 0x01 rear right … 0x20 front left.
    pub zone: u8,
    /// The mesh states it went through, 0 to 2.
    pub level: u8,
}

/// The start countdown's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Countdown {
    /// A number, 5 down to 1.
    Number(u8),
    /// "GO!".
    Go,
}

/// A frame of the HUD.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HudState {
    /// The car.
    pub car: CarState,
    /// The race.
    pub race: RaceState,
    /// The countdown, while it runs: the time panel is off then.
    pub countdown: Option<Countdown>,
}
