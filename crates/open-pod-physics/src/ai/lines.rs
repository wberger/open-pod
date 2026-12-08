// SPDX-License-Identifier: GPL-3.0-or-later
//! The driving lines as the AI uses them.
//!
//! ```text
//!   positions   all line points, one array: a cursor walks it and may run into the next line
//!   sections    per section beacon, its alternative lines ("trails")
//!   "Troncon"   crossing a section beacon picks the line nearest the driver's level
//! ```

use std::collections::HashMap;

use open_pod_formats::track::DrivingLines;
use open_pod_math::{Fixed, FixedVec3};

use crate::beacons::Chains;
use crate::graph::{Graph, GraphPosition};
use crate::script::{DriverEvent, EventRef, Script};

/// Constraint types, the low four bits of a line's flags.
pub(crate) const TYPE_MASK: u32 = 0xF;
pub(crate) const REQUIRE_SPEED: u32 = 1;
pub(crate) const LIMIT_SPEED: u32 = 2;
pub(crate) const STOP_ATTACK: u32 = 3;
pub(crate) const RECOVER: u32 = 4;
pub(crate) const PIT: u32 = 5;
pub(crate) const START: u32 = 6;
/// A line never chosen.
const DISABLED: u32 = 0x80;
/// A hidden shortcut's line.
const SHORTCUT: u32 = 0x40;
/// A shortcut this high is hidden: above every driver's level. Each `Pistes cachees` brings it
/// down by as much, while it is that high.
const HIDDEN: i32 = 30;
/// The speed parameter: the high half.
pub(crate) const PARAMETER: u32 = 0xFFFF_0000;
/// Level differences start here.
const WORST_LEVEL: i32 = 100;
/// Searches start at this Manhattan distance.
const SEARCH_LIMIT: Fixed = Fixed::from_int(40);
/// The cursor moves on within this X + Y distance of its next point.
const REACHED: Fixed = Fixed::from_int(8);
/// At a fork, a car this far from its graph point looks at the other arcs.
const OFF_ARC: Fixed = Fixed::from_int(50);

/// One driving line. Its fields stay as loaded: what the race changes is in the script's state, which
/// a rollback restores.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line {
    /// The file's int32, read back as the int16 the loader packs it into.
    pub level: i32,
    /// First point in the positions.
    pub start: usize,
    /// Points.
    pub count: usize,
    /// The constraint word.
    pub flags: u32,
}

impl Line {
    /// Its level after `reveals` runs of `Pistes cachees`: each brings a shortcut at 30 or more down
    /// by 30.
    fn level_after(&self, reveals: u32) -> i32 {
        if self.flags & SHORTCUT == 0 || self.level < HIDDEN {
            return self.level;
        }
        let steps = u32::try_from(self.level / HIDDEN)
            .unwrap_or_default()
            .min(reveals);
        self.level - HIDDEN * steps as i32
    }
}

/// The lines of a race's difficulty.
#[derive(Clone, Debug, Default)]
pub struct AiTrack {
    pub(crate) positions: Vec<FixedVec3>,
    pub(crate) sections: Vec<Vec<Line>>,
    /// Every line of type recover, pit or start, in section order.
    pub(crate) recovery: Vec<Line>,
    /// The section of each section event the load numbered.
    pub(crate) section_events: HashMap<EventRef, usize>,
    /// The constraint of each constraint event the lines name (`.rso` `PLANS CONTRAINTES`).
    pub(crate) constraint_events: HashMap<EventRef, u32>,
    /// The section of each pit decision the load numbered.
    pub(crate) pit_events: HashMap<EventRef, usize>,
}

