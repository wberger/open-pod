// SPDX-License-Identifier: GPL-3.0-or-later
//! A network race's start: what the host decides and every machine builds the same race from.
//!
//! ```text
//!  each machine: its humans' cars (Picks) ──▶ host ── + its track, laps, levels ──▶ NetStart
//!  NetStart ──▶ every machine: the same racers on the same grid; its own humans viewed
//! ```

use open_pod_formats::car::CarSettings;
use open_pod_formats::track::TrackDirection;
use open_pod_physics::{DamageMode, Difficulty, Gearbox};
use serde::{Deserialize, Serialize};

use crate::RaceSetup;
use crate::net_race::Route;

#[derive(Serialize, Deserialize)]
#[serde(remote = "Difficulty")]
enum DifficultyDef {
    Easy,
    Normal,
    Hard,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "DamageMode")]
enum DamageDef {
    Off,
    Global,
    Local,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "TrackDirection")]
enum DirectionDef {
    Forward,
    Mirrored,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Gearbox")]
enum GearboxDef {
    Automatic,
    Manual,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CarSettings")]
struct SettingsDef {
    accelerate: i32,
    brakes: i32,
    grip: i32,
    handling: i32,
    speed: i32,
}

/// A human's car in a network race.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NetRacer {
    pub(crate) name: String,
    /// The car's file stem.
    pub(crate) car: String,
    #[serde(with = "SettingsDef")]
    pub(crate) settings: CarSettings,
    #[serde(with = "GearboxDef")]
    pub(crate) gearbox: Gearbox,
}

/// The host's race: the track, its levels, and every human by slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NetStart {
    track: String,
    #[serde(with = "DirectionDef")]
    direction: TrackDirection,
    laps: u8,
    #[serde(with = "DifficultyDef")]
    difficulty: Difficulty,
    #[serde(with = "DamageDef")]
    damage: DamageMode,
    opponents: u8,
    /// By racer: its roster slot, and its human.
    pub(crate) slots: Vec<u8>,
    pub(crate) racers: Vec<NetRacer>,
    /// The host's humans, the first racers: the computer drivers pace on them.
    pub(crate) pacers: u8,
}

/// A network race on this machine: every human, those driven here, and where inputs go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NetSeats {
    pub(crate) racers: Vec<NetRacer>,
    /// By racer: its roster slot.
    pub(crate) slots: Vec<u8>,
    /// The racers driven here, by view.
    pub(crate) mine: Vec<usize>,
    pub(crate) route: Route,
    /// The host's humans, the first racers.
    pub(crate) pacers: usize,
}

/// This machine's humans' cars, from its own race choice: player 1, and 2 in split screen.
/// The menus always set the car up.
pub(crate) fn picks(setup: &RaceSetup) -> Vec<NetRacer> {
    setup
        .racers()
        .into_iter()
        .map(|racer| NetRacer {
            name: racer.name.to_owned(),
            car: racer.car.to_owned(),
            settings: racer.settings.unwrap_or_default(),
            gearbox: racer.gearbox,
        })
        .collect()
}

impl NetStart {
    /// The host's race: its own choice's track and levels; the racers come with the picks.
    pub(crate) fn new(host: &RaceSetup) -> Self {
        Self {
            track: host.track.clone(),
            direction: host.direction,
            laps: host.laps,
            difficulty: host.difficulty,
            damage: host.damage,
            opponents: host.opponents,
            slots: Vec::new(),
            racers: Vec::new(),
            pacers: 1,
        }
    }

    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self {
            track: "BELTANE".into(),
            direction: TrackDirection::Forward,
            laps: 3,
            difficulty: Difficulty::Normal,
            damage: DamageMode::Global,
            opponents: 3,
            slots: Vec::new(),
            racers: Vec::new(),
            pacers: 1,
        }
    }

    /// This machine's race: the host's, its own humans (`mine`) viewed.
    pub(crate) fn seat(&self, setup: &mut RaceSetup, mine: Vec<usize>, route: Route) {
        setup.track.clone_from(&self.track);
        setup.direction = self.direction;
        setup.laps = self.laps;
        setup.difficulty = self.difficulty;
        setup.damage = self.damage;
        setup.opponents = self.opponents;
        // The same everywhere: no codes' look, no ghosts. A championship race is every
        // machine's same race of the same championship.
        setup.finish = open_pod_menu::CarFinish::Plain;
        setup.ghosts = open_pod_menu::GhostChoice::None;
        setup.network = Some(NetSeats {
            racers: self.racers.clone(),
            slots: self.slots.clone(),
            mine,
            route,
            pacers: usize::from(self.pacers),
        });
    }
}
