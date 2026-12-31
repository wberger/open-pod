// SPDX-License-Identifier: GPL-3.0-or-later
//! The race: its clock, laps, ranks, records and end, and what it tells the views.

use open_pod_hud::GapRequests;
use open_pod_math::Fixed;
use open_pod_menu::{BestLap, Finish, RaceResults, ResultRow, SecondResult};
use open_pod_physics::{Progress, Race, RaceMessage, RankView, RunKind, TICK_DT, Way};

use super::{Ending, GraphSeen, NewBest, Notice, PLAYER, RecordsLock, Seat, Session, owns_view};
use crate::ghosts::GhostCar;
use crate::human::Human;
use crate::rivals::Rival;

/// A network race ends this long after its first human finished.
const NETWORK_END: Fixed = Fixed::from_int(60);

impl Session {
    /// Humans leave a network race together, a machine's: `-------` in the ranking, their race
    /// over, a notice of their names. Every machine retires them at the same tick.
    pub(crate) fn retire(&mut self, racers: &[usize]) {
        let mut names = Vec::new();
        for &racer in racers {
            if self.retired.contains(&racer) || racer >= self.humans.len() {
                continue;
            }
            self.retired.push(racer);
            let human = &mut self.humans[racer];
            if let Some(race) = &mut human.race {
                race.over = true;
            }
            names.push(human.name.clone());
        }
        if !names.is_empty() {
            self.notices.push(Notice::Left(names));
        }
    }

    /// A network race's end: 60 s after the first human's finish, everyone's race is over.
    pub(super) fn end_network_race(&mut self) {
        let Ending::Network(left) = &mut self.ending else {
            return;
        };
        let finished = |race: &Race| race.progress.finish_time.is_some();
        match left {
            None => {
                let races = self.humans.iter().filter_map(|h| h.race.as_ref());
                if races.clone().any(finished) {
                    *left = Some(NETWORK_END);
                }
            }
            Some(seconds) => {
                *seconds -= TICK_DT;
                if *seconds <= Fixed::ZERO {
                    for race in self.humans.iter_mut().filter_map(|h| h.race.as_mut()) {
                        race.over = true;
                    }
                }
            }
        }
    }

    /// A racer's progress in the race.
    pub(crate) fn progress_of(&self, racer: usize) -> Option<&open_pod_physics::Progress> {
        self.race_of(racer).map(|race| &race.progress)
    }

    pub(super) fn race_of(&self, racer: usize) -> Option<&Race> {
        race_in(&self.humans, &self.rivals, racer)
    }

    /// The first racer's race, player 1's: the run's kind, laps and records.
    pub(crate) fn race(&self) -> Option<&Race> {
        self.race_of(PLAYER)
    }

    pub(super) fn laps(&self) -> u8 {
        self.race()
            .map_or(open_pod_physics::DEFAULT_LAPS, Race::laps)
    }

    pub(super) fn update_race(&mut self) {
        self.start.fade_go();
        if self.start.counting_down() {
            return;
        }
        self.race_time += TICK_DT;
        let Advanced {
            counted,
            times,
            arrived,
        } = self.advance_races();
        self.enter_records(times);
        self.end_network_race();
        self.update_ranks_on_the_graph();
        self.rank_crossings(counted);
        self.tell_arrivals(arrived);
    }

    /// A tick of every racer's race: who crossed a sector line, the times run, who arrived.
    fn advance_races(&mut self) -> Advanced {
        let humans = self.humans.len();
        let mut counted = Vec::new();
        let mut times = Vec::new();
        let mut arrived = Vec::new();
        for (racer, car) in self.cars.iter().enumerate() {
            let seat = Seat::of(racer, humans);
            let (race, heard) = match seat {
                Seat::Human(k) => {
                    let human = &mut self.humans[k];
                    (human.race.as_mut(), Some(&mut human.announcements))
                }
                Seat::Rival(k) => (self.rivals[k].race.as_mut(), None),
            };
            let Some(race) = race else { continue };
            let before = (race.progress.lap, race.progress.sector);
            let laps_before = race.progress.lap_times.len();
            let splits_before: usize = race.progress.splits.iter().map(Vec::len).sum();
            let best_before = race.best_lap;
            let finished_before = race.progress.finish_time.is_some();
            race.update(&car.effects, TICK_DT);
            if (race.progress.lap, race.progress.sector) != before {
                counted.push(racer);
            }
            let p = &race.progress;
            let splits = p
                .splits
                .iter()
                .flat_map(|lap| lap.iter().copied().enumerate())
                .skip(splits_before);
            times.extend(splits.map(|(sector, time)| (racer, Timed::Sector(sector, time))));
            for (k, &lap) in p.lap_times.iter().enumerate().skip(laps_before) {
                let splits = p.splits.get(k).cloned().unwrap_or_default();
                times.push((racer, Timed::Lap(lap, splits)));
            }
            if seat.is_human() && race.best_lap != best_before {
                times.push((racer, Timed::SessionBest));
            }
            if let Some(total) = p.finish_time.filter(|_| !finished_before) {
                if seat.is_human() && !owns_view(&self.viewers, racer) {
                    arrived.push(racer);
                }
                times.push((
                    racer,
                    Timed::Total(total, p.lap_times.clone(), p.splits.clone()),
                ));
            }
            if let Some(heard) = heard {
                heard.extend(race.messages.iter().copied());
            }
        }
        Advanced {
            counted,
            times,
            arrived,
        }
    }