impl AiTrack {
    /// The lines of one difficulty, wired to the events of the race's chains (`script`, the forward
    /// direction's).
    #[must_use]
    pub fn new(script: &Script, lines: &DrivingLines) -> Self {
        let sections: Vec<Vec<Line>> = lines
            .sections
            .iter()
            .map(|trails| {
                trails
                    .iter()
                    .map(|t| Line {
                        level: i32::from(t.level as i16),
                        start: t.start,
                        count: t.count,
                        flags: t.constraint,
                    })
                    .collect()
            })
            .collect();
        let recovery = sections
            .iter()
            .flatten()
            .filter(|l| matches!(l.flags & TYPE_MASK, RECOVER | PIT | START))
            .copied()
            .collect();

        // The game writes the numbers into the events' parameters at load: each
        // beacon's first section event forward, then backward, takes the next section. A later
        // number for the same event, in a chain that shares it, wins.
        let find = |first, wanted| script.find_driver_event(first, wanted);
        let mut section_events = HashMap::new();
        let mut constraint_events = HashMap::new();
        let mut pit_events = HashMap::new();
        let mut next = 0;
        for beacon in 0..script.beacon_count() {
            let Chains { forward, backward } = script.beacon_chains(beacon);
            // The pit search looks in the forward chain, then the backward one: a forward section's
            // pit decision may sit in the backward chain, where that chain's own section then
            // replaces it.
            if let Some(section) = find(forward, DriverEvent::Section) {
                section_events.insert(section, next);
                let pit = find(forward, DriverEvent::PitDecision)
                    .or_else(|| find(backward, DriverEvent::PitDecision));
                if let Some(pit) = pit {
                    pit_events.insert(pit, next);
                }
                next += 1;
            }
            if let Some(section) = find(backward, DriverEvent::Section) {
                section_events.insert(section, next);
                if let Some(pit) = find(backward, DriverEvent::PitDecision) {
                    pit_events.insert(pit, next);
                }
                next += 1;
            }
        }
        for &(beacon, constraint) in &lines.constraints {
            let forward = usize::try_from(beacon)
                .ok()
                .and_then(|b| script.beacon_chains(b).forward);
            if let Some(event) = find(forward, DriverEvent::Constraint) {
                constraint_events.insert(event, constraint);
            }
        }
        Self {
            positions: lines.positions.clone(),
            sections,
            recovery,
            section_events,
            constraint_events,
            pit_events,
        }
    }

    /// A line point; the game reads on past the end, here the last point repeats.
    pub(crate) fn point(&self, index: usize) -> FixedVec3 {
        self.positions
            .get(index)
            .or(self.positions.last())
            .copied()
            .unwrap_or_default()
    }

    /// The line a driver of this level takes at a section: the level nearest, on a tie a later line
    /// below the driver's level. `speed` is the car's, for lines that require one.
    /// `reveals` counts the `Pistes cachees` run so far.
    pub(crate) fn choose(
        &self,
        section: usize,
        level: i32,
        speed: Fixed,
        reveals: u32,
    ) -> Option<(usize, Line)> {
        let mut best = WORST_LEVEL;
        let mut chosen = None;
        for (index, line) in self.sections.get(section)?.iter().enumerate() {
            if line.flags & DISABLED != 0 {
                continue;
            }
            let line_level = line.level_after(reveals);
            let gap = (level - line_level).wrapping_abs();
            if gap > best {
                continue;
            }
            let kind = line.flags & TYPE_MASK;
            if kind == REQUIRE_SPEED && speed.raw() as u32 <= line.flags & PARAMETER {
                continue;
            }
            if matches!(kind, RECOVER | PIT | START) {
                continue;
            }
            if gap == best {
                if line_level < level {
                    chosen = Some((index, *line));
                }
            } else {
                best = gap;
                chosen = Some((index, *line));
            }
        }
        chosen
    }

    /// The section's pit line open to a racer: the first one not disabled, of type pit, with the
    /// racer's bit in its parameter.
    pub(crate) fn pit_line(&self, section: usize, racer: usize) -> Option<Line> {
        let bit = 1u32.checked_shl(racer as u32)?;
        self.sections.get(section)?.iter().copied().find(|line| {
            line.flags & DISABLED == 0
                && line.flags & TYPE_MASK == PIT
                && (line.flags >> 16) & bit != 0
        })
    }

