// SPDX-License-Identifier: GPL-3.0-or-later
//! The setup menu's star: one point per value, each a centre triangle and a spike that grow with
//! it. The full star is first wiped in the panel's dark red, then the values' star is filled in
//! green, both on every other row.
//!
//! ```text
//!            speed
//!              /\
//!   accel ____/  \____ handling
//!         \   centre  /
//!          \  /\  /\ /
//!   brakes /_/  \/  \_\ grip
//! ```

use open_pod_formats::car::CarSettings;

use open_pod_frame::Span;

/// The graph panel's corner on the screen.
const ORIGIN: (i32, i32) = (0x10B, 0x43);
/// `0x140101`: the panel's dark red.
const WIPE: [u8; 3] = [0x14, 0x01, 0x01];
/// `0x118821`.
const GREEN: [u8; 3] = [0x11, 0x88, 0x21];
const FULL: i32 = 100;

type Point = (i32, i32);
type Triangle = [Point; 3];

/// The full star: five centre triangles, then five spikes.
const WIPED: [Triangle; 10] = [
    [(0xA5, 0x6B), (0x8F, 0x55), (0xBB, 0x55)],
    [(0xAE, 0x72), (0xBD, 0x58), (0xCA, 0x82)],
    [(0xAB, 0x80), (0xCA, 0x85), (0xA6, 0x9F)],
    [(0xA0, 0x80), (0xA3, 0x9F), (0x80, 0x85)],
    [(0x9C, 0x72), (0x8D, 0x58), (0x80, 0x82)],
    [(0xA5, 0x09), (0x8F, 0x55), (0xBB, 0x55)],
    [(0x10B, 0x58), (0xBD, 0x58), (0xCA, 0x82)],
    [(0xE4, 0xCE), (0xCA, 0x85), (0xA6, 0x9F)],
    [(0x64, 0xCD), (0xA3, 0x9F), (0x80, 0x85)],
    [(0x3F, 0x58), (0x8D, 0x58), (0x80, 0x82)],
];

/// A value's point: its centre, the offsets of its base corners and of its tip at 100.
struct Point5 {
    centre: Point,
    base: [Point; 2],
    tip: Point,
}

/// Speed, handling, grip, brakes, accelerate: the game's order.
const POINTS: [Point5; 5] = [
    Point5 {
        centre: (0xA5, 0x6B),
        base: [(-0x16, -0x16), (0x16, -0x16)],
        tip: (0, -0x62),
    },
    Point5 {
        centre: (0xAE, 0x72),
        base: [(0xF, -0x1A), (0x1C, 0x10)],
        tip: (0x5D, -0x1A),
    },
    Point5 {
        centre: (0xAB, 0x80),
        base: [(0x1F, 5), (-5, 0x1F)],
        tip: (0x39, 0x4E),
    },
    Point5 {
        centre: (0xA0, 0x80),
        base: [(3, 0x1F), (-0x20, 5)],
        tip: (-0x3C, 0x4D),
    },
    Point5 {
        centre: (0x9C, 0x72),
        base: [(-0xF, -0x1A), (-0x1C, 0x10)],
        tip: (-0x5D, -0x1A),
    },
];

/// The rows of the graph for a setup.
pub(crate) fn spans(settings: &CarSettings) -> Vec<Span> {
    let values = [
        settings.speed,
        settings.handling,
        settings.grip,
        settings.brakes,
        settings.accelerate,
    ]
    .map(|v| v.min(FULL));
    let scaled = |centre: Point, offset: Point, value: i32| {
        (
            centre.0 + offset.0 * value / FULL,
            centre.1 + offset.1 * value / FULL,
        )
    };

    let mut spans = Vec::new();
    for triangle in WIPED {
        fill(&mut spans, triangle, WIPE);
    }
    let grown: Vec<(Triangle, Triangle)> = POINTS
        .iter()
        .zip(values)
        .map(|(point, value)| {
            let base = point.base.map(|offset| scaled(point.centre, offset, value));
            let tip = scaled(point.centre, point.tip, value);
            ([point.centre, base[0], base[1]], [tip, base[0], base[1]])
        })
        .collect();
    for (centre, _) in &grown {
        fill(&mut spans, *centre, GREEN);
    }
    for (_, spike) in &grown {
        fill(&mut spans, *spike, GREEN);
    }
    spans
}

/// Fills a triangle's odd rows *(the row ends are rounded as the edges' integer steps; the
/// game's exact walk is not reproduced)*.
fn fill(spans: &mut Vec<Span>, triangle: Triangle, color: [u8; 3]) {
    let corners = triangle.map(|(x, y)| (x + ORIGIN.0, y + ORIGIN.1));
    let top = corners.iter().map(|c| c.1).min().unwrap_or(0);
    let bottom = corners.iter().map(|c| c.1).max().unwrap_or(0);
    let edges = [
        (corners[0], corners[1]),
        (corners[1], corners[2]),
        (corners[2], corners[0]),
    ];
    for y in top..=bottom {
        if y & 1 == 0 {
            continue;
        }
        let crossings = edges.iter().filter_map(|&((x0, y0), (x1, y1))| {
            let (low, high) = (y0.min(y1), y0.max(y1));
            (low != high && low <= y && y <= high).then(|| x0 + (x1 - x0) * (y - y0) / (y1 - y0))
        });
        let (left, right) = crossings.fold((i32::MAX, i32::MIN), |(l, r), x| (l.min(x), r.max(x)));
        if left <= right {
            spans.push(Span {
                y,
                left,
                right,
                color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn green_rows(settings: &CarSettings) -> Vec<Span> {
        spans(settings)
            .into_iter()
            .filter(|s| s.color == GREEN)
            .collect()
    }

    #[test]
    fn rows_are_odd_and_in_the_panel() {
        let full = CarSettings {
            accelerate: 100,
            brakes: 100,
            grip: 100,
            handling: 100,
            speed: 100,
        };
        let rows = spans(&full);
        assert!(rows.iter().all(|s| s.y % 2 == 1));
        // The panel: 267,67 to 578,279.
        assert!(rows.iter().all(|s| (267..=578).contains(&s.left)
            && (267..=578).contains(&s.right)
            && (67..=279).contains(&s.y)));
    }

    #[test]
    fn the_speed_spike_reaches_the_top_at_100() {
        let mut settings = CarSettings {
            accelerate: 0,
            brakes: 0,
            grip: 0,
            handling: 0,
            speed: 100,
        };
        let top = |s: &CarSettings| green_rows(s).iter().map(|r| r.y).min();
        // Only odd rows are filled: the tip's row 76 is even.
        assert_eq!(top(&settings), Some((ORIGIN.1 + 0x09) | 1));
        settings.speed = 50;
        assert_eq!(top(&settings), Some(ORIGIN.1 + 0x6B - 0x31));
    }
}
