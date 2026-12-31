// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_formats::track::{Difficulty as TrackLevel, TrackGraph};
use open_pod_math::{Fixed, FixedVec3};

/// A point filtered out when its lap distance is this far from the car's.
const LAP_FILTER: Fixed = Fixed::from_int(1000);
/// Following a car, a point counts only this close to its lap distance. A check moves some
/// 10 units, a junction's arcs differ by under 100; the other direction's line, where both share
/// the road, by about 1000 (BELTANE's tunnel). *Not in the game*, which takes that line then.
const FOLLOW_WINDOW: Fixed = Fixed::from_int(250);
/// Search limits of the steps of the game's graph search.
const NEAR_LIMIT: Fixed = Fixed::from_int(60);
const FAR_LIMIT: Fixed = Fixed::from_int(100);
/// An unfiltered result counts if the first pass's best is this many bits worse.
const UNFILTERED_SHIFT: u32 = 3;
/// A point this close ends the search of an arc.
const CLOSE_ENOUGH: Fixed = Fixed::from_int(10);
/// The search walks at most this many nodes.
const MAX_VISITED: usize = 99;
/// Height counts this many times in the distance.
const HEIGHT_FACTOR: u32 = 2;
/// A car has moved this far when its graph position is looked at again.
const CHECK_DISTANCE: Fixed = Fixed::from_raw(655_359);
/// The grid is searched among points this close to the line.
const START_DISTANCE: Fixed = Fixed::from_int(500);
/// A place this close before the line is moved past it when the car crosses it.
const LINE_REACH: Fixed = Fixed::from_int(500);
/// A slide walks the line while it stays this close to the car, flat.
const SLIDE_REACH: Fixed = Fixed::from_int(100);
/// A slide's step: on until the lap distance changed by this much.
const SLIDE_STEP: Fixed = Fixed::from_int(30);
/// Points a slide's step passes at most, and steps a walk takes at most.
const SLIDE_POINTS: u32 = 10;

/// Which way a slide walks the line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Walk {
    On,
    Back,
}

/// Where a car is on the track graph: an arc and a point on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GraphPosition {
    /// The arc.
    pub arc: usize,
    /// The reference point on the arc.
    pub index: usize,
}

/// An arc with its reference points.
#[derive(Clone, Debug)]
struct Arc {
    parent: usize,
    child: usize,
    points: Vec<FixedVec3>,
    distances: Vec<Fixed>,
}

/// The track graph with its points resolved.
#[derive(Clone, Debug)]
pub struct Graph {
    arcs: Vec<Arc>,
    source: TrackGraph,
}

/// The best point so far (result record).
#[derive(Clone, Copy)]
struct Best {
    at: GraphPosition,
    distance: Fixed,
}

/// The state of one search.
struct Search {
    centre: FixedVec3,
    lap: Fixed,
    filter: bool,
    /// The lap distance window of points while filtered.
    window: Fixed,
    /// The lap's length, when the window reaches across the line.
    wrap: Option<Fixed>,
    best: Best,
    visited: Vec<usize>,
}

impl Search {
    /// How far a lap distance lies from the search's: around the lap, when it wraps.
    fn lap_gap(&self, distance: Fixed) -> Fixed {
        let gap = (self.lap - distance).abs();
        self.wrap.map_or(gap, |length| gap.min(length - gap))
    }
}

/// `|dx| + |dy| + |dz|`.
fn manhattan(a: FixedVec3, b: FixedVec3) -> Fixed {
    let d = a - b;
    d.x.abs() + d.y.abs() + d.z.abs()
}

/// `max(|dx|, |dy|, 4·|dz|)`.
fn point_distance(a: FixedVec3, b: FixedVec3) -> Fixed {
    let d = a - b;
    d.x.abs().max(d.y.abs()).max(d.z.shl(HEIGHT_FACTOR).abs())
}