    /// The arc of a section's line: a lone arc, or the one listing the line.
    pub(crate) fn arc_of(graph: &Graph, section: usize, line: usize) -> Option<usize> {
        let out = graph.outgoing(section);
        if out.len() == 1 {
            return out.first().copied();
        }
        out.iter().copied().find(|&arc| {
            graph
                .arc_trails(arc)
                .iter()
                .any(|&t| usize::try_from(t) == Ok(line))
        })
    }

    /// The closest point within 40 on the lines of the car's arc.
    fn nearest_on_arc(&self, graph: &Graph, at: GraphPosition, pos: FixedVec3) -> Option<usize> {
        let section = self.sections.get(graph.arc_parent(at.arc))?;
        let mut best = SEARCH_LIMIT;
        let mut found = None;
        for &t in graph.arc_trails(at.arc) {
            let Some(line) = usize::try_from(t).ok().and_then(|t| section.get(t)) else {
                continue;
            };
            for k in line.start..line.start + line.count {
                let d = manhattan(pos - self.point(k));
                if d < best {
                    best = d;
                    found = Some(k);
                }
            }
        }
        found
    }

    /// The closest point within 40 on a recovery line.
    pub(crate) fn nearest_recovery(&self, pos: FixedVec3) -> Option<usize> {
        let mut best = SEARCH_LIMIT;
        let mut found = None;
        for line in &self.recovery {
            for k in line.start..line.start + line.count.saturating_sub(1) {
                let d = manhattan(pos - self.point(k));
                if d < best {
                    best = d;
                    found = Some(k);
                }
            }
        }
        found
    }

    /// A point to drive on from: on the car's arc, else a recovery line, else the section whose
    /// first line passes closest, its nearest point by X + Y.
    pub(crate) fn nearest(
        &self,
        graph: Option<&Graph>,
        at: Option<GraphPosition>,
        pos: FixedVec3,
    ) -> Option<usize> {
        let graph = graph?;
        if let Some(found) = at.and_then(|at| self.nearest_on_arc(graph, at, pos)) {
            return Some(found);
        }
        if let Some(found) = self.nearest_recovery(pos) {
            return Some(found);
        }
        let mut best = Fixed::from_raw(i32::MAX);
        let mut found = None;
        let mut section = None;
        for (s, lines) in self.sections.iter().enumerate() {
            let Some(first) = lines.first() else { continue };
            for k in first.start..first.start + first.count.saturating_sub(1) {
                let d = manhattan(pos - self.point(k));
                if d < best {
                    best = d;
                    found = Some(k);
                    section = Some(s);
                }
            }
        }
        let mut best = Fixed::from_raw(i32::MAX);
        for line in section.map_or(&[][..], |s| &self.sections[s][..]) {
            if line.flags & DISABLED != 0 || line.flags & TYPE_MASK == REQUIRE_SPEED {
                continue;
            }
            for k in line.start..line.start + line.count.saturating_sub(1) {
                let d = flat_manhattan(pos - self.point(k));
                if d < best {
                    best = d;
                    found = Some(k);
                }
            }
        }
        found
    }
}

/// `|x| + |y| + |z|`, wrapping as the game's adds.
pub(crate) fn manhattan(d: FixedVec3) -> Fixed {
    Fixed::from_raw(
        d.x.raw()
            .wrapping_abs()
            .wrapping_add(d.y.raw().wrapping_abs())
            .wrapping_add(d.z.raw().wrapping_abs()),
    )
}

/// `|x| + |y|`.
pub(crate) fn flat_manhattan(d: FixedVec3) -> Fixed {
    Fixed::from_raw(
        d.x.raw()
            .wrapping_abs()
            .wrapping_add(d.y.raw().wrapping_abs()),
    )
}

/// What the cursor did this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Advance {
    /// It stays.
    Stay,
    /// It moved on, near its point: forks are checked.
    Reached,
    /// It moved on, past its point.
    Passed,
}