    /// Every racer's sectors, laps and total enter the records as they are run; a new first
    /// place blinks its holder on the HUD.
    fn enter_records(&mut self, times: Vec<(usize, Timed)>) {
        for (racer, time) in times {
            let name = self.name_of(racer).to_owned();
            let (rank, best) = match time {
                Timed::Sector(sector, split) => (
                    self.records.insert_sector(sector, &name, split),
                    NewBest::Sector(name),
                ),
                Timed::Lap(lap, splits) => (
                    self.records.insert_lap(&name, lap, &splits),
                    NewBest::Lap(name),
                ),
                Timed::SessionBest => (Some(1), NewBest::Session(name)),
                Timed::Total(total, laps, splits) => (
                    self.records.insert_total(&name, total, &laps, &splits),
                    NewBest::Total(name),
                ),
            };
            if rank == Some(1) {
                self.new_bests.push(best);
            }
        }
    }

    /// Ranks change at counted crossings.
    fn rank_crossings(&mut self, counted: Vec<usize>) {
        let humans = self.humans.len();
        for racer in counted {
            // Borrows the humans and rivals beside the ranking: no copy of every car's progress.
            let progress: Option<Vec<&Progress>> = (0..self.cars.len())
                .map(|r| race_in(&self.humans, &self.rivals, r).map(|race| &race.progress))
                .collect();
            if let Some(progress) = progress {
                self.ranking.counted(racer, &progress);
            }
            // The gap messages: a human's to the car ahead, and the car just behind a human's.
            if Seat::of(racer, humans).is_human() && self.attack_gap_due(racer) {
                let asked = &mut self.humans[racer].gap_requests;
                (asked.ahead, asked.behind) = (true, self.ghosts.ghost_run());
            }
            let rank = usize::from(self.ranking.rank(racer));
            if Seat::of(racer, humans).is_human() && rank > 1 {
                self.humans[racer].gap_requests.ahead = true;
            }
            if let Some(ahead) = rank.checked_sub(2).map(|k| self.ranking.order()[k])
                && Seat::of(ahead, humans).is_human()
            {
                self.humans[ahead].gap_requests.behind = true;
            }
        }
    }

    /// Another machine's humans home: every view hears of it, with their rank.
    pub(super) fn tell_arrivals(&mut self, racers: Vec<usize>) {
        if !matches!(self.ending, Ending::Network(_)) {
            return;
        }
        for racer in racers {
            let name = self.name_of(racer).to_owned();
            let rank = self.ranking.rank(racer);
            self.notices.push(Notice::Arrived { name, rank });
        }
    }

    /// Whether a human's crossing just counted asks for Time Attack's gap message: every
    /// checkpoint, and the line once a lap is done.
    pub(super) fn attack_gap_due(&self, human: usize) -> bool {
        let Some(race) = &self.humans[human].race else {
            return false;
        };
        let p = &race.progress;
        match race.kind() {
            RunKind::Race => false,
            _ if p.sector > 0 => true,
            RunKind::TimeAttack => p.lap > 1,
            RunKind::FreePractice => race.practice_lap().is_some_and(|lap| lap > 1),
        }
    }

    /// The gap messages the race asked for a human since the last call: to the car ahead,
    /// behind.
    pub(crate) fn take_gap_requests(&mut self, human: usize) -> GapRequests {
        std::mem::take(&mut self.humans[human].gap_requests)
    }

