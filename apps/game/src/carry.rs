// SPDX-License-Identifier: GPL-3.0-or-later
//! A championship's damage, carried from race to race: every car's damage is kept when a race ends,
//! and the next race starts with it. A restart starts again from the damage its race started with;
//! the first race starts undamaged. The damage goes by entrant, so a car gone between races moves
//! nobody else's (`net_entrants`).

use open_pod_menu::{Carry, ChampionshipRace};
use open_pod_physics::{Car, Damage};

/// The cars' damage, by entrant.
#[derive(Debug, Default)]
pub(crate) struct CarriedDamage {
    /// What the race being run started with.
    start: Vec<Damage>,
    /// What the last race ended with.
    end: Vec<Damage>,
}

impl CarriedDamage {
    /// The damage a race starts with, kept for its restart.
    fn begin(&mut self, race: ChampionshipRace) -> &[Damage] {
        self.start = match race.carry {
            _ if race.race == 0 => Vec::new(),
            Carry::Fresh => Vec::new(),
            Carry::LastRace => self.end.clone(),
            Carry::RaceStart => std::mem::take(&mut self.start),
        };
        &self.start
    }

    /// The damage each car of a race starts with: its entrant's (`order`), if any.
    fn carried(&mut self, race: ChampionshipRace, order: &[usize]) -> Vec<Option<&Damage>> {
        let begun = self.begin(race);
        order.iter().map(|&entrant| begun.get(entrant)).collect()
    }

    /// A race's damages kept, each by its car's entrant (`order`).
    fn keep(&mut self, damages: impl IntoIterator<Item = Damage>, order: &[usize]) {
        for (damage, &entrant) in damages.into_iter().zip(order) {
            if self.end.len() <= entrant {
                self.end.resize(entrant + 1, Damage::default());
            }
            self.end[entrant] = damage;
        }
    }

    /// A race begins: each car takes its entrant's damage (`order`: each car's entrant).
    pub(crate) fn start_race(&mut self, race: ChampionshipRace, cars: &mut [Car], order: &[usize]) {
        for (car, damage) in cars.iter_mut().zip(self.carried(race, order)) {
            if let Some(damage) = damage {
                car.carry_damage(damage);
            }
        }
    }

    /// What the race being run started with, and what the last race ended with.
    pub(crate) fn damages(&self) -> (&[Damage], &[Damage]) {
        (&self.start, &self.end)
    }

    /// A loaded championship's damage.
    pub(crate) fn restore(&mut self, start: Vec<Damage>, end: Vec<Damage>) {
        self.start = start;
        self.end = end;
    }

    /// A race ends, finished or given up: the cars' damage kept, by entrant.
    pub(crate) fn end_race(&mut self, cars: &[Car], order: &[usize]) {
        self.keep(cars.iter().map(|car| car.damage.clone()), order);
    }
}

#[cfg(test)]
mod tests {
    use open_pod_physics::damage::{Mark, Piece};

    use super::*;

    fn dented() -> Damage {
        let mut damage = Damage::default();
        damage.pieces[0] = Piece {
            state: 1,
            hit_points: 5,
        };
        damage.marks.push(Mark { zone: 1, level: 1 });
        damage
    }

    fn race(race: usize, carry: Carry) -> ChampionshipRace {
        ChampionshipRace {
            race,
            carry,
            grid: open_pod_menu::Grid::Standard,
        }
    }

    /// The first race starts undamaged; the next with the last race's damage; a restart with
    /// what its race started with, though the restarted run ended otherwise.
    #[test]
    fn damage_carries_to_the_next_race_and_a_restart_goes_back() {
        let mut carried = CarriedDamage::default();
        assert_eq!(carried.begin(race(0, Carry::Fresh)), []);
        carried.end = vec![dented()];
        assert_eq!(carried.begin(race(1, Carry::LastRace)), [dented()]);
        carried.end = vec![Damage::default()];
        assert_eq!(carried.begin(race(1, Carry::RaceStart)), [dented()]);
        assert_eq!(carried.begin(race(0, Carry::RaceStart)), []);
    }

    /// A car gone between races: the others keep their own damage, by entrant (`order`: the
    /// entrant each car is).
    #[test]
    fn damage_follows_its_entrant() {
        let mut carried = CarriedDamage::default();
        carried.keep([Damage::default(), Damage::default(), dented()], &[0, 1, 2]);

        // Entrant 1 gone: entrant 2 drives the second car.
        let damages = carried.carried(race(1, Carry::LastRace), &[0, 2]);
        assert_eq!(damages, [Some(&Damage::default()), Some(&dented())]);
    }
}
