// SPDX-License-Identifier: GPL-3.0-or-later
//! Laps, sectors and times: what the timing events of a track's beacons do.
//!
//! ```text
//!   lap line ──► sector 0 ──► checkpoint ──► sector 1 ──► … ──► last sector ──► lap line
//!   (P-Chrono Tour)             (P-Chrono Inter, only the expected beacon counts)
//! ```

use std::collections::HashMap;
use std::ops::Range;

use open_pod_formats::track::{Track, TrackEvent};
use open_pod_math::{Fixed, FixedVec3};

use crate::beacons::{BeaconCrossing, CrossingDirection};
use crate::graph::{Graph, GraphPosition};

/// Laps of a race unless set otherwise.
pub const DEFAULT_LAPS: u8 = 3;
/// Racers this close in lap distance, near the player, are compared on the graph.
const SAME_STRETCH: Fixed = Fixed::from_int(800);
/// Cars this close are compared by where they are.
const SIDE_BY_SIDE: Fixed = Fixed::from_int(60);
/// Cars further apart in height count as on another level.
const OTHER_LEVEL: Fixed = Fixed::from_int(5);
/// Seconds from the last finish to the end of the race.
const END_COUNTDOWN: Fixed = Fixed::from_int(3);
/// Event types, by their names in the tracks.
const CHECKPOINT: &str = "P-Chrono Inter";
const LAP_LINE: &str = "P-Chrono Tour";
/// A chain longer than this loops.
const LONGEST_CHAIN: usize = 256;

/// A timing event of a chain. The backward events do nothing for a human.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timing {
    Checkpoint,
    LapLine,
}

/// What kind of run a race is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// A race: the clock runs from "GO!".
    Race,
    /// Time Attack over the race's laps: the clock starts at the line.
    TimeAttack,
    /// Free practice: lap after lap, timed from the line, never finished.
    FreePractice,
}

/// What the race tells the player, as the game shows it in the middle of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceMessage {
    /// A new lap began (`LAPX`), by its number.
    Lap(u8),
    /// The last lap began (`LASTLAP`).
    LastLap,
    /// The player finished (`RACEOVR`).
    Finished,
}

/// The player's progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// 0 before the first crossing of the line, then 1 to the race's laps; one more at the finish.
    pub lap: u8,
    /// The sector of the lap.
    pub sector: usize,
    /// When the current lap began.
    pub lap_start: Fixed,
    /// When the current sector began.
    pub sector_start: Fixed,
    /// Each lap's time, by lap from 1.
    pub lap_times: Vec<Fixed>,
    /// Each lap's sector times, by lap from 1.
    pub splits: Vec<Vec<Fixed>>,
    /// The race time at the finish.
    pub finish_time: Option<Fixed>,
}

/// A race on a track: its clock, the player's progress, and the bests.
#[derive(Clone, Debug)]
pub struct Race {
    laps: u8,
    kind: RunKind,
    sectors: usize,
    /// Per sector, the beacon that ends it; the last ends at the lap line.
    sector_ends: Vec<usize>,
    timing: HashMap<(usize, CrossingDirection), Vec<Timing>>,
    /// Seconds since the start.
    pub clock: Fixed,
    /// The player.
    pub progress: Progress,
    /// The fastest lap so far.
    pub best_lap: Option<Fixed>,
    /// The fastest time of each sector so far.
    pub best_sectors: Vec<Option<Fixed>>,
    /// What happened in the last update.
    pub messages: Vec<RaceMessage>,
    /// Seconds left until the race is over, once the player has finished.
    end_countdown: Option<Fixed>,
    /// The race has ended.
    pub over: bool,
}