/// Moves the cursor along (after the graph update): on near its next point, or once past it.
pub(crate) fn advance(track: &AiTrack, cursor: &mut usize, pos: FixedVec3) -> Advance {
    let (p0, p1) = (track.point(*cursor), track.point(*cursor + 1));
    let to_next = flat_manhattan(pos - p1);
    if to_next < REACHED {
        *cursor += 1;
        return Advance::Reached;
    }
    let span = flat_manhattan(p1 - p0);
    let from_last = flat_manhattan(pos - p0);
    if from_last > span - REACHED && to_next <= from_last {
        *cursor += 1;
        return Advance::Passed;
    }
    Advance::Stay
}

/// At a fork, a car far from its graph point takes the other arcs' nearest point.
pub(crate) fn check_fork(graph: &Graph, at: &mut GraphPosition, pos: FixedVec3) {
    let node = graph.arc_parent(at.arc);
    let out = graph.outgoing(node);
    if out.len() <= 1 {
        return;
    }
    let Some(&point) = graph.arc_points(at.arc).get(at.index) else {
        return;
    };
    let mut best = manhattan(pos - point);
    if best <= OFF_ARC {
        return;
    }
    for &arc in out {
        if arc == at.arc {
            continue;
        }
        for (k, &p) in graph.arc_points(arc).iter().enumerate() {
            let d = manhattan(pos - p);
            if d < best {
                best = d;
                *at = GraphPosition { arc, index: k };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::AssetVariant;

    use super::*;

    /// Only hidden shortcuts come down, by 30 a reveal while at 30 or more.
    #[test]
    fn reveals_lower_hidden_shortcuts_only() {
        let line = |level, flags| Line {
            level,
            start: 0,
            count: 1,
            flags,
        };
        let levels = |reveals| {
            [
                line(35, SHORTCUT),
                line(29, SHORTCUT),
                line(35, 0),
                line(65, SHORTCUT),
            ]
            .map(|l| l.level_after(reveals))
        };
        assert_eq!(levels(0), [35, 29, 35, 65]);
        assert_eq!(levels(1), [5, 29, 35, 35]);
        assert_eq!(levels(2), [5, 29, 35, 5]);
        assert_eq!(levels(u32::MAX), [5, 29, 35, 5]);
    }

    /// A reveal changes the line taken, and taking the count back undoes it.
    #[test]
    fn the_choice_follows_the_reveals() {
        let line = |level, flags| Line {
            level,
            start: 0,
            count: 1,
            flags,
        };
        let ai = AiTrack {
            sections: vec![vec![line(9, 0), line(33, SHORTCUT)]],
            ..AiTrack::default()
        };
        let chosen = |reveals| ai.choose(0, 4, Fixed::ZERO, reveals).map(|(k, _)| k);
        assert_eq!(chosen(0), Some(0));
        assert_eq!(chosen(1), Some(1));
        assert_eq!(chosen(0), Some(0));
    }

    /// BELTANE's pit decisions get the sections next to its pit lines, as the loader hands them
    /// out: its computer drivers never take a pit line.
    #[test]
    fn beltanes_pit_decisions_have_no_pit_line() {
        let Some(root) = locate_data_dir(None) else {
            eprintln!("no game data: skipped");
            return;
        };
        let data = GameData::new(DirSource::new(root));
        let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
        let track = data
            .load_track(tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE"))
            .expect("track");
        let level = &track.forward.difficulties[1];
        let ai = AiTrack::new(
            &Script::new(&track),
            level.driving_lines.as_ref().expect("lines"),
        );

        let mut decided: Vec<usize> = ai.pit_events.values().copied().collect();
        decided.sort_unstable();
        assert_eq!(decided, [6, 7]);
        for racer in 0..8 {
            assert!(decided.iter().all(|&s| ai.pit_line(s, racer).is_none()));
            assert!(ai.pit_line(5, racer).is_some() && ai.pit_line(8, racer).is_some());
        }
    }
}