impl Graph {
    /// Builds the graph of a difficulty level, if it has one.
    #[must_use]
    pub fn from_level(level: &TrackLevel) -> Option<Self> {
        let (source, lines) = (level.graph.as_ref()?, level.driving_lines.as_ref()?);
        let arcs = source
            .arcs
            .iter()
            .map(|arc| {
                let trail = usize::try_from(*arc.trails.get(arc.reference)?).ok()?;
                let trail = lines.sections.get(arc.parent)?.get(trail)?;
                Some(Arc {
                    parent: arc.parent,
                    child: arc.child,
                    points: lines.points(trail).to_vec(),
                    distances: arc.distances.clone(),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            arcs,
            source: source.clone(),
        })
    }

    /// The position at a race start: the nearest point in the last stretch of the lap, as the grid
    /// lies before the line and distances count down to it.
    #[must_use]
    pub fn start_position(&self, centre: FixedVec3) -> GraphPosition {
        self.nearest_where(centre, |distance| distance <= START_DISTANCE)
    }

    /// The nearest point of all arcs.
    #[must_use]
    pub fn nearest(&self, centre: FixedVec3) -> GraphPosition {
        self.nearest_where(centre, |_| true)
    }

    fn nearest_where(&self, centre: FixedVec3, allowed: impl Fn(Fixed) -> bool) -> GraphPosition {
        let mut best = GraphPosition { arc: 0, index: 0 };
        let mut nearest = Fixed::from_raw(i32::MAX);
        for (a, arc) in self.arcs.iter().enumerate() {
            for (i, (&point, &distance)) in arc.points.iter().zip(&arc.distances).enumerate() {
                let d = point_distance(centre, point);
                if allowed(distance) && d < nearest {
                    nearest = d;
                    best = GraphPosition { arc: a, index: i };
                }
            }
        }
        best
    }

    /// Finds the position again after moving. Two passes: first only points near the car's lap
    /// distance; then all, where a result must be 8 times closer than the first pass's best.
    /// Without a result the position stays.
    #[must_use]
    pub fn relocate(&self, centre: FixedVec3, from: GraphPosition) -> GraphPosition {
        let mut search = self.search(centre, from, LAP_FILTER);
        let arc = &self.arcs[from.arc];
        if self.run_pass(&mut search, arc) {
            return search.best.at;
        }

        let first_pass = search.best.distance;
        search.filter = false;
        search.visited.clear();
        if self.run_pass(&mut search, arc)
            && first_pass.sar(UNFILTERED_SHIFT) > search.best.distance
        {
            return search.best.at;
        }
        from
    }

    /// Keeps up with a car that has moved a little since `from`: as the first pass of
    /// [`Self::relocate`], with points near the lap distance only, keeping `from` if none is
    /// closer. The window reaches across the line, where distances jump from 0 to the lap's
    /// length. Where the best is still far, as after a jump, the full search.
    #[must_use]
    pub fn follow(&self, centre: FixedVec3, from: GraphPosition) -> GraphPosition {
        let mut search = self.search(centre, from, FOLLOW_WINDOW);
        search.wrap = Some(self.length());
        let found = self.run_pass(&mut search, &self.arcs[from.arc]);
        if found || search.best.distance < FAR_LIMIT {
            return search.best.at;
        }
        self.relocate(centre, from)
    }

    /// A filtered search from `from`, to beat its point.
    fn search(&self, centre: FixedVec3, from: GraphPosition, window: Fixed) -> Search {
        let arc = &self.arcs[from.arc];
        let lap = arc.distances.get(from.index).copied().unwrap_or_default();
        let current = point_distance(
            centre,
            arc.points.get(from.index).copied().unwrap_or(centre),
        );
        Search {
            centre,
            lap,
            filter: true,
            window,
            wrap: None,
            best: Best {
                at: from,
                distance: current,
            },
            visited: Vec::new(),
        }
    }

    /// The steps of one pass: around the current arc, then all nodes.
    fn run_pass(&self, search: &mut Search, arc: &Arc) -> bool {
        self.local_search(search, arc)
            || (0..self.source.nodes.len()).any(|node| self.search_node(search, node, FAR_LIMIT))
    }

    fn local_search(&self, search: &mut Search, arc: &Arc) -> bool {
        let parent = &self.source.nodes[arc.parent];
        if parent.neighbour.is_none() && self.search_node(search, arc.parent, NEAR_LIMIT) {
            return true;
        }
        let mut record = parent.neighbour;
        while let Some(index) = record {
            let Some(neighbour) = self.source.neighbours.get(index) else {
                break;
            };
            if self.search_tree(search, neighbour.node, neighbour.exclude) {
                return true;
            }
            record = neighbour.next;
        }
        if self.search_node(search, arc.child, FAR_LIMIT) {
            return true;
        }
        parent
            .incoming
            .iter()
            .any(|&incoming| self.search_node(search, self.arcs[incoming].parent, FAR_LIMIT))
    }

    /// The closest point of an arc. Returns `true` for a hit under the limit.
    fn search_arc(&self, search: &mut Search, index: usize, limit: Fixed) -> bool {
        let arc = &self.arcs[index];
        let mut found = false;
        for (i, (&point, &distance)) in arc.points.iter().zip(&arc.distances).enumerate() {
            let d = point_distance(search.centre, point);
            if d >= search.best.distance
                || (search.filter && search.lap_gap(distance) >= search.window)
            {
                continue;
            }
            search.best = Best {
                at: GraphPosition {
                    arc: index,
                    index: i,
                },
                distance: d,
            };
            found = true;
            if d < CLOSE_ENOUGH {
                break;
            }
        }
        found && search.best.distance < limit
    }

    /// The arcs leaving a node.
    fn search_node(&self, search: &mut Search, node: usize, limit: Fixed) -> bool {
        let before = search.best.distance;
        let improved =
            |search: &Search| search.best.distance != before && search.best.distance < limit;
        if search.visited.contains(&node) {
            return improved(search);
        }
        let near = |search: &Search, other: usize| {
            !search.filter || search.lap_gap(self.source.nodes[other].distance) < LAP_FILTER
        };
        let node_near = near(search, node);
        for &arc in &self.source.nodes[node].outgoing {
            if (node_near || near(search, self.arcs[arc].child))
                && self.search_arc(search, arc, limit)
            {
                return true;
            }
        }
        if search.visited.len() >= MAX_VISITED {
            search.visited.pop();
        }
        search.visited.push(node);
        improved(search)
    }

    /// Depth first from a node.
    fn search_tree(&self, search: &mut Search, node: usize, exclude: Option<usize>) -> bool {
        if self.search_node(search, node, FAR_LIMIT) {
            return true;
        }
        for &arc in &self.source.nodes[node].outgoing {
            let child = self.arcs[arc].child;
            if Some(child) != exclude
                && !search.visited.contains(&child)
                && self.search_tree(search, child, exclude)
            {
                return true;
            }
        }
        false
    }

    /// The track's direction at a position: to the next point, at the end of an arc to the mean of
    /// the next arcs' first points.
    #[must_use]
    pub fn direction(&self, at: GraphPosition) -> FixedVec3 {
        let arc = &self.arcs[at.arc];
        let point = arc.points[at.index.min(arc.points.len() - 1)];
        if at.index + 1 < arc.points.len() {
            return arc.points[at.index + 1] - point;
        }
        let outgoing = &self.source.nodes[arc.child].outgoing;
        let mut sum = FixedVec3::ZERO;
        for &next in outgoing {
            sum += self.arcs[next].points.first().copied().unwrap_or(point);
        }
        let count = i32::try_from(outgoing.len()).unwrap_or(1).max(1);
        let mean = FixedVec3::from_raw(
            sum.x.raw() / count,
            sum.y.raw() / count,
            sum.z.raw() / count,
        );
        mean - point
    }

    /// The lap distance at a position: counts down to the line.
    #[must_use]
    pub fn distance(&self, at: GraphPosition) -> Fixed {
        let arc = &self.arcs[at.arc];
        arc.distances.get(at.index).copied().unwrap_or_default()
    }

    /// The lap's length.
    #[must_use]
    pub fn length(&self) -> Fixed {
        self.source.length
    }

    /// A place moved past the line, as the game moves a racer's when it crosses the line forward:
    /// within [`LINE_REACH`] of it, stepped on point by point until past half the lap. Elsewhere
    /// unchanged.
    #[must_use]
    pub fn past_the_line(&self, at: GraphPosition) -> GraphPosition {
        if self.distance(at) >= LINE_REACH {
            return at;
        }
        let half = Fixed::from_raw(self.length().raw() >> 1);
        let mut at = at;
        while self.distance(at) < half {
            let Some(next) = self.step_on(at) else {
                break;
            };
            at = next;
        }
        at
    }

    /// A place moved back before the line, as the game moves a racer's when it crosses the line
    /// backwards: within [`LINE_REACH`] after it, stepped back point by point until before half the
    /// lap. Elsewhere unchanged.
    #[must_use]
    pub fn before_the_line(&self, at: GraphPosition) -> GraphPosition {
        if self.length() - self.distance(at) >= LINE_REACH {
            return at;
        }
        let half = Fixed::from_raw(self.length().raw() >> 1);
        let mut at = at;
        while self.distance(at) > half {
            let Some(back) = self.step_back_one(at) else {
                break;
            };
            at = back;
        }
        at
    }

    /// A position's point.
    #[must_use]
    pub(crate) fn point(&self, at: GraphPosition) -> FixedVec3 {
        let points = self.arc_points(at.arc);
        points[at.index.min(points.len() - 1)]
    }

    /// Whether an arc leaves a fork: its node has more arcs leaving, or neighbours.
    pub(crate) fn leaves_fork(&self, arc: usize) -> bool {
        let node = &self.source.nodes[self.arcs[arc].parent];
        node.outgoing.len() > 1 || node.neighbour.is_some()
    }

    /// The point after a position's. At an arc's end: the next arc's first point; where several
    /// leave, the node they leave (the game sums their first points, then drops the sum).
    pub(crate) fn next_point(&self, at: GraphPosition) -> FixedVec3 {
        let points = self.arc_points(at.arc);
        if at.index + 1 < points.len() {
            return points[at.index + 1];
        }
        let child = self.arcs[at.arc].child;
        match self.outgoing(child) {
            [] => FixedVec3::ZERO,
            &[next] => self.arc_points(next)[0],
            _ => self.source.nodes[child].position,
        }
    }

    /// The point before a position's. At an arc's start: the mean of the entering arcs' last
    /// points.
    pub(crate) fn previous_point(&self, at: GraphPosition) -> FixedVec3 {
        if at.index > 0 {
            return self.arc_points(at.arc)[at.index - 1];
        }
        let entering = self.incoming(self.arcs[at.arc].parent);
        let mut sum = FixedVec3::ZERO;
        for &arc in entering {
            sum += *self.arc_points(arc).last().unwrap_or(&FixedVec3::ZERO);
        }
        let count = i32::try_from(entering.len()).unwrap_or(1).max(1);
        FixedVec3::from_raw(
            sum.x.raw() / count,
            sum.y.raw() / count,
            sum.z.raw() / count,
        )
    }

    /// One step forward of a racer's check: on along the arc while the next point is closer (3-D
    /// Manhattan). At its end, onto the last arc leaving whose first point is closer, or which the
    /// car is past. Kept only when the lap distance falls: the step never crosses the line.
    #[must_use]
    pub(crate) fn step_forward(&self, at: GraphPosition, centre: FixedVec3) -> GraphPosition {
        let points = self.arc_points(at.arc);
        let last = points.len() - 1;
        let next = if at.index < last {
            let mut index = at.index;
            while index < last
                && manhattan(centre, points[index + 1]) < manhattan(centre, points[index])
            {
                index += 1;
            }
            (index != at.index).then_some(GraphPosition { arc: at.arc, index })
        } else {
            let here = manhattan(centre, points[at.index]);
            let mut chosen = None;
            for &arc in self.outgoing(self.arcs[at.arc].child) {
                let first = GraphPosition { arc, index: 0 };
                let point = self.point(first);
                let along = self.next_point(first) - point;
                if manhattan(centre, point) < here || (centre - point).dot(along) >= Fixed::ZERO {
                    chosen = Some(first);
                }
            }
            chosen
        };
        next.filter(|&n| self.distance(n) < self.distance(at))
            .unwrap_or(at)
    }

    /// One step back, the mirror of [`Self::step_forward`]: back while the previous point is
    /// closer; at an arc's start onto the last entering arc whose last point is closer, or which
    /// the car is behind. Kept only when the lap distance grows.
    #[must_use]
    pub(crate) fn step_back(&self, at: GraphPosition, centre: FixedVec3) -> GraphPosition {
        let points = self.arc_points(at.arc);
        let previous = if at.index > 0 {
            let mut index = at.index;
            while index > 0
                && manhattan(centre, points[index - 1]) < manhattan(centre, points[index])
            {
                index -= 1;
            }
            (index != at.index).then_some(GraphPosition { arc: at.arc, index })
        } else {
            let here = manhattan(centre, points[0]);
            let mut chosen = None;
            for &arc in self.incoming(self.arcs[at.arc].parent) {
                let end = GraphPosition {
                    arc,
                    index: self.arc_points(arc).len() - 1,
                };
                let point = self.point(end);
                let along = point - self.previous_point(end);
                if manhattan(centre, point) < here || (centre - point).dot(along) <= Fixed::ZERO {
                    chosen = Some(end);
                }
            }
            chosen
        };
        previous
            .filter(|&p| self.distance(p) > self.distance(at))
            .unwrap_or(at)
    }

    /// A slide along the line, forward, then back: where the line turns back towards the car within
    /// reach, as at a hairpin, onto the first point there under half `reach` (`|dx| + |dy| +
    /// 2·|dz|`, the car's from its point). Each fork's branches are walked in turn.
    #[must_use]
    pub(crate) fn slide(
        &self,
        at: GraphPosition,
        centre: FixedVec3,
        reach: Fixed,
    ) -> Option<GraphPosition> {
        self.slide_walk(at, centre, reach, Walk::On)
            .or_else(|| self.slide_walk(at, centre, reach, Walk::Back))
    }

    fn slide_walk(
        &self,
        at: GraphPosition,
        centre: FixedVec3,
        reach: Fixed,
        walk: Walk,
    ) -> Option<GraphPosition> {
        let origin = self.point(at);
        let along = match walk {
            Walk::On => origin - self.previous_point(at),
            Walk::Back => self.next_point(at) - origin,
        };
        let half = reach.sar(1);
        let mut branches = 1;
        let mut branch = 0;
        while branch < branches {
            let mut walked = at;
            let mut points = 0;
            loop {
                points += 1;
                let stepped = self.slide_step(&mut walked, walk, branch, &mut branches);
                let point = self.point(walked);
                let d = point - centre;
                let flat = d.x.abs() + d.y.abs();
                let ahead = match walk {
                    Walk::On => point - origin,
                    Walk::Back => origin - point,
                };
                let turned = ahead.x * along.x + ahead.y * along.y <= Fixed::ZERO;
                if !turned && flat < SLIDE_REACH && stepped && points < SLIDE_POINTS {
                    continue;
                }
                if turned && flat + d.z.abs().shl(1) < half {
                    return Some(walked);
                }
                break;
            }
            branch += 1;
        }
        None
    }

    /// A slide's step: on (back) point by point until the lap distance changed by
    /// [`SLIDE_STEP`], or [`SLIDE_POINTS`] passed. At a fork onto `branch`, its first met fork
    /// setting how many branches there are. `false` at the line's end or across the line, where
    /// it steps back once.
    fn slide_step(
        &self,
        at: &mut GraphPosition,
        walk: Walk,
        branch: usize,
        branches: &mut usize,
    ) -> bool {
        let start = self.distance(*at);
        let mut points = 0;
        loop {
            points += 1;
            let fork = match walk {
                Walk::On if at.index + 1 == self.arc_points(at.arc).len() => {
                    self.outgoing(self.arcs[at.arc].child)
                }
                Walk::Back if at.index == 0 => self.incoming(self.arcs[at.arc].parent),
                _ => &[],
            };
            if fork.len() > 1 {
                if *branches == 1 {
                    *branches = fork.len();
                }
                let arc = *fork.get(branch).unwrap_or(&fork[0]);
                let index = match walk {
                    Walk::On => 0,
                    Walk::Back => self.arc_points(arc).len() - 1,
                };
                *at = GraphPosition { arc, index };
            } else {
                let next = match walk {
                    Walk::On => self.step_on(*at),
                    Walk::Back => self.step_back_one(*at),
                };
                let Some(next) = next else {
                    return false;
                };
                *at = next;
            }
            let gained = match walk {
                Walk::On => start - self.distance(*at),
                Walk::Back => self.distance(*at) - start,
            };
            if gained <= Fixed::ZERO {
                let undone = match walk {
                    Walk::On => self.step_back_one(*at),
                    Walk::Back => self.step_on(*at),
                };
                *at = undone.unwrap_or(*at);
                return false;
            }
            if gained >= SLIDE_STEP || points >= SLIDE_POINTS {
                return true;
            }
        }
    }

    /// The point before: on the arc, or the first arc entering its start at its last point.
    fn step_back_one(&self, at: GraphPosition) -> Option<GraphPosition> {
        if at.index > 0 {
            return Some(GraphPosition {
                arc: at.arc,
                index: at.index - 1,
            });
        }
        let &arc = self.incoming(self.arcs[at.arc].parent).first()?;
        Some(GraphPosition {
            arc,
            index: self.arc_points(arc).len() - 1,
        })
    }

    /// The next point: on the arc, or the first arc leaving its end at its first point.
    fn step_on(&self, at: GraphPosition) -> Option<GraphPosition> {
        if at.index + 1 < self.arc_points(at.arc).len() {
            return Some(GraphPosition {
                arc: at.arc,
                index: at.index + 1,
            });
        }
        let &arc = self.outgoing(self.arcs[at.arc].child).first()?;
        Some(GraphPosition { arc, index: 0 })
    }

    /// An arc's reference points that have a lap distance.
    pub(crate) fn arc_points(&self, arc: usize) -> &[FixedVec3] {
        let arc = &self.arcs[arc];
        &arc.points[..arc.distances.len().min(arc.points.len())]
    }

    /// The node an arc leaves.
    pub(crate) fn arc_parent(&self, arc: usize) -> usize {
        self.arcs[arc].parent
    }

    /// An arc's driving lines: trail indices in its parent's section.
    pub(crate) fn arc_trails(&self, arc: usize) -> &[i32] {
        &self.source.arcs[arc].trails
    }

    /// A node's lap distance.
    pub(crate) fn node_distance(&self, node: usize) -> Fixed {
        self.source
            .nodes
            .get(node)
            .map_or(Fixed::ZERO, |n| n.distance)
    }

    /// The arcs entering a node.
    pub(crate) fn incoming(&self, node: usize) -> &[usize] {
        self.source
            .nodes
            .get(node)
            .map_or(&[][..], |n| &n.incoming[..])
    }

    /// The neighbour records of a node's chain, as indices.
    pub(crate) fn neighbour_chain(&self, node: usize) -> Vec<usize> {
        let mut chain = Vec::new();
        let mut at = self.source.nodes.get(node).and_then(|n| n.neighbour);
        while let Some(index) = at.filter(|&i| i < self.source.neighbours.len()) {
            if chain.contains(&index) {
                break;
            }
            chain.push(index);
            at = self.source.neighbours[index].next;
        }
        chain
    }

    /// A neighbour record's first and last node.
    pub(crate) fn neighbour_ends(&self, index: usize) -> (usize, Option<usize>) {
        let n = &self.source.neighbours[index];
        (n.node, n.exclude)
    }

    /// The arcs leaving a node.
    pub(crate) fn outgoing(&self, node: usize) -> &[usize] {
        self.source
            .nodes
            .get(node)
            .map_or(&[][..], |n| &n.outgoing[..])
    }

    /// The segment that ends at an arc's point `index`. At the arc's first point: the last segment
    /// of the first arc entering it, `None` when none does.
    pub(crate) fn segment_before(&self, arc: usize, index: usize) -> Option<FixedVec3> {
        let points = self.arc_points(arc);
        if index == 0 {
            let &entering = self.incoming(self.arcs[arc].parent).first()?;
            let before = self.arc_points(entering);
            return segment(before, before.len().checked_sub(1)?);
        }
        segment(points, index)
    }

    /// The segment that starts at an arc's point `index`. At the arc's last point: the first
    /// segment of the first arc leaving its end, `None` when none does.
    pub(crate) fn segment_after(&self, arc: usize, index: usize) -> Option<FixedVec3> {
        let points = self.arc_points(arc);
        if index + 1 >= points.len() {
            let &leaving = self.outgoing(self.arcs[arc].child).first()?;
            return segment(self.arc_points(leaving), 1);
        }
        segment(points, index + 1)
    }

    /// Whether a car has moved far enough to look at its position again.
    #[must_use]
    pub(crate) fn due(last: FixedVec3, now: FixedVec3) -> bool {
        (now - last).length() > CHECK_DISTANCE
    }
}

/// The segment from point `end − 1` to point `end`.
fn segment(points: &[FixedVec3], end: usize) -> Option<FixedVec3> {
    Some(*points.get(end)? - *points.get(end.checked_sub(1)?)?)
}
