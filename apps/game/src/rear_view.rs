// SPDX-License-Identifier: GPL-3.0-or-later
//! `RETRO`'s rear-view mirror: a box at the top of the screen that opens, shows the road behind
//! from the bonnet, and closes again.
//!
//! ```text
//!   640×480 screen            ┌───────────── w + 2b ─────────────┐
//!                             │ b  ┌──────── w ────────┐         │  centre y 65
//!   x = (640 − w) / 2         │    │  the view behind  │ h       │
//!   y = 65 − h / 2            │    └───────────────────┘         │
//!                             └──────────────────────────────────┘
//!   opening: w 20 → 300 at 300/s, h 20 → 100 at 100/s, b 0 → 5 a frame
//! ```

use open_pod_render::Viewport;

/// The original's screen, which the box is laid out on.
const SCREEN: (f32, f32) = (640.0, 480.0);
/// The box's centre line (`0x41`).
const CENTRE_Y: f32 = 65.0;
/// Closed and open sizes, and how fast they change per second.
const SMALL: f32 = 20.0;
const WIDE: f32 = 300.0;
const TALL: f32 = 100.0;
/// The black frame's thickest, a pixel a frame.
const FRAME: i32 = 5;

/// Where the mirror is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    #[default]
    Closed,
    /// Growing (1).
    Opening,
    /// At its full size (4).
    Open,
    /// Shrinking (2).
    Closing,
}

/// The mirror: its phase and size in the original's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RearView {
    pub(crate) phase: Phase,
    width: f32,
    height: f32,
    frame: i32,
}

impl Default for RearView {
    /// Closed and small (at a race's start).
    fn default() -> Self {
        Self {
            phase: Phase::Closed,
            width: SMALL,
            height: SMALL,
            frame: 0,
        }
    }
}

/// The box on the screen: its black frame, and the view inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mirror {
    pub(crate) frame: Viewport,
    pub(crate) view: Viewport,
}

impl RearView {
    /// `RETRO` typed: a closed mirror opens, an open one closes, one on its way shuts at once.
    pub(crate) fn toggle(&mut self) {
        self.phase = match self.phase {
            Phase::Closed => Phase::Opening,
            Phase::Opening | Phase::Closing => Phase::Closed,
            Phase::Open => Phase::Closing,
        };
    }

    /// A frame of `seconds`: the size grows or shrinks; at its end the phase moves on.
    pub(crate) fn step(&mut self, seconds: f32) {
        match self.phase {
            Phase::Opening => {
                self.width = (self.width + WIDE * seconds).min(WIDE);
                self.height = (self.height + TALL * seconds).min(TALL);
                self.frame = (self.frame + 1).min(FRAME);
                if (self.width, self.height, self.frame) == (WIDE, TALL, FRAME) {
                    self.phase = Phase::Open;
                }
            }
            Phase::Closing => {
                self.width = (self.width - WIDE * seconds).max(SMALL);
                self.height = (self.height - TALL * seconds).max(SMALL);
                self.frame = (self.frame - 1).max(0);
                if (self.width, self.height, self.frame) == (SMALL, SMALL, 0) {
                    self.phase = Phase::Closed;
                }
            }
            Phase::Closed | Phase::Open => {}
        }
    }

    /// The box on a screen of `(width, height)`, laid out on the original's 640×480 scaled by the
    /// height about the middle; `None` while closed.
    pub(crate) fn mirror(&self, (width, height): (i32, i32)) -> Option<Mirror> {
        if self.phase == Phase::Closed {
            return None;
        }
        let scale = height as f32 / SCREEN.1;
        let middle = width as f32 / 2.0;
        let x = (SCREEN.0 - self.width) / 2.0;
        let y = CENTRE_Y - self.height / 2.0;
        let frame = self.frame as f32;
        let place = |x: f32, y: f32, w: f32, h: f32| Viewport {
            x: (middle + (x - SCREEN.0 / 2.0) * scale).round() as i32,
            y: (y * scale).round() as i32,
            width: (w * scale).round() as i32,
            height: (h * scale).round() as i32,
        };
        Some(Mirror {
            frame: place(x, y, self.width + 2.0 * frame, self.height + 2.0 * frame),
            view: place(x + frame, y + frame, self.width, self.height),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME_60: f32 = 1.0 / 60.0;

    /// Opening takes as long as its slowest part: the width, 280 at 300/s.
    #[test]
    fn it_opens_in_under_a_second_and_closes_back() {
        let mut rear = RearView::default();
        rear.toggle();
        let frames = (1..120)
            .find(|_| {
                rear.step(FRAME_60);
                rear.phase == Phase::Open
            })
            .expect("open");
        // 56 at 5 a frame, give or take the rounding.
        assert!((56..=57).contains(&frames), "{frames}");

        rear.toggle();
        assert_eq!(rear.phase, Phase::Closing);
        (0..120).for_each(|_| rear.step(FRAME_60));
        assert_eq!(rear, RearView::default());
    }

    /// Typed again on its way, it shuts at once.
    #[test]
    fn typed_while_moving_it_shuts() {
        let mut rear = RearView::default();
        rear.toggle();
        rear.step(FRAME_60);
        rear.toggle();
        assert_eq!(rear.phase, Phase::Closed);
        assert_eq!(rear.mirror((640, 480)), None);
    }

    /// Open on the original's screen: the view 300×100 at (170 + 5, 15 + 5), the frame 5
    /// wider each side but its left; scaled by the height about the middle.
    #[test]
    fn the_box_stands_at_the_top_middle() {
        let mut rear = RearView::default();
        rear.toggle();
        (0..120).for_each(|_| rear.step(FRAME_60));
        let box_at = |x, y, width, height| Viewport {
            x,
            y,
            width,
            height,
        };
        assert_eq!(
            rear.mirror((640, 480)),
            Some(Mirror {
                frame: box_at(170, 15, 310, 110),
                view: box_at(175, 20, 300, 100),
            })
        );
        let wide = rear.mirror((1920, 960)).expect("open");
        assert_eq!(wide.view, box_at(960 - 290, 40, 600, 200));
    }
}