impl Race {
    /// The race of a track's forward direction, or `None` if it has no beacon file.
    #[must_use]
    pub fn new(track: &Track, laps: u8, kind: RunKind) -> Option<Self> {
        let file = track.forward.beacons.as_ref()?;
        let sectors = file.sector_starts.len().max(1);
        // The record after a sector's names the beacon that starts the next one.
        let sector_ends = (0..sectors)
            .map(|s| file.sector_starts.get(s + 1).copied().unwrap_or(usize::MAX))
            .collect();

        let mut timing = HashMap::new();
        for (index, beacon) in file.beacons.iter().enumerate() {
            for (direction, first) in [
                (CrossingDirection::Forward, beacon.event_forward),
                (CrossingDirection::Backward, beacon.event_backward),
            ] {
                let list = chain_timing(track, &file.events, first);
                if !list.is_empty() {
                    timing.insert((index, direction), list);
                }
            }
        }

        Some(Self {
            laps,
            kind,
            sectors,
            sector_ends,
            timing,
            clock: Fixed::ZERO,
            progress: Progress {
                lap: 0,
                sector: 0,
                lap_start: Fixed::ZERO,
                sector_start: Fixed::ZERO,
                lap_times: Vec::new(),
                splits: Vec::new(),
                finish_time: None,
            },
            best_lap: None,
            best_sectors: vec![None; sectors],
            messages: Vec::new(),
            end_countdown: None,
            over: false,
        })
    }

    /// Laps to drive.
    #[must_use]
    pub fn laps(&self) -> u8 {
        self.laps
    }

    /// Sectors per lap.
    #[must_use]
    pub fn sectors(&self) -> usize {
        self.sectors
    }

    /// The kind of run.
    #[must_use]
    pub fn kind(&self) -> RunKind {
        self.kind
    }

    /// In free practice once started, the lap being driven, counted from 1.
    #[must_use]
    pub fn practice_lap(&self) -> Option<usize> {
        (self.kind == RunKind::FreePractice && self.progress.lap > 0)
            .then(|| self.progress.lap_times.len() + 1)
    }

    /// One tick of the race, after the car's: its crossings count at the clock before the tick's
    /// time is added, as the game adds it after the frame.
    pub fn update(&mut self, crossings: &[BeaconCrossing], dt: Fixed) {
        self.messages.clear();
        for &crossing in crossings {
            let events = self
                .timing
                .get(&(crossing.beacon, crossing.direction))
                .cloned()
                .unwrap_or_default();
            for event in events {
                match event {
                    Timing::Checkpoint => self.checkpoint(crossing.beacon),
                    Timing::LapLine => self.lap_line(),
                }
            }
        }
        self.clock += dt;

        if let Some(left) = &mut self.end_countdown {
            *left -= dt;
            if *left <= Fixed::ZERO {
                self.over = true;
            }
        }
    }

    /// A sector checkpoint. Only the beacon that ends the current sector counts: sectors are passed
    /// in order, which is what stops cutting across the track.
    fn checkpoint(&mut self, beacon: usize) {
        let p = &self.progress;
        let last = self.sectors - 1;
        if p.finish_time.is_some()
            || p.lap == 0
            || p.sector >= last
            || self.sector_ends.get(p.sector) != Some(&beacon)
        {
            return;
        }
        self.end_sector();
    }

    /// Closes the current sector: its split, and the best of it.
    fn end_sector(&mut self) {
        let p = &mut self.progress;
        let split = self.clock - p.sector_start;
        if let Some(lap) = p.splits.last_mut() {
            lap.push(split);
        }
        let best = &mut self.best_sectors[p.sector];
        if best.is_none_or(|time| split < time) {
            *best = Some(split);
        }
        p.sector += 1;
        p.sector_start = self.clock;
    }

