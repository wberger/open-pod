// SPDX-License-Identifier: GPL-3.0-or-later
//! The debug elements after `BONZAI`: the version for a while, the frame-time text and graph.
//! The game's show its renderer's profiler; these show the port's frame time instead.

use open_pod_formats::hud::ElementClass;
use open_pod_math::Fixed;

use super::{Hud, TextDraw, draw, latin1, tag};
use crate::map::LineDraw;

/// The version text shows for 4 s after its key.
pub(super) const VERSION_TIME: Fixed = Fixed::from_raw(0x4_0000);

/// Frame times the debug graph keeps, and its bars' place and scale: a stand-in for the
/// 3dfx profiler's graph.
const GRAPH_FRAMES: usize = 120;

const GRAPH_BASE: (i32, i32) = (2, 290);

const GRAPH_PIXELS_PER_MS: i64 = 2;

const GRAPH_TALLEST: i32 = 80;

const GRAPH_COLOR: [u8; 3] = [0, 0xFF, 0];

const MS_PER_SECOND: i64 = 1000;

/// What the frame-time text shows: it counts 0, 1, 2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum FrameText {
    /// Nothing.
    #[default]
    Off,
    /// Frames per second.
    Rate,
    /// Milliseconds per frame.
    Time,
}

impl FrameText {
    /// The next on the key: off, rate, time, off.
    pub(super) const fn next(self) -> Self {
        match self {
            Self::Off => Self::Rate,
            Self::Rate => Self::Time,
            Self::Time => Self::Off,
        }
    }
}

impl Hud {
    /// The version for its 4 s, and the frame-time text and graph. The game's show its renderer's
    /// profiler; these show the port's frame time instead.
    pub(super) fn debug(&mut self, dt: Fixed, out: &mut Vec<TextDraw>, lines: &mut Vec<LineDraw>) {
        let class = |c: ElementClass| self.elements.iter().find(|e| e.class == c);
        if self.version_left > Fixed::ZERO {
            self.version_left = (self.version_left - dt).max(Fixed::ZERO);
            if let Some(e) = class(ElementClass::Version)
                && let Some(font) = e.font
            {
                out.push(draw(font, e.x, e.y, latin1(&self.texts.version), e.size));
            }
        }

        self.frame_times.push_back(dt);
        if self.frame_times.len() > GRAPH_FRAMES {
            self.frame_times.pop_front();
        }
        let micros = |t: Fixed| (i64::from(t.raw()) * MS_PER_SECOND * MS_PER_SECOND) >> 16;
        if let Some(e) = class(ElementClass::FrameTimeText)
            && let Some(font) = e.font
            && let Some(&(dx, dy)) = e.parameters.points(tag::OFFSETS).first()
        {
            let frame = micros(dt).max(1);
            let shown = match self.frame_text {
                FrameText::Off => None,
                FrameText::Rate => Some(format!(
                    "Frames = {}",
                    MS_PER_SECOND * MS_PER_SECOND / frame
                )),
                FrameText::Time => Some(format!(
                    "{}.{:03} ms",
                    frame / MS_PER_SECOND,
                    frame % MS_PER_SECOND
                )),
            };
            if let Some(shown) = shown {
                out.push(draw(font, e.x + dx, e.y + dy, shown.into_bytes(), e.size));
            }
        }
        if self.frame_graph {
            let (x0, y0) = GRAPH_BASE;
            for (k, &t) in self.frame_times.iter().enumerate() {
                let height = (micros(t) * GRAPH_PIXELS_PER_MS / MS_PER_SECOND) as i32;
                let x = x0 + k as i32;
                lines.push(LineDraw {
                    from: (x, y0),
                    to: (x, y0 - height.min(GRAPH_TALLEST)),
                    color: GRAPH_COLOR,
                });
            }
        }
    }
}
