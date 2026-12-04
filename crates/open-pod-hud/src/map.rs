// SPDX-License-Identifier: GPL-3.0-or-later
//! The track map (`circuit`): the track graph as coloured lines in a quarter of the screen, at the
//! bottom left.
//!
//! ```text
//!   arcs  ── segments between points ≥ 20 units of lap distance apart, then to the arc's end
//!   sectors ── a line across each (`mapFrom` → `mapTo` of the sector table)
//!   racers  ── their rank, while markers are on
//! ```
//!
//! When it first shows, the map spins once about its horizontal axis.

use open_pod_formats::track::{DrivingLines, TrackGraph};
use open_pod_math::{Fixed, FixedVec3, cos, sin};

use crate::hud::{LAYOUT_HEIGHT, LAYOUT_WIDTH};
use crate::state::OtherRacer;

/// Lap distance between the points drawn.
const STEP: Fixed = Fixed::from_int(20);
/// The map's left edge.
const LEFT: i32 = 15;
/// The spin: π/2 per second up to 2π.
const SPIN_RATE: Fixed = Fixed::from_raw(0x1_9220);
const FULL_TURN: Fixed = Fixed::from_raw(0x6_487F);
/// Brightness: falls by `1000 · gap / lap length`, down to this.
const DIMMEST: i32 = 0x50;
const BRIGHTEST: i32 = 0xFF;
/// The falloff without a lap length.
const DEFAULT_FALLOFF: i32 = 0x36B0;
const FALLOFF: i64 = 1000 << 32;
/// During the spin: brightness from the height on screen.
const SPIN_BRIGHTNESS: i32 = 0x9B;
const SPIN_FALLOFF: i64 = 0x64_0000;
/// Lines while markers are on.
const MARKED: [u8; 3] = [0xDC, 0, 0];
/// Racer markers sit this far off the car.
const MARKER_SHIFT: i32 = 7;

/// A line on the 640×480 layout, its colour as Glide's constant colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineDraw {
    /// One end.
    pub from: (i32, i32),
    /// The other.
    pub to: (i32, i32),
    /// Red, green, blue.
    pub color: [u8; 3],
}

/// An arc of the graph: its reference points and their lap distances.
#[derive(Clone, Debug)]
struct MapArc {
    parent: usize,
    child: usize,
    points: Vec<FixedVec3>,
    distances: Vec<Fixed>,
}

/// Where the map is on screen: `x = offset + scale · X`, `y = offset − scale · Y`.
#[derive(Clone, Copy, Debug, Default)]
struct Projection {
    scale: Fixed,
    x_scale: Fixed,
    y_scale: Fixed,
    x_offset: i32,
    y_offset: i32,
    /// The middle of the y range, for the spin.
    y_middle: Fixed,
    y_min: Fixed,
}

/// What the map needs of the player's race this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapPlayer {
    /// Its car's position.
    pub position: FixedVec3,
    /// Lap distance at its graph position: counts down to the line.
    pub lap_distance: Fixed,
    /// 0 before the line.
    pub lap: u8,
    /// 1 up.
    pub rank: u8,
}

/// The track map of a race.
#[derive(Clone, Debug)]
pub struct TrackMap {
    arcs: Vec<MapArc>,
    nodes: Vec<(FixedVec3, Fixed)>,
    sectors: Vec<[FixedVec3; 2]>,
    length: Fixed,
    projection: Projection,
    /// The spin's angle while it runs.
    spin: Option<Fixed>,
    /// Racer markers on.
    pub(crate) markers: bool,
}