    /// The lap line. It counts at the start, and after every checkpoint of the lap: crossing it
    /// otherwise, or backwards, does nothing.
    fn lap_line(&mut self) {
        let last = self.sectors - 1;
        let p = &self.progress;
        if p.finish_time.is_some() || (p.lap != 0 && p.sector != last) {
            return;
        }

        if self.progress.lap >= 1 {
            self.end_sector();
            let p = &mut self.progress;
            let lap_time = self.clock - p.lap_start;
            p.lap_times.push(lap_time);
            if self.best_lap.is_none_or(|best| lap_time < best) {
                self.best_lap = Some(lap_time);
            }
        }

        // Time Attack times the run from the line.
        if self.progress.lap == 0 && self.kind != RunKind::Race {
            self.clock = Fixed::ZERO;
        }

        let p = &mut self.progress;
        p.lap_start = self.clock;
        p.sector_start = self.clock;
        p.sector = 0;

        // Free practice stays on lap 1, without a word.
        if self.kind == RunKind::FreePractice {
            p.lap = 1;
            p.splits.push(Vec::with_capacity(self.sectors));
            return;
        }

        p.lap += 1;
        if p.lap > self.laps {
            p.finish_time = Some(self.clock);
            self.messages.push(RaceMessage::Finished);
            self.end_countdown = Some(END_COUNTDOWN);
            return;
        }
        p.splits.push(Vec::with_capacity(self.sectors));
        let message = if p.lap == self.laps && self.laps > 1 {
            RaceMessage::LastLap
        } else {
            RaceMessage::Lap(p.lap)
        };
        self.messages.push(message);
    }
}

/// One racer as the running rank update sees it.
#[derive(Clone, Copy, Debug)]
pub struct RankView<'a> {
    /// Its laps and sectors.
    pub progress: &'a Progress,
    /// Its place on the track graph.
    pub at: Option<GraphPosition>,
    /// Its car.
    pub position: FixedVec3,
}

/// How closely two cars on the same lap are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scrutiny {
    /// By lap distance alone: two computer drivers.
    Distance,
    /// Near a player also by the graph's arcs and where the cars are.
    Places,
}

/// Whether `me` is ahead of `them` on the same lap.
fn passes_on_the_lap(
    me: &RankView<'_>,
    them: &RankView<'_>,
    graph: &Graph,
    scrutiny: Scrutiny,
) -> bool {
    let (Some(mine), Some(theirs)) = (me.at, them.at) else {
        return false;
    };
    let (dist_me, dist_them) = (graph.distance(mine), graph.distance(theirs));
    // The lap distance counts down: less is further.
    let closer = || dist_me < dist_them;
    if scrutiny == Scrutiny::Distance {
        return closer();
    }
    let (arc_me, arc_them) = (mine.arc, theirs.arc);
    // On the same arc, arcs from one node, or the other's arc entering its node.
    let joined = || {
        let (mp, tp) = (graph.arc_parent(arc_me), graph.arc_parent(arc_them));
        if mp == tp {
            return true;
        }
        // The game takes the node's incoming arcs as consecutive records from its first.
        let incoming = graph.incoming(tp);
        incoming
            .first()
            .is_some_and(|&first| (first..first + incoming.len()).contains(&arc_me))
    };
    let near = (dist_me - dist_them).abs() <= SAME_STRETCH && (arc_me == arc_them || joined());
    let compare_places =
        near || (arc_me != arc_them && common_neighbour(graph, arc_me, arc_them).is_some());
    if !compare_places {
        return closer();
    }

    // Apart, by the neighbour record that joins their arcs.
    let d = me.position - them.position;
    let apart = d.length_by_squares() > SIDE_BY_SIDE
        || (d.z > OTHER_LEVEL && arc_me != arc_them && !joined());
    if apart {
        if arc_me == arc_them {
            return closer();
        }
        let Some(record) = common_neighbour(graph, arc_me, arc_them) else {
            return closer();
        };
        let (first, last) = graph.neighbour_ends(record);
        let Some(last) = last else {
            return false;
        };
        let (first, last) = (graph.node_distance(first), graph.node_distance(last));
        if (dist_me - last).abs() >= first - dist_me {
            return false;
        }
        let half = Fixed::from_raw((first - last).raw().wrapping_abs() >> 1);
        return dist_them - dist_me >= half;
    }

    // Side by side, along the track's direction.
    let (dir_me, dir_them) = (graph.direction(mine), graph.direction(theirs));
    if dir_them.dot(dir_me) < Fixed::ZERO {
        return false;
    }
    let along = dir_them + dir_me;
    along.x * d.x + along.y * d.y > Fixed::ZERO
}

