// SPDX-License-Identifier: GPL-3.0-or-later
//! What the HUD is shown of the session: a racer's car, race, gaps, ranking and the others
//! on the map.

use open_pod_hud::RacerGap;
use open_pod_math::Fixed;
use open_pod_physics::{
    Crossed, Race, RunKind, RunTimes, ghost_gaps, practice_gap, three_laps_gap,
};

use super::{Ending, Session};
use crate::ghosts::GhostCar;

impl Session {
    /// Time Attack's gaps at a human's last crossing (block `0x20`): to the nearest ghost ahead and
    /// behind in a ghost run, else to the records. Positive behind.
    fn attack_gaps(&self, race: &Race) -> (Option<RacerGap>, Option<RacerGap>) {
        let p = &race.progress;
        let at = Crossed {
            lap: p.lap,
            sector: p.sector,
            time: p.sector_start,
        };
        let gap = |time: Fixed| RacerGap { laps: 0, time };
        if self.ghosts.ghost_run() {
            let runs: Vec<RunTimes> = self
                .ghosts
                .cars
                .iter()
                .filter_map(GhostCar::run_times)
                .collect();
            let (behind, ahead) = ghost_gaps(at, &runs);
            return (behind.map(gap), ahead.map(gap));
        }
        let time = match race.kind() {
            RunKind::Race => None,
            RunKind::TimeAttack => three_laps_gap(at, &self.records),
            RunKind::FreePractice => {
                practice_gap(at, p.lap_start, p.lap_times.last().copied(), &self.records)
            }
        };
        (time.map(gap), None)
    }

    /// The gap of `racer` to the car one place ahead.
    fn gap_to_ahead(&self, racer: usize, sectors: usize) -> Option<RacerGap> {
        let rank = usize::from(self.ranking.rank(racer));
        let ahead = *self.ranking.order().get(rank.checked_sub(2)?)?;
        let (theirs, mine) = (self.race_of(ahead)?, self.race_of(racer)?);
        let gap = open_pod_physics::gap_to_ahead(&theirs.progress, &mine.progress, sectors);
        Some(RacerGap {
            laps: gap.laps,
            time: gap.time,
        })
    }

    /// The racers in rank order, with their places and gaps to the leader.
    fn ranking_rows(&self, sectors: usize) -> Vec<open_pod_hud::Racer> {
        let order = self.ranking.order();
        let leader = order.first().and_then(|&r| self.race_of(r));
        order
            .iter()
            .map(|&racer| {
                let progress = self.race_of(racer).map(|race| &race.progress);
                let gap = leader
                    .zip(progress)
                    .map(|(l, p)| open_pod_physics::gap(&l.progress, p, sectors))
                    .unwrap_or_default();
                open_pod_hud::Racer {
                    name: self.name_of(racer).to_owned(),
                    number: racer as u8 + 1,
                    lap: progress.map_or(0, |p| p.lap),
                    sector: progress.map_or(0, |p| p.sector as u8),
                    finished: progress.is_some_and(|p| p.finish_time.is_some()),
                    retired: self.retired.contains(&racer),
                    lap_start: progress.map_or(Fixed::ZERO, |p| p.lap_start),
                    gap: open_pod_hud::RacerGap {
                        laps: gap.laps,
                        time: gap.time,
                    },
                }
            })
            .collect()
    }

    /// The racers besides a human, for the map.
    fn other_racers(&self, human: usize) -> Vec<open_pod_hud::OtherRacer> {
        self.cars
            .iter()
            .enumerate()
            .filter(|&(racer, _)| racer != human)
            .map(|(racer, other)| open_pod_hud::OtherRacer {
                position: other.pos,
                heading: other.rot[0],
                number: racer as u8 + 1,
                rank: self.ranking.rank(racer),
            })
            .collect()
    }

    /// What a human's view's HUD shows now: the racer it watches.
    pub(crate) fn view_hud_state(&self, human: usize) -> open_pod_hud::HudState {
        self.hud_state(self.watched(human))
    }

    /// What the HUD shows of a racer now.
    pub(super) fn hud_state(&self, racer: usize) -> open_pod_hud::HudState {
        let lap_record = self.records.laps.first().map(|best| best.lap);
        let total_record = self.records.totals.first().map(|best| best.total);
        let car = &self.cars[racer];
        let countdown = match self.countdown.number().filter(|_| !self.started) {
            Some(number) => Some(open_pod_hud::Countdown::Number(number)),
            None => (self.go_shown > 0).then_some(open_pod_hud::Countdown::Go),
        };
        let driving_lines = if self.world.graph.is_some() {
            open_pod_hud::DrivingLines::Present
        } else {
            open_pod_hud::DrivingLines::Absent
        };
        // Without beacons (the TEST track) only the clock runs.
        let without_beacons = || open_pod_hud::RaceState {
            clock: self.race_time,
            driving_lines,
            ..open_pod_hud::RaceState::default()
        };
        let race = self.race_of(racer).map_or_else(without_beacons, |race| {
            let p = &race.progress;
            let (gap_ahead, gap_behind) = if race.kind() == RunKind::Race {
                let behind = self
                    .ranking
                    .order()
                    .get(usize::from(self.ranking.rank(racer)));
                (
                    self.gap_to_ahead(racer, race.sectors()),
                    behind.and_then(|&behind| self.gap_to_ahead(behind, race.sectors())),
                )
            } else {
                self.attack_gaps(race)
            };
            open_pod_hud::RaceState {
                players: self.players,
                lap: p.lap,
                sector: p.sector as u8,
                laps: race.laps(),
                finished: p.finish_time.is_some(),
                rank: self.ranking.rank(racer),
                ranking: self.ranking_rows(race.sectors()),
                gap_ahead,
                gap_behind,
                // At the finish the game keeps the total there.
                lap_start: p.finish_time.unwrap_or(p.lap_start),
                lap_times: p.lap_times.clone(),
                clock: race.clock,
                network_end: match self.ending {
                    Ending::Network(Some(left)) => Some(network_end_seconds(left)),
                    Ending::Network(None) | Ending::Alone => None,
                },
                // The games never draw the flat text: the 3-D sign shows instead
                // (`Session::heading`).
                wrong_way: false,
                lap_record,
                lap_distance: self
                    .world
                    .graph
                    .as_ref()
                    .zip(car.graph_position)
                    .map_or(Fixed::ZERO, |(graph, at)| graph.distance(at)),
                position: car.pos,
                damage: car
                    .damage
                    .marks
                    .iter()
                    .map(|m| open_pod_hud::DamageMark {
                        zone: m.zone,
                        level: m.level,
                    })
                    .collect(),
                heading: car.rot[0],
                driving_lines,
                run: crate::hud::hud_run(race.kind()),
                sector_start: p.sector_start,
                splits: p.splits.clone(),
                practice_lap: race.practice_lap(),
                session_best: race.best_lap,
                total_record,
                sector_records: (0..race.sectors())
                    .map(|s| {
                        let table = self.records.sectors.get(s)?;
                        table.first().map(|best| best.time)
                    })
                    .collect(),
                others: self.other_racers(racer),
            }
        });
        open_pod_hud::HudState {
            car: open_pod_hud::CarState {
                speed: car.rot[0].dot(car.vel),
                rpm: car.rpm,
                max_rpm: car.max_rpm,
                gear: car.gear,
            },
            race,
            countdown,
        }
    }
}

/// A network race's countdown to its end, in whole seconds as the HUD shows them: at most a
/// minute.
fn network_end_seconds(left: Fixed) -> u8 {
    const MOST: i32 = 60;
    left.max(Fixed::ZERO).to_int().min(MOST) as u8
}