impl TrackMap {
    /// The map of a track's graph at one difficulty, with the sector table's map lines.
    #[must_use]
    pub fn new(graph: &TrackGraph, lines: &DrivingLines, sectors: &[[FixedVec3; 2]]) -> Self {
        let arcs = graph
            .arcs
            .iter()
            .map(|arc| {
                let trail = arc
                    .trails
                    .get(arc.reference)
                    .and_then(|&t| usize::try_from(t).ok())
                    .and_then(|t| lines.sections.get(arc.parent)?.get(t));
                MapArc {
                    parent: arc.parent,
                    child: arc.child,
                    points: trail.map(|t| lines.points(t).to_vec()).unwrap_or_default(),
                    distances: arc.distances.clone(),
                }
            })
            .collect();
        let nodes = graph
            .nodes
            .iter()
            .map(|n| (n.position, n.distance))
            .collect();
        let mut map = Self {
            arcs,
            nodes,
            sectors: sectors.to_vec(),
            length: graph.length,
            projection: Projection::default(),
            spin: Some(Fixed::ZERO),
            markers: false,
        };
        map.build();
        map
    }

    /// Sets the spin's angle, as if it had run that far.
    pub fn spin_to(&mut self, angle: Fixed) {
        self.spin = Some(angle);
    }

    /// The bounds and the scale: a quarter of the screen each way, the smaller. Bounds start at
    /// `0x7FFFFFFF` for the minimum and at 0 for the maximum, as the game's.
    fn build(&mut self) {
        let mut min = [Fixed::from_raw(i32::MAX); 2];
        let mut max = [Fixed::ZERO; 2];
        let mut take = |p: FixedVec3| {
            min = [min[0].min(p.x), min[1].min(p.y)];
            max = [max[0].max(p.x), max[1].max(p.y)];
        };
        for arc in &self.arcs {
            // All but the last point.
            let n = arc.distances.len().saturating_sub(1).min(arc.points.len());
            arc.points[..n].iter().copied().for_each(&mut take);
        }
        self.nodes.iter().for_each(|&(p, _)| take(p));

        let fit = |room: i32, range: Fixed| {
            if range.raw() == 0 {
                Fixed::ONE
            } else {
                Fixed::from_raw(((i64::from(room) << 32) / i64::from(range.raw())) as i32)
            }
        };
        let scale =
            fit(LAYOUT_WIDTH / 4, max[0] - min[0]).min(fit(LAYOUT_HEIGHT / 4, max[1] - min[1]));
        self.projection = Projection {
            scale,
            x_scale: scale,
            y_scale: scale,
            x_offset: LEFT - apply(scale, min[0]),
            y_offset: LAYOUT_HEIGHT / 2 + LAYOUT_HEIGHT / 4 + apply(scale, min[1]),
            y_middle: Fixed::from_raw(
                ((i64::from(min[1].raw()) + i64::from(max[1].raw())) >> 1) as i32,
            ),
            y_min: min[1],
        };
    }

    fn at(&self, p: FixedVec3) -> (i32, i32) {
        let q = &self.projection;
        (
            q.x_offset + apply(q.x_scale, p.x),
            q.y_offset - apply(q.y_scale, p.y),
        )
    }

    /// The lines of a frame, `dt` after the last, and where the racers' ranks go.
    pub(crate) fn draw(
        &mut self,
        player: &MapPlayer,
        others: &[OtherRacer],
        dt: Fixed,
    ) -> (Vec<LineDraw>, Vec<(i32, i32, u8)>) {
        let falloff = self.tilt();
        let mut lines = Vec::new();
        for arc in &self.arcs {
            let Some(&first) = arc.distances.first() else {
                continue;
            };
            let mut last = first;
            let mut from = self.at(self.nodes[arc.parent].0);
            let n = arc.distances.len().saturating_sub(1).min(arc.points.len());
            for k in 0..n {
                let distance = arc.distances[k];
                if (distance - last).abs() < STEP {
                    continue;
                }
                last = distance;
                let to = self.at(arc.points[k]);
                lines.push(self.segment(from, to, distance, falloff, player));
                from = to;
            }
            let (end, distance) = self.nodes[arc.child];
            lines.push(self.segment(from, self.at(end), distance, falloff, player));
        }
        // The sector lines' colour, *taken as white*.
        for [a, b] in &self.sectors {
            lines.push(LineDraw {
                from: self.at(*a),
                to: self.at(*b),
                color: [0xFF; 3],
            });
        }
        let marks = if self.markers {
            std::iter::once((player.position, player.rank))
                .chain(others.iter().map(|o| (o.position, o.rank)))
                .map(|(position, rank)| {
                    let (x, y) = self.at(position);
                    (x - MARKER_SHIFT, y + MARKER_SHIFT, b'0' + rank)
                })
                .collect()
        } else {
            Vec::new()
        };
        self.advance_spin(dt);
        (lines, marks)
    }