/// The first neighbour record both arcs' start nodes reach.
fn common_neighbour(graph: &Graph, a: usize, b: usize) -> Option<usize> {
    let first = graph.neighbour_chain(graph.arc_parent(a));
    graph
        .neighbour_chain(graph.arc_parent(b))
        .into_iter()
        .find(|record| first.contains(record))
}

/// What separates a racer from the leader: whole laps when it is a lap or more down, else the time
/// between them at the racer's place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// Laps behind.
    pub laps: i32,
    /// Seconds behind; with laps, 0.
    pub time: Fixed,
}

impl Progress {
    /// The time slot of a lap (`+0x18`): its time, and for lap 0 when the line was first
    /// crossed, which the lap starts since add up to.
    fn slot(&self, lap: u8) -> Fixed {
        if lap == 0 {
            self.lap_times
                .iter()
                .fold(self.lap_start, |start, &time| start - time)
        } else {
            self.lap_times
                .get(usize::from(lap) - 1)
                .copied()
                .unwrap_or_default()
        }
    }

    /// A sector's time in a lap (`+0x2C`).
    fn split(&self, lap: u8, sector: usize) -> Fixed {
        usize::from(lap)
            .checked_sub(1)
            .and_then(|k| self.splits.get(k)?.get(sector).copied())
            .unwrap_or_default()
    }

    fn finished(&self) -> bool {
        self.finish_time.is_some()
    }
}

/// The racer's gap to the leader.
#[must_use]
pub fn gap(leader: &Progress, racer: &Progress, sectors: usize) -> Gap {
    let mut gap = Gap::default();
    if racer.lap == 0 {
        return gap;
    }
    if leader.finished() {
        gap.time = gap_to_finished(leader, racer);
        return gap;
    }
    let laps = i32::from(leader.lap) - i32::from(racer.lap);
    let sectors_ahead = leader.sector as i32 - racer.sector as i32;
    let lapped = laps > 1
        || (laps == 1
            && (sectors_ahead > 0
                || (sectors_ahead == 0 && leader.sector_start < racer.sector_start)));
    if !lapped {
        gap.time = gap_in_lap(leader, racer, sectors);
        return gap;
    }
    gap.laps = laps;
    if laps > 1
        && (sectors_ahead < 0 || (sectors_ahead == 0 && leader.sector_start > racer.sector_start))
    {
        gap.laps -= 1;
    }
    gap
}

/// The racer's gap to the car one place ahead: as [`gap`], but a lap down already when that car is
/// in the same or a later sector, with no tie on the sector start.
#[must_use]
pub fn gap_to_ahead(ahead: &Progress, racer: &Progress, sectors: usize) -> Gap {
    let mut gap = Gap::default();
    if racer.lap == 0 {
        return gap;
    }
    if ahead.finished() {
        gap.time = gap_to_finished(ahead, racer);
        return gap;
    }
    let laps = i32::from(ahead.lap) - i32::from(racer.lap);
    let sectors_ahead = ahead.sector as i32 - racer.sector as i32;
    if laps <= 0 || (laps == 1 && sectors_ahead < 0) {
        gap.time = gap_in_lap(ahead, racer, sectors);
        return gap;
    }
    gap.laps = if laps > 1 && sectors_ahead < 0 {
        laps - 1
    } else {
        laps
    };
    gap
}

/// Since the leader was where the racer is: at the line, the two lap starts; in a sector, the
/// leader's time there from its lap start and splits.
fn gap_in_lap(leader: &Progress, racer: &Progress, sectors: usize) -> Fixed {
    if racer.sector == 0 {
        let start = |p: &Progress| if p.lap <= 1 { p.slot(0) } else { p.lap_start };
        return start(racer) - start(leader);
    }
    let mut there = leader.lap_start;
    if leader.lap > racer.lap {
        for s in (racer.sector..sectors).rev() {
            there -= leader.split(racer.lap, s);
        }
    } else {
        for s in 0..racer.sector {
            there += leader.split(racer.lap, s);
        }
    }
    racer.sector_start - there
}

