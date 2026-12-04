// SPDX-License-Identifier: GPL-3.0-or-later
//! The shipped game data for the tests, which skip without it: the car and track most of them
//! race.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::car::Car;
use open_pod_formats::track::Track;

/// The track the tests race on.
pub(crate) const TEST_TRACK: &str = "BELTANE";
/// The car they race in.
pub(crate) const TEST_CAR: &str = "AV1";

/// The game data, or `None` with a note when there is none.
pub(crate) fn game_data() -> Option<GameData<DirSource>> {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("no game data: skipped");
        return None;
    };
    Some(GameData::new(DirSource::new(root)))
}

/// A car of the 3dfx files.
pub(crate) fn car(data: &GameData<DirSource>, id: &str) -> Car {
    let cars = data.cars(AssetVariant::Voodoo).expect("cars");
    let entry = cars.iter().find(|c| c.id == id).expect("the car");
    data.load_car(entry).expect("car")
}

/// A track of the 3dfx files.
pub(crate) fn track(data: &GameData<DirSource>, id: &str) -> Track {
    let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
    let entry = tracks.iter().find(|t| t.id == id).expect("the track");
    data.load_track(entry).expect("track")
}
