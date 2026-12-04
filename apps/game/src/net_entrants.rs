// SPDX-License-Identifier: GPL-3.0-or-later
//! A championship's racers across its races: in a session a machine gone takes its humans
//! out, and the racers after them move up. The standings and the carried damage go by
//! entrant: a human by roster slot, a computer driver by its place among them. Alone, no
//! slots: every racer by its place, as it never moves.
//!
//! ```text
//!  race 1: Ann(0) Bob(1) Cid(3) R0 R1 …     entrants: Ann Bob Cid R0 R1 …
//!  race 2: Ann(0) Cid(3) R0 R1 R2 …         racers 0 1 2 3 4 → 0 2 3 4 5, R2 → new
//! ```

use open_pod_menu::RaceResults;

/// Who a racer is, whatever its place in a race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entrant {
    Human(u8),
    Rival(usize),
}

/// The championship's entrants, and the race's racers' among them.
#[derive(Debug, Default)]
pub(crate) struct Entrants {
    seen: Vec<Entrant>,
    order: Vec<usize>,
}

impl Entrants {
    /// A race begins with `racers` cars, its humans on `slots`: each car's entrant, a new
    /// one numbered next. The first race seats them afresh.
    pub(crate) fn seat(&mut self, slots: &[u8], racers: usize, race: usize) -> &[usize] {
        if race == 0 {
            self.seen.clear();
        }
        let entrant = |racer: usize| match slots.get(racer) {
            Some(&slot) => Entrant::Human(slot),
            None => Entrant::Rival(racer - slots.len()),
        };
        self.order = (0..racers)
            .map(|racer| {
                let who = entrant(racer);
                self.seen.iter().position(|&e| e == who).unwrap_or_else(|| {
                    self.seen.push(who);
                    self.seen.len() - 1
                })
            })
            .collect();
        &self.order
    }

    /// A race begins (`seat`): each car's car in the race before, if its entrant raced. After
    /// a load, which keeps no entrants, each car its own.
    pub(crate) fn reseat(
        &mut self,
        slots: &[u8],
        racers: usize,
        race: usize,
    ) -> Vec<Option<usize>> {
        let before = self.order.clone();
        let order = self.seat(slots, racers, race);
        if before.is_empty() {
            return (0..racers).map(Some).collect();
        }
        (order.iter())
            .map(|entrant| before.iter().position(|e| e == entrant))
            .collect()
    }

    /// The race's cars' entrants.
    pub(crate) fn order(&self) -> &[usize] {
        &self.order
    }

    /// The race's results with the championship's racer numbers.
    pub(crate) fn renumber(&self, results: &mut RaceResults) {
        for row in &mut results.rows {
            if let Some(&entrant) = self.order.get(row.racer) {
                row.racer = entrant;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_menu::{Finish, ResultRow};

    fn results(racers: &[usize]) -> RaceResults {
        RaceResults {
            rows: (racers.iter())
                .map(|&racer| ResultRow {
                    racer,
                    name: String::new(),
                    player: false,
                    finish: Finish::Running,
                    best_lap: None,
                })
                .collect(),
            best_lap: None,
            player_best: None,
            second: None,
            records: Vec::new(),
            lap_record: None,
            player: String::new(),
            laps: 3,
            attack: None,
        }
    }

    fn racers(results: &RaceResults) -> Vec<usize> {
        results.rows.iter().map(|row| row.racer).collect()
    }

    /// Slot 1 gone: slot 3 keeps its number, the computer drivers theirs, a new one comes.
    #[test]
    fn a_gone_machine_moves_nobody() {
        let mut entrants = Entrants::default();
        assert_eq!(entrants.seat(&[0, 1, 3], 5, 0), [0, 1, 2, 3, 4]);
        let mut first = results(&[4, 0, 2, 1, 3]);
        entrants.renumber(&mut first);
        assert_eq!(racers(&first), [4, 0, 2, 1, 3]);

        assert_eq!(entrants.seat(&[0, 3], 5, 1), [0, 2, 3, 4, 5]);
        let mut second = results(&[0, 1, 2, 3, 4]);
        entrants.renumber(&mut second);
        assert_eq!(racers(&second), [0, 2, 3, 4, 5]);
    }

    /// Slot 1 gone: the cars after it were one place further back; the new computer driver
    /// did not race.
    #[test]
    fn a_car_finds_its_car_of_the_race_before() {
        let mut entrants = Entrants::default();
        assert_eq!(entrants.reseat(&[0, 1, 3], 5, 0), [0, 1, 2, 3, 4].map(Some));
        assert_eq!(
            entrants.reseat(&[0, 3], 5, 1),
            [Some(0), Some(2), Some(3), Some(4), None]
        );
        assert_eq!(Entrants::default().reseat(&[], 3, 2), [0, 1, 2].map(Some));
    }
}