/// Behind a leader who has finished: finish to finish, or the leader's laps and splits up to the
/// racer's place, counted from 0 rather than from the start.
fn gap_to_finished(leader: &Progress, racer: &Progress) -> Fixed {
    if racer.finished() {
        return racer.sector_start - leader.sector_start;
    }
    let mut there = Fixed::ZERO;
    for lap in 1..racer.lap {
        there += leader.slot(lap);
    }
    for s in 0..racer.sector {
        there += leader.split(racer.lap, s);
    }
    racer.sector_start - there
}

/// The race order: ranks change only when a racer's crossing counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranking {
    /// Racers by rank, the leader first.
    order: Vec<usize>,
}

impl Ranking {
    /// The grid order: racer `r` starts at rank `r + 1`.
    #[must_use]
    pub fn new(racers: usize) -> Self {
        Self {
            order: (0..racers).collect(),
        }
    }

    /// The start order: racer `r` on grid slot `slots[r]` starts at rank `slots[r] + 1`. The slots
    /// are distinct and below the racer count.
    #[must_use]
    pub fn on_grid(slots: &[usize]) -> Self {
        let mut order = vec![0; slots.len()];
        for (racer, &slot) in slots.iter().enumerate() {
            order[slot] = racer;
        }
        Self { order }
    }

    /// A racer's rank, 1 up.
    #[must_use]
    pub fn rank(&self, racer: usize) -> u8 {
        self.order
            .iter()
            .position(|&r| r == racer)
            .map_or(0, |k| k as u8 + 1)
    }

    /// Racers by rank.
    #[must_use]
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// Puts a racer first; those ahead of it move one down (`RACE` cheat).
    pub fn lead(&mut self, racer: usize) {
        if let Some(k) = self.order.iter().position(|&r| r == racer) {
            self.order[..=k].rotate_right(1);
        }
    }

