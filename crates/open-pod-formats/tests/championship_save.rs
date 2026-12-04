// SPDX-License-Identifier: GPL-3.0-or-later
//! The original's save `context/comparisons/data_reference_3dfx/ChShip/POD0.NS`: a simple
//! championship saved after BANK, race 4, by "Player 1" in AV1, easy, damage by section.
//! Not part of the repository: passes with a notice when absent.

use std::path::PathBuf;

use open_pod_formats::championship_save::ChampionshipSave;

/// The finishing status bit.
const FINISHED: u8 = 1;

fn sample() -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../context/comparisons/data_reference_3dfx/ChShip/POD0.NS");
    let bytes = std::fs::read(path).ok();
    if bytes.is_none() {
        eprintln!("POD0.NS not found; skipping");
    }
    bytes
}

/// Hundredths of a second, as the pages show them.
fn hundredths(time: open_pod_math::Fixed) -> i64 {
    (i64::from(time.raw()) * 100) >> 16
}

#[test]
fn the_originals_save_reads_as_played() {
    let Some(bytes) = sample() else { return };
    let save = ChampionshipSave::parse(&bytes).unwrap();
    assert_eq!(save.name, "part1");
    let state = &save.state;
    assert_eq!(
        (state.races, state.done, state.humans, state.computers),
        (16, 3, 1, 7)
    );
    assert_eq!((state.difficulty, state.damage), (1, 2));

    let player = &save.racers[0];
    assert_eq!(
        (player.name.as_str(), player.car_name.as_str()),
        ("Player 1", "av1")
    );
    assert_eq!(player.points, 32);
    assert_eq!(hundredths(player.time), 99_726);

    let progress = &player.progress;
    assert_eq!((progress.status & FINISHED, progress.rank), (FINISHED, 1));
    assert_eq!(hundredths(progress.lap_start), 23_208);

    // Laps 1..=5 make the total; lap 0, the run up to the line, is outside it.
    let laps = &progress.lap_times[1..=state.laps as usize];
    let total = laps
        .iter()
        .fold(open_pod_math::Fixed::ZERO, |sum, &t| sum + t);
    assert_eq!(hundredths(total), 23_208);
    assert_eq!(hundredths(*laps.iter().min().unwrap()), 4_478);

    // The player's car slot keeps its setup, the setting curves' parameters among it.
    let setups = &save.setups[0];
    assert!(setups.stored[player.car as usize]);
    let setup = &setups.cars[player.car as usize];
    assert_eq!(setup.curve_parameters[..3], [-5, 83, 8300]);
    assert_eq!(setup.gears, 6);

    let ranks: Vec<u8> = save.racers.iter().map(|r| r.progress.rank).collect();
    let mut sorted = ranks.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (1..=8).collect::<Vec<_>>());

    let again = ChampionshipSave::parse(&save.to_bytes()).unwrap();
    assert_eq!(again, save);
    assert_eq!(save.to_bytes().len(), bytes.len());
}
