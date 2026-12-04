// SPDX-License-Identifier: GPL-3.0-or-later
//! *Port:* `--frame-stats on`: where a frame's time goes, logged once a second for the menus and
//! the race. Each mark ends a phase:
//!
//! ```text
//!  frame ─ update ─▶ Update ─ draw calls ─▶ Draw ─ EndDrawing ─▶ Present
//!          input, menu or race state         prepared, submitted   the GPU's back-pressure,
//!                                                                  V-Sync, the frame limit
//!  menu: 217 fps; update 0.05/0.31 ms, draw 0.12/0.40 ms, present 4.43/9.10 ms (mean/worst)
//! ```

use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(1);
const PHASES: usize = 3;

/// What is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scene {
    Menu,
    Race,
}

/// A frame's phase, ended by its mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Update,
    Draw,
    /// Ends the frame.
    Present,
}

/// Whether frames are timed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Timing {
    Off,
    On,
}

/// The current second's frames of one scene.
struct Window {
    scene: Scene,
    since: Instant,
    last: Instant,
    frames: u32,
    sums: [Duration; PHASES],
    worst: [Duration; PHASES],
    /// This frame's phases so far.
    frame: [Duration; PHASES],
}

impl Window {
    fn new(scene: Scene, now: Instant) -> Self {
        Self {
            scene,
            since: now,
            last: now,
            frames: 0,
            sums: [Duration::ZERO; PHASES],
            worst: [Duration::ZERO; PHASES],
            frame: [Duration::ZERO; PHASES],
        }
    }

    fn log(&self) {
        if self.frames == 0 {
            return;
        }
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let fps = f64::from(self.frames) / self.since.elapsed().as_secs_f64();
        let phase = |k: usize| {
            let mean = ms(self.sums[k]) / f64::from(self.frames);
            format!("{mean:.2}/{:.2} ms", ms(self.worst[k]))
        };
        log::info!(
            "{:?}: {fps:.0} fps; update {}, draw {}, present {} (mean/worst)",
            self.scene,
            phase(0),
            phase(1),
            phase(2),
        );
    }
}

/// The frames' times, if asked for.
pub(crate) struct FrameStats {
    timing: Timing,
    window: Option<Window>,
}

impl FrameStats {
    pub(crate) fn new(timing: Timing) -> Self {
        Self {
            timing,
            window: None,
        }
    }

    /// Ends `phase` of a frame of `scene`. A new scene starts its own second; its first
    /// phase is not counted, as it began in the old one.
    pub(crate) fn mark(&mut self, scene: Scene, phase: Phase) {
        if self.timing == Timing::Off {
            return;
        }
        let now = Instant::now();
        let window = match &mut self.window {
            Some(window) if window.scene == scene => window,
            other => {
                if let Some(old) = other {
                    old.log();
                }
                self.window = Some(Window::new(scene, now));
                return;
            }
        };

        let index = phase as usize;
        window.frame[index] += now - window.last;
        window.last = now;
        if phase != Phase::Present {
            return;
        }

        window.frames += 1;
        for k in 0..PHASES {
            window.sums[k] += window.frame[k];
            window.worst[k] = window.worst[k].max(window.frame[k]);
        }
        window.frame = [Duration::ZERO; PHASES];
        if now - window.since >= WINDOW {
            window.log();
            *window = Window::new(scene, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame's phases add up to it; a second's frames are counted, then a new second starts.
    #[test]
    fn phases_are_summed_by_frame() {
        let mut stats = FrameStats::new(Timing::On);
        stats.mark(Scene::Menu, Phase::Present);
        for _ in 0..3 {
            stats.mark(Scene::Menu, Phase::Update);
            stats.mark(Scene::Menu, Phase::Draw);
            std::thread::sleep(Duration::from_millis(2));
            stats.mark(Scene::Menu, Phase::Present);
        }
        let window = stats.window.as_ref().expect("timing");
        assert_eq!(window.frames, 3);
        assert!(window.sums[2] >= Duration::from_millis(6));
        assert!(window.worst[2] >= Duration::from_millis(2));
        assert!(window.sums[0] < Duration::from_millis(2));

        // Another scene starts afresh.
        stats.mark(Scene::Race, Phase::Update);
        assert_eq!(stats.window.as_ref().map(|w| w.frames), Some(0));
    }

    #[test]
    fn nothing_is_timed_when_off() {
        let mut stats = FrameStats::new(Timing::Off);
        stats.mark(Scene::Menu, Phase::Present);
        assert!(stats.window.is_none());
    }
}