    /// The running update of `racer`'s rank, as its place on the track graph changes: it moves up
    /// past the racers ahead that are on an earlier lap or sector, or on the same and behind it on
    /// the lap. Finishers are never passed. Gives who passed whom.
    ///
    /// *A quirk kept:* a racer it does not pass does not stop the scan, so it can pass the one
    /// before, which then takes its place. `humans` are the human players' racers: near them the
    /// graph's arcs decide too.
    pub fn update(
        &mut self,
        racer: usize,
        racers: &[RankView<'_>],
        graph: &Graph,
        humans: Range<usize>,
    ) -> Vec<(usize, usize)> {
        let mut passes = Vec::new();
        let Some(mut own) = self.order.iter().position(|&r| r == racer) else {
            return passes;
        };
        if own == 0 {
            return passes;
        }
        let me = &racers[racer];
        let mut ahead = own - 1;
        let first = racers[self.order[ahead]].progress;
        if first.lap > me.progress.lap || first.sector > me.progress.sector {
            return passes;
        }
        let finished = racers.iter().filter(|r| r.progress.finished()).count();
        loop {
            if ahead < finished {
                return passes;
            }
            let other = self.order[ahead];
            let them = racers[other].progress;
            let pass = them.lap < me.progress.lap
                || them.sector < me.progress.sector
                || passes_on_the_lap(
                    me,
                    &racers[other],
                    graph,
                    if humans.contains(&racer) || humans.contains(&other) {
                        Scrutiny::Places
                    } else {
                        Scrutiny::Distance
                    },
                );
            if pass {
                self.order[own] = other;
                self.order[ahead] = racer;
                passes.push((racer, other));
                own = ahead;
            }
            let Some(next) = ahead.checked_sub(1) else {
                return passes;
            };
            ahead = next;
            if racers[self.order[ahead]].progress.lap > me.progress.lap {
                return passes;
            }
        }
    }

    /// A counted crossing of `racer`: it moves up before the first racer above it that has not
    /// finished and is behind it, on a lower lap or in a lower sector of the same.
    pub fn counted(&mut self, racer: usize, progress: &[&Progress]) {
        let Some(old) = self.order.iter().position(|&r| r == racer) else {
            return;
        };
        let me = progress[racer];
        let behind = |other: &Progress| {
            other.finish_time.is_none()
                && (other.lap < me.lap || (other.lap == me.lap && other.sector < me.sector))
        };
        if let Some(place) = self.order[..old].iter().position(|&r| behind(progress[r])) {
            self.order.remove(old);
            self.order.insert(place, racer);
        }
    }
}

fn chain_timing(track: &Track, events: &[TrackEvent], first: Option<usize>) -> Vec<Timing> {
    let mut out = Vec::new();
    let mut at = first;
    for _ in 0..LONGEST_CHAIN {
        let Some(event) = at.and_then(|index| events.get(index)) else {
            break;
        };
        match track.event_types.get(event.kind).map(String::as_str) {
            Some(CHECKPOINT) => out.push(Timing::Checkpoint),
            Some(LAP_LINE) => out.push(Timing::LapLine),
            _ => {}
        }
        at = event.next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Fixed = Fixed::from_raw(0x444);
    const LINE: usize = 35;
    /// The beacons that end sectors 0 to 2, in order.
    const CHECKPOINTS: [usize; 3] = [40, 32, 0];

    /// BELTANE's layout: the line, three checkpoints, four sectors.
    fn race(laps: u8) -> Race {
        run(laps, RunKind::Race)
    }

    fn run(laps: u8, kind: RunKind) -> Race {
        let timing = [(LINE, Timing::LapLine)]
            .into_iter()
            .chain(CHECKPOINTS.map(|b| (b, Timing::Checkpoint)))
            .map(|(beacon, event)| ((beacon, CrossingDirection::Forward), vec![event]))
            .collect();
        Race {
            laps,
            kind,
            sectors: 4,
            sector_ends: vec![40, 32, 0, usize::MAX],
            timing,
            clock: Fixed::ZERO,
            progress: Progress {
                lap: 0,
                sector: 0,
                lap_start: Fixed::ZERO,
                sector_start: Fixed::ZERO,
                lap_times: Vec::new(),
                splits: Vec::new(),
                finish_time: None,
            },
            best_lap: None,
            best_sectors: vec![None; 4],
            messages: Vec::new(),
            end_countdown: None,
            over: false,
        }
    }

    fn cross(beacon: usize) -> [BeaconCrossing; 1] {
        [BeaconCrossing {
            beacon,
            direction: CrossingDirection::Forward,
        }]
    }

    /// Some ticks, then a crossing.
    fn drive(race: &mut Race, ticks: u32, beacon: usize) {
        for _ in 0..ticks {
            race.update(&[], TICK);
        }
        race.update(&cross(beacon), TICK);
    }

    fn lap(race: &mut Race, ticks_per_sector: u32) {
        for beacon in CHECKPOINTS {
            drive(race, ticks_per_sector, beacon);
        }
        drive(race, ticks_per_sector, LINE);
    }

    fn ticks(n: u32) -> Fixed {
        Fixed::from_raw(TICK.raw() * n as i32)
    }

    fn at(lap: u8, sector: usize) -> Progress {
        Progress {
            lap,
            sector,
            lap_start: Fixed::ZERO,
            sector_start: Fixed::ZERO,
            lap_times: Vec::new(),
            splits: Vec::new(),
            finish_time: None,
        }
    }

    /// On BELTANE's graph: two racers on the same lap and sector, the one ranked second
    /// further along the arc. It moves up at once, between computer drivers by the lap distance
    /// and with the player by the arc and where the cars are.
    #[test]
    fn a_racer_further_along_moves_up_at_once() {
        use open_pod_data::{DirSource, GameData, locate_data_dir};
        use open_pod_formats::AssetVariant;
        let Some(root) = locate_data_dir(None) else {
            eprintln!("no game data: skipped");
            return;
        };
        let data = GameData::new(DirSource::new(root));
        let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
        let track = data
            .load_track(tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE"))
            .expect("track");
        let graph = Graph::from_level(&track.forward.difficulties[1]).expect("graph");
        let arc = (0..track.forward.difficulties[1]
            .graph
            .as_ref()
            .expect("graph")
            .arcs
            .len())
            .find(|&a| graph.arc_points(a).len() > 40)
            .expect("a long arc");
        let points = graph.arc_points(arc);
        let place = |index: usize| (GraphPosition { arc, index }, points[index]);
        let (behind, ahead) = (place(5), place(30));
        let progress = at(1, 0);
        for player in [2, 0, 1] {
            let racers = [
                RankView {
                    progress: &progress,
                    at: Some(behind.0),
                    position: behind.1,
                },
                RankView {
                    progress: &progress,
                    at: Some(ahead.0),
                    position: ahead.1,
                },
            ];
            let mut ranking = Ranking::new(2);
            assert_eq!(
                ranking.update(1, &racers, &graph, player..player + 1),
                [(1, 0)],
                "player {player}"
            );
            assert_eq!(ranking.order(), [1, 0]);
            // And not back: the first is still behind.
            assert_eq!(ranking.update(0, &racers, &graph, player..player + 1), []);
        }
    }

    /// The `RACE` cheat's leader: the racers ahead of it move one down, those behind stay.
    #[test]
    fn a_racer_put_first_moves_those_ahead_down() {
        let mut ranking = Ranking::new(4);
        ranking.lead(2);
        assert_eq!(ranking.order(), [2, 0, 1, 3]);
        ranking.lead(2);
        assert_eq!(ranking.order(), [2, 0, 1, 3]);
    }

    #[test]
    fn the_start_ranks_follow_the_grid_slots() {
        // The player (racer 0) starts behind three computer drivers, in last place.
        let ranking = Ranking::on_grid(&[3, 0, 1, 2]);
        assert_eq!(ranking.order(), [1, 2, 3, 0]);
        assert_eq!(ranking.rank(0), 4);
    }

    #[test]
    fn a_racer_moves_up_past_those_behind_it_only_when_its_crossing_counts() {
        let mut ranking = Ranking::new(4);
        // Racer 2 reaches lap 1, sector 1, while the others are still in sector 0.
        let progress = [at(1, 0), at(1, 0), at(1, 1), at(1, 0)];
        let refs: Vec<&Progress> = progress.iter().collect();
        ranking.counted(2, &refs);
        assert_eq!(ranking.order(), [2, 0, 1, 3]);
        assert_eq!(ranking.rank(2), 1);

        // Racer 3 reaches the same place: it stays behind racer 2, who got there first.
        let progress = [at(1, 0), at(1, 0), at(1, 1), at(1, 1)];
        let refs: Vec<&Progress> = progress.iter().collect();
        ranking.counted(3, &refs);
        assert_eq!(ranking.order(), [2, 3, 0, 1]);
    }

    #[test]
    fn the_first_crossing_of_the_line_starts_lap_one() {
        let mut race = race(3);
        drive(&mut race, 10, LINE);
        assert_eq!(race.progress.lap, 1);
        assert_eq!(race.messages, [RaceMessage::Lap(1)]);
        // Timed from the line, with the clock before the crossing's own tick.
        assert_eq!(race.progress.lap_start, ticks(10));
    }

    #[test]
    fn a_lap_takes_the_time_from_line_to_line() {
        let mut race = race(3);
        drive(&mut race, 10, LINE);
        lap(&mut race, 99);

        assert_eq!(race.progress.lap, 2);
        // Each sector: 99 ticks of driving and the tick of its crossing.
        assert_eq!(race.progress.lap_times, [ticks(400)]);
        assert_eq!(race.progress.splits[0], [ticks(100); 4]);
        assert_eq!(race.best_lap, Some(ticks(400)));
    }

    /// The anti-cut check: a checkpoint missed means the line does not count.
    #[test]
    fn a_skipped_checkpoint_keeps_the_lap_from_counting() {
        let mut race = race(3);
        drive(&mut race, 10, LINE);
        drive(&mut race, 50, CHECKPOINTS[0]);
        drive(&mut race, 50, CHECKPOINTS[2]);
        drive(&mut race, 50, LINE);

        assert_eq!(race.progress.lap, 1);
        assert_eq!(race.progress.sector, 1);
        assert_eq!(race.progress.lap_times, []);
    }

    #[test]
    fn checkpoints_count_only_in_order() {
        let mut race = race(3);
        drive(&mut race, 10, LINE);
        drive(&mut race, 10, CHECKPOINTS[1]);
        assert_eq!(race.progress.sector, 0);
        drive(&mut race, 10, CHECKPOINTS[0]);
        assert_eq!(race.progress.sector, 1);
    }

    #[test]
    fn checkpoints_before_the_line_do_not_count() {
        let mut race = race(3);
        drive(&mut race, 10, CHECKPOINTS[0]);
        assert_eq!(race.progress.lap, 0);
        assert_eq!(race.progress.sector, 0);
    }

    #[test]
    fn crossing_the_line_backwards_changes_nothing() {
        let mut race = race(3);
        drive(&mut race, 10, LINE);
        race.update(
            &[BeaconCrossing {
                beacon: LINE,
                direction: CrossingDirection::Backward,
            }],
            TICK,
        );
        assert_eq!(race.progress.lap, 1);
    }

    #[test]
    fn the_last_lap_is_announced_and_the_finish_ends_the_race() {
        let mut race = race(2);
        drive(&mut race, 10, LINE);
        lap(&mut race, 50);
        assert_eq!(race.messages, [RaceMessage::LastLap]);

        lap(&mut race, 40);
        assert_eq!(race.messages, [RaceMessage::Finished]);
        assert_eq!(race.progress.lap, 3);
        // Each sector: 40 ticks and the crossing's own.
        assert_eq!(race.best_lap, Some(ticks(164)));
        assert_eq!(race.best_sectors, [Some(ticks(41)); 4]);
        assert!(race.progress.finish_time.is_some());

        // Three seconds later the race is over.
        while !race.over {
            race.update(&[], TICK);
        }
        let after = race.clock - race.progress.finish_time.unwrap_or_default();
        assert!(
            after >= END_COUNTDOWN && after < END_COUNTDOWN + ticks(2),
            "{after:?}"
        );
    }

    #[test]
    fn after_the_finish_nothing_counts() {
        let mut race = race(1);
        drive(&mut race, 10, LINE);
        lap(&mut race, 50);
        let finished = race.progress.clone();
        lap(&mut race, 50);
        assert_eq!(race.progress, finished);
    }

    /// Time Attack times the run from the line: the clock restarts there.
    #[test]
    fn time_attack_starts_the_clock_at_the_line() {
        let mut race = run(3, RunKind::TimeAttack);
        drive(&mut race, 10, LINE);
        assert_eq!(race.progress.lap, 1);
        assert_eq!(race.messages, [RaceMessage::Lap(1)]);
        assert_eq!(race.progress.lap_start, Fixed::ZERO);
        // The crossing's own tick.
        assert_eq!(race.clock, TICK);

        lap(&mut race, 99);
        assert_eq!(race.progress.lap_times, [ticks(400)]);
    }

    /// Free practice: lap 1 forever, every lap timed, no messages, no finish.
    #[test]
    fn free_practice_laps_without_end() {
        let mut race = run(1, RunKind::FreePractice);
        drive(&mut race, 10, LINE);
        assert_eq!(race.clock, TICK);
        assert_eq!(race.messages, []);
        assert_eq!(race.practice_lap(), Some(1));

        lap(&mut race, 99);
        lap(&mut race, 49);
        lap(&mut race, 79);
        assert_eq!(race.progress.lap, 1);
        assert_eq!(race.messages, []);
        assert_eq!(race.progress.finish_time, None);
        assert_eq!(
            race.progress.lap_times,
            [ticks(400), ticks(200), ticks(320)]
        );
        assert_eq!(race.best_lap, Some(ticks(200)));
        assert_eq!(race.practice_lap(), Some(4));
        assert!(!race.over);
    }

    #[test]
    fn only_free_practice_counts_practice_laps() {
        let mut race = race(3);
        drive(&mut race, 10, LINE);
        assert_eq!(race.practice_lap(), None);
    }
}