    /// The running rank update at each unfinished racer's check of the track graph: a step on,
    /// against those ahead; a step back, against those behind. A check that does not step on
    /// also runs the update for a human and for the car just behind one, as places alone may
    /// leave a side-by-side overtake unseen. So an overtake shows at once.
    pub(super) fn update_ranks_on_the_graph(&mut self) {
        let Some(graph) = &self.world.graph else {
            return;
        };
        self.graph_places.resize(self.cars.len(), None);
        let humans = self.humans.len();
        let finished = |s: &Self, r: usize| {
            s.race_of(r)
                .is_some_and(|race| race.progress.finish_time.is_some())
        };
        for racer in 0..self.cars.len() {
            let now = self.graph_seen(racer);
            let before = std::mem::replace(&mut self.graph_places[racer], now);
            let (Some(now), Some(before)) = (now, before) else {
                continue;
            };
            if now.checked_at == before.checked_at || finished(self, racer) {
                continue;
            }
            let way = (now.place != before.place).then(|| Way::of(graph, before.place, now.place));
            let near_human = Seat::of(racer, humans).is_human() || {
                let rank = usize::from(self.ranking.rank(racer));
                rank > 1 && {
                    let ahead = self.ranking.order()[rank - 2];
                    Seat::of(ahead, humans).is_human() && !finished(self, ahead)
                }
            };
            if way.is_none() && !near_human {
                continue;
            }
            let progress: Option<Vec<Progress>> = (0..self.cars.len())
                .map(|r| self.race_of(r).map(|race| race.progress.clone()))
                .collect();
            let Some(progress) = progress else { return };
            let views: Vec<RankView<'_>> = progress
                .iter()
                .zip(&self.cars)
                .enumerate()
                .map(|(r, (progress, car))| RankView {
                    progress,
                    at: self.graph_seen(r).map(|seen| seen.place),
                    position: car.pos,
                })
                .collect();
            let mut passes = Vec::new();
            if way == Some(Way::Back) {
                passes = self.ranking.update_back(racer, &views, graph, 0..humans);
            }
            if way == Some(Way::Forward) || near_human {
                passes.extend(self.ranking.update(racer, &views, graph, 0..humans));
            }
            // A pass drops the moving racer's request for the gap ahead and the other's for the
            // gap behind, whichever way it went.
            for (moving, other) in passes {
                if let Some(human) = self.humans.get_mut(moving) {
                    human.gap_requests.ahead = false;
                }
                if let Some(human) = self.humans.get_mut(other) {
                    human.gap_requests.behind = false;
                }
            }
        }
    }

    /// A racer's place on the track graph as the ranking reads it, and where it was checked. A
    /// computer driver at the wheel, a human's too, keeps its own, as the original's single place,
    /// looked at every tick: the car's lags behind (stepped at the wrong-way checks only).
    ///
    /// In a counted lap's first sector the place counts as past the line, as the game moves it
    /// there at the crossing. The car's own is moved there; a driver's may still lie before the
    /// line, at the lap's end: read as it is, the racer would lead those that crossed long before.
    pub(super) fn graph_seen(&self, racer: usize) -> Option<GraphSeen> {
        let car = &self.cars[racer];
        let driver = match self.seat(racer) {
            Seat::Rival(k) => self.rivals.get(k).map(|rival| &rival.driver),
            Seat::Human(k) => self.humans[k].pilot.as_ref(),
        };
        let mut seen = match driver {
            Some(driver) => GraphSeen {
                place: driver.graph_position()?,
                checked_at: car.pos,
            },
            None => GraphSeen {
                place: car.graph_position?,
                checked_at: car.graph_checked_at(),
            },
        };

        let over_the_line = self.race_of(racer).is_some_and(|race| {
            let p = &race.progress;
            p.lap > 0 && p.sector == 0 && p.finish_time.is_none()
        });
        if over_the_line && let Some(graph) = &self.world.graph {
            seen.place = graph.past_the_line(seen.place);
        }
        Some(seen)
    }

    /// What the race announced to a human since the last call: for the HUD's messages.
    pub(crate) fn take_announcements(&mut self, human: usize) -> Vec<RaceMessage> {
        std::mem::take(&mut self.humans[human].announcements)
    }

    /// A racer's name in the ranking.
    pub(super) fn name_of(&self, racer: usize) -> &str {
        match self.seat(racer) {
            Seat::Human(k) => &self.humans[k].name,
            Seat::Rival(k) => &self.rivals[k].name,
        }
    }

    /// The records and bests that fell since the last call.
    pub(crate) fn take_new_bests(&mut self) -> Vec<NewBest> {
        std::mem::take(&mut self.new_bests)
    }

