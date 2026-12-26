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
//!
//! `--frame-log FILE`: each race frame a CSV row, appended; `frame` restarts at 0 with each race.
//!
//! ```text
//! frame,frame_us,ticks,alpha,update_us,draw_us,present_us
//! 812,16683,1,0.47,1210,3020,12453
//! ```

use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::Path;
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

/// A race frame's clock: the ticks it ran and where its picture lies between the last two.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RaceStep {
    pub(crate) ticks: u32,
    pub(crate) alpha: f32,
}

/// The race frames, a CSV row each.
struct FrameLog {
    out: Box<dyn Write>,
    frame: u64,
    step: RaceStep,
}

impl FrameLog {
    const HEADER: &str = "frame,frame_us,ticks,alpha,update_us,draw_us,present_us";

    /// The log appended to `path`, its header first when new; `None`, logged, when it cannot be
    /// opened.
    fn open(path: &Path) -> Option<Self> {
        let opened = OpenOptions::new().create(true).append(true).open(path);
        let file = opened
            .inspect_err(|error| log::warn!("frame log {}: {error}", path.display()))
            .ok()?;
        let empty = file.metadata().is_ok_and(|meta| meta.len() == 0);
        let mut log = Self::to(Box::new(BufWriter::new(file)));
        if empty {
            log.write_line(Self::HEADER);
        }
        Some(log)
    }

    fn to(out: Box<dyn Write>) -> Self {
        Self {
            out,
            frame: 0,
            step: RaceStep::default(),
        }
    }

    fn row(&mut self, phases: &[Duration; PHASES]) {
        let [update, draw, present] = phases.map(|phase| phase.as_micros());
        let frame = update + draw + present;
        let RaceStep { ticks, alpha } = self.step;
        let line = format!(
            "{},{frame},{ticks},{alpha:.2},{update},{draw},{present}",
            self.frame
        );
        self.write_line(&line);
        self.frame += 1;
    }

    fn write_line(&mut self, line: &str) {
        if let Err(error) = writeln!(self.out, "{line}") {
            log::warn!("frame log: {error}");
        }
    }
}

/// The frames' times, if asked for.
pub(crate) struct FrameStats {
    timing: Timing,
    window: Option<Window>,
    log: Option<FrameLog>,
}

impl FrameStats {
    /// Timed when `timing` is on; race frames logged to `log` when given.
    pub(crate) fn new(timing: Timing, log: Option<&Path>) -> Self {
        Self {
            timing,
            window: None,
            log: log.and_then(FrameLog::open),
        }
    }

    /// The current race frame's clock, for its log row.
    pub(crate) fn step(&mut self, step: RaceStep) {
        if let Some(log) = &mut self.log {
            log.step = step;
        }
    }

    /// Ends `phase` of a frame of `scene`. A new scene starts its own second; its first
    /// phase is not counted, as it began in the old one.
    pub(crate) fn mark(&mut self, scene: Scene, phase: Phase) {
        if self.timing == Timing::Off && self.log.is_none() {
            return;
        }
        let now = Instant::now();
        let window = match &mut self.window {
            Some(window) if window.scene == scene => window,
            other => {
                if let Some(old) = other
                    && self.timing == Timing::On
                {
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

        if scene == Scene::Race
            && let Some(log) = &mut self.log
        {
            log.row(&window.frame);
        }
        window.frames += 1;
        for k in 0..PHASES {
            window.sums[k] += window.frame[k];
            window.worst[k] = window.worst[k].max(window.frame[k]);
        }
        window.frame = [Duration::ZERO; PHASES];
        if now - window.since >= WINDOW {
            if self.timing == Timing::On {
                window.log();
            }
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
        let mut stats = FrameStats::new(Timing::On, None);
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
        let mut stats = FrameStats::new(Timing::Off, None);
        stats.mark(Scene::Menu, Phase::Present);
        assert!(stats.window.is_none());
    }

    /// A shared buffer, read after the log wrote to it.
    #[derive(Clone, Default)]
    struct Shared(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Each race frame a row: its phases, their sum, the ticks run and the alpha; menu frames
    /// none.
    #[test]
    fn race_frames_are_logged_one_by_one() {
        let out = Shared::default();
        let mut stats = FrameStats::new(Timing::Off, None);
        stats.log = Some(FrameLog::to(Box::new(out.clone())));

        stats.mark(Scene::Menu, Phase::Present);
        stats.mark(Scene::Menu, Phase::Present);
        stats.mark(Scene::Race, Phase::Present);
        for ticks in [1, 2] {
            stats.step(RaceStep { ticks, alpha: 0.25 });
            stats.mark(Scene::Race, Phase::Update);
            std::thread::sleep(Duration::from_millis(2));
            stats.mark(Scene::Race, Phase::Draw);
            stats.mark(Scene::Race, Phase::Present);
        }

        let text = String::from_utf8(out.0.borrow().clone()).expect("text");
        let rows: Vec<Vec<u128>> = (text.lines())
            .map(|line| {
                let mut cells: Vec<&str> = line.split(',').collect();
                assert_eq!(cells.remove(3), "0.25");
                cells
                    .iter()
                    .map(|cell| cell.parse().expect("number"))
                    .collect()
            })
            .collect();
        assert_eq!(rows.len(), 2);
        for (k, row) in rows.iter().enumerate() {
            let &[frame, frame_us, ticks, update, draw, present] = row.as_slice() else {
                panic!("6 numbers expected: {row:?}");
            };
            assert_eq!((frame, ticks), (k as u128, k as u128 + 1));
            assert!(draw >= 2000);
            assert_eq!(frame_us, update + draw + present);
        }
    }
}
