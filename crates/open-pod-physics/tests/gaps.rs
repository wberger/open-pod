// SPDX-License-Identifier: GPL-3.0-or-later
//! The gaps to the leader and to the car ahead against the original's, on random race states.

use open_pod_math::Fixed;
use open_pod_physics::{Gap, Progress, gap, gap_to_ahead};

const SECTORS: usize = 4;

/// `lap sector finished first lap_count lap_times… split_count splits…`
fn progress(words: &mut impl Iterator<Item = i32>) -> Progress {
    let mut next = || words.next().expect("word");
    let (lap, sector, finished, first) = (next() as u8, next() as usize, next() != 0, next());
    let lap_times: Vec<Fixed> = (0..next()).map(|_| Fixed::from_raw(next())).collect();
    let splits: Vec<Fixed> = (0..next()).map(|_| Fixed::from_raw(next())).collect();
    let lap_start = lap_times
        .iter()
        .fold(Fixed::from_raw(first), |start, &time| start + time);
    let current = &splits[lap_times.len() * SECTORS..];
    let sector_start = current
        .iter()
        .fold(lap_start, |start, &split| start + split);
    Progress {
        lap,
        sector,
        lap_start,
        sector_start,
        lap_times,
        splits: splits.chunks(SECTORS).map(<[Fixed]>::to_vec).collect(),
        finish_time: finished.then_some(lap_start),
    }
}

#[test]
fn gaps_are_the_originals() {
    let vectors = open_pod_data::recorded_text!("gaps.txt");
    let mut wrong = Vec::new();
    for line in vectors.lines() {
        let mut words = line.split(' ').map(|w| w.parse::<i32>().expect("word"));
        let leader = progress(&mut words);
        let racer = progress(&mut words);
        let mut expected = || Gap {
            laps: words.next().expect("laps"),
            time: Fixed::from_raw(words.next().expect("time")),
        };
        let (to_leader, to_ahead) = (expected(), expected());
        let mine = (
            gap(&leader, &racer, SECTORS),
            gap_to_ahead(&leader, &racer, SECTORS),
        );
        if mine != (to_leader, to_ahead) {
            wrong.push(format!("{line}: port {mine:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        vectors.lines().count(),
        wrong[..wrong.len().min(5)].join("\n")
    );
}