    /// The notices raised since the last call.
    pub(crate) fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The result for the results screen: the racers by rank, the rows of the humans viewed here
    /// marked, the race's best lap and player 1's, and the track's best totals, which took this
    /// race's finishers as they finished.
    pub(crate) fn results(&self) -> RaceResults {
        let rows = self
            .ranking
            .order()
            .iter()
            .map(|&racer| ResultRow {
                racer,
                name: self.name_of(racer).to_owned(),
                player: self.is_local(racer),
                finish: self
                    .race_of(racer)
                    .and_then(|race| race.progress.finish_time)
                    .map_or(Finish::Running, Finish::Finished),
                best_lap: self.race_of(racer).and_then(|race| race.best_lap),
            })
            .collect();

        // The best lap: a later lap takes it only when faster.
        let mut best_lap: Option<BestLap> = None;
        for racer in 0..self.cars.len() {
            let Some(time) = self.race_of(racer).and_then(|race| race.best_lap) else {
                continue;
            };
            if best_lap.as_ref().is_none_or(|best| time < best.time) {
                best_lap = Some(BestLap {
                    name: self.name_of(racer).to_owned(),
                    time,
                    player: racer == PLAYER,
                });
            }
        }

        let player = &self.humans[PLAYER];
        RaceResults {
            rows,
            best_lap,
            player_best: player.race.as_ref().and_then(|race| race.best_lap),
            second: self.humans.get(PLAYER + 1).map(|human| SecondResult {
                name: human.name.clone(),
                best_lap: human.race.as_ref().and_then(|race| race.best_lap),
            }),
            records: self
                .records
                .totals
                .iter()
                .map(|entry| (entry.name.clone(), entry.total))
                .collect(),
            lap_record: self.records.laps.first().map(|entry| entry.lap),
            player: player.name.clone(),
            laps: self.laps(),
            attack: player.race.as_ref().and_then(|race| {
                let p = &race.progress;
                (race.kind() != RunKind::Race).then(|| open_pod_menu::AttackResult {
                    kind: race.kind(),
                    lap_times: p.lap_times.clone(),
                    splits: p
                        .splits
                        .iter()
                        .filter(|lap| !lap.is_empty())
                        .cloned()
                        .collect(),
                    // Alone, unfinished counts 0.
                    total: p.finish_time.unwrap_or_default(),
                    records: self.records.clone(),
                    ghosts: self
                        .ghosts
                        .cars
                        .iter()
                        .filter_map(GhostCar::times)
                        .collect(),
                })
            }),
        }
    }

    /// The `RACE` cheat: `racer` first, those ahead of it one down; every racer finished, a racer
    /// still driving at the time its lap began; the race over and the
    /// records locked.
    pub(crate) fn win_race(&mut self, racer: usize) {
        self.ranking.lead(racer);
        let all = self
            .humans
            .iter_mut()
            .filter_map(|human| human.race.as_mut())
            .chain(
                self.rivals
                    .iter_mut()
                    .filter_map(|rival| rival.race.as_mut()),
            );
        for race in all {
            let progress = &mut race.progress;
            progress.finish_time.get_or_insert(progress.lap_start);
        }
        for human in &mut self.humans {
            if let Some(race) = &mut human.race {
                race.over = true;
            }
        }
        self.records_lock = RecordsLock::Locked;
    }

    /// The race is over: 3 s of race time after the last human finished. Each human's race counts
    /// its own 3 s from its finish: the last one's end last.
    /// Without humans, never: the demo ends it.
    pub(crate) fn race_over(&self) -> bool {
        !self.humans.is_empty()
            && (self.humans.iter()).all(|human| human.race.as_ref().is_some_and(|race| race.over))
    }
}

/// A racer's race, if it has one.
fn race_in<'a>(humans: &'a [Human], rivals: &'a [Rival], racer: usize) -> Option<&'a Race> {
    match Seat::of(racer, humans.len()) {
        Seat::Human(k) => humans[k].race.as_ref(),
        Seat::Rival(k) => rivals.get(k)?.race.as_ref(),
    }
}

/// What a tick of the races brought.
struct Advanced {
    /// The racers who crossed a sector line.
    counted: Vec<usize>,
    times: Vec<(usize, Timed)>,
    /// Another machine's humans who finished.
    arrived: Vec<usize>,
}

/// A time a racer ran in a tick, for the records.
enum Timed {
    Sector(usize, Fixed),
    Lap(Fixed, Vec<Fixed>),
    SessionBest,
    Total(Fixed, Vec<Fixed>, Vec<Vec<Fixed>>),
}