    /// During the spin: the y scale turns with the angle about the map's middle, and the
    /// lines' brightness follows their height. Gives the brightness falloff.
    fn tilt(&mut self) -> i64 {
        let Some(angle) = self.spin else {
            return if self.length.raw() > 0 {
                FALLOFF / i64::from(self.length.raw())
            } else {
                i64::from(DEFAULT_FALLOFF)
            };
        };
        let (sin, cos) = (sin(angle), cos(angle));
        let q = &mut self.projection;
        q.y_scale = q.scale * cos;
        let middle = (LAYOUT_HEIGHT / 2 + LAYOUT_HEIGHT / 4 + LAYOUT_HEIGHT / 2) / 2;
        q.y_offset = middle + apply(q.y_scale, q.y_middle);
        let lowest = q.y_offset - apply(q.y_scale, q.y_min);
        let room = (((middle - lowest).abs()) << 16).max(Fixed::ONE.raw());
        let falloff = (i64::from(sin.raw()) * SPIN_FALLOFF) / i64::from(room);
        falloff * i64::from(cos.raw().signum())
    }

    fn advance_spin(&mut self, dt: Fixed) {
        let Some(angle) = self.spin else { return };
        let angle = angle + SPIN_RATE * dt;
        if angle < FULL_TURN {
            self.spin = Some(angle);
            return;
        }
        // Over: the map stays centred about its middle.
        self.spin = None;
        let q = &mut self.projection;
        q.y_scale = q.scale;
        let middle = (LAYOUT_HEIGHT / 2 + LAYOUT_HEIGHT / 4 + LAYOUT_HEIGHT / 2) / 2;
        q.y_offset = middle + apply(q.scale, q.y_middle);
    }

    /// A segment's colour: green where the player has passed, red ahead.
    fn segment(
        &self,
        from: (i32, i32),
        to: (i32, i32),
        distance: Fixed,
        falloff: i64,
        player: &MapPlayer,
    ) -> LineDraw {
        let brightness = if self.spin.is_some() {
            let middle = (LAYOUT_HEIGHT / 2 + LAYOUT_HEIGHT / 4 + LAYOUT_HEIGHT / 2) / 2;
            // `sar`: the floor of the middle.
            let height = i64::from((middle - from.1.midpoint(to.1)) << 16);
            (SPIN_BRIGHTNESS + ((height * falloff) >> 32) as i32).clamp(0, BRIGHTEST)
        } else if self.markers {
            return LineDraw {
                from,
                to,
                color: MARKED,
            };
        } else {
            let (d, p, l) = (distance.raw(), player.lap_distance.raw(), self.length.raw());
            let gap = (d - p).abs();
            let behind = d + l - p;
            let ahead = p + l - d;
            let nearest = if gap < behind {
                gap.min(ahead)
            } else {
                ahead.min(behind)
            };
            let dim = ((i64::from(nearest) * falloff) >> 32) as i32;
            (BRIGHTEST - dim).clamp(DIMMEST, BRIGHTEST)
        } as u8;
        let passed = player.lap > 0 && distance > player.lap_distance;
        let color = if passed {
            [0, brightness, 0]
        } else {
            [brightness, 0, 0]
        };
        LineDraw { from, to, color }
    }
}

/// `((scale · v) >> 16) >> 16`, as the game's `imul`/`shrd`/`sar`.
fn apply(scale: Fixed, v: Fixed) -> i32 {
    (scale * v).to_int()
}
