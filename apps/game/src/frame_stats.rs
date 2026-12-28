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
//! `gpu_us` is the GPU's time for the frame's drawing, empty where the driver does not tell.
//!
//! ```text
//! frame,frame_us,ticks,alpha,update_us,draw_us,present_us,gpu_us
//! 812,16683,1,0.47,1210,3020,12453,9310
//! ```

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::gpu_timer::{GpuTimer, QUERIES, Wait};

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
        let phase = |phase: Phase| {
            let k = phase as usize;
            let mean = ms(self.sums[k]) / f64::from(self.frames);
            format!("{mean:.2}/{:.2} ms", ms(self.worst[k]))
        };
        log::info!(
            "{:?}: {fps:.0} fps; update {}, draw {}, present {} (mean/worst)",
            self.scene,
            phase(Phase::Update),
            phase(Phase::Draw),
            phase(Phase::Present),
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
    timer: Option<GpuTimer>,
    /// The rows waiting for their GPU time, which comes some frames later; oldest first.
    pending: VecDeque<PendingRow>,
}

/// Whether GPU times are coming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GpuTimes {
    Coming,
    Absent,
}

/// A row, without its GPU time until that is there.
struct PendingRow {
    frame: u64,
    line: String,
    gpu: Option<Duration>,
}

impl FrameLog {
    const HEADER: &str = "frame,frame_us,ticks,alpha,update_us,draw_us,present_us,gpu_us";

    /// The log appended to `path`, its header first when new; `None`, logged, when it cannot be
    /// opened.
    fn open(path: &Path) -> Option<Self> {
        let opened = OpenOptions::new().create(true).append(true).open(path);
        let file = opened
            .inspect_err(|error| log::warn!("frame log {}: {error}", path.display()))
            .ok()?;
        let empty = file.metadata().is_ok_and(|meta| meta.len() == 0);
        let mut log = Self::writing_to(Box::new(BufWriter::new(file)));
        if empty {
            log.write_line(Self::HEADER);
        }
        log.timer = GpuTimer::new();
        if log.timer.is_none() {
            log::warn!("frame log: the driver does not time the GPU");
        }
        Some(log)
    }

    fn writing_to(out: Box<dyn Write>) -> Self {
        Self {
            out,
            frame: 0,
            step: RaceStep::default(),
            timer: None,
            pending: VecDeque::new(),
        }
    }

    /// The GPU timed from the frame's first draw call.
    fn gpu_begin(&mut self) {
        if let Some(timer) = &mut self.timer {
            timer.begin(self.frame);
        }
    }

    /// The frame's drawing handed over.
    fn gpu_end(&mut self) {
        if let Some(timer) = &mut self.timer {
            timer.end();
        }
    }

    /// The GPU times there by now on their rows; the rows written that have one, or will not.
    fn settle(&mut self, wait: Wait) {
        let (times, coming) = match &mut self.timer {
            Some(timer) => (timer.take(wait), GpuTimes::Coming),
            None => (Vec::new(), GpuTimes::Absent),
        };
        self.fill(&times);
        self.flush(coming, wait);
    }

    /// The rows written whose GPU time is there, or will not come: the driver tells none, or
    /// skipped the frame, or the log closes.
    fn flush(&mut self, coming: GpuTimes, wait: Wait) {
        while let Some(row) = self.pending.front() {
            let waiting = row.gpu.is_none() && coming == GpuTimes::Coming && wait == Wait::No;
            if waiting && self.pending.len() <= QUERIES {
                break;
            }
            let row = self.pending.pop_front().expect("a row");
            let gpu = row
                .gpu
                .map_or_else(String::new, |gpu| gpu.as_micros().to_string());
            self.write_line(&format!("{},{gpu}", row.line));
        }
    }

    fn fill(&mut self, times: &[(u64, Duration)]) {
        for &(frame, time) in times {
            if let Some(row) = self.pending.iter_mut().find(|row| row.frame == frame) {
                row.gpu = Some(time);
            }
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
        self.pending.push_back(PendingRow {
            frame: self.frame,
            line,
            gpu: None,
        });
        self.frame += 1;
        self.settle(Wait::No);
    }

    fn write_line(&mut self, line: &str) {
        if let Err(error) = writeln!(self.out, "{line}") {
            log::warn!("frame log: {error}");
        }
    }
}

impl Drop for FrameLog {
    /// The race over: the last rows with their GPU times.
    fn drop(&mut self) {
        self.settle(Wait::Yes);
        if let Err(error) = self.out.flush() {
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
        if scene == Scene::Race
            && let Some(log) = &mut self.log
        {
            match phase {
                Phase::Update => log.gpu_begin(),
                Phase::Draw => log.gpu_end(),
                Phase::Present => {}
            }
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
        let present = Phase::Present as usize;
        assert!(window.sums[present] >= Duration::from_millis(6));
        assert!(window.worst[present] >= Duration::from_millis(2));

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
        stats.log = Some(FrameLog::writing_to(Box::new(out.clone())));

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
                // No GPU time without a driver.
                assert_eq!(cells.pop(), Some(""));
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

    /// A row waits for its GPU time, some frames later; one whose time does not come is written
    /// without it once the queries are all used.
    #[test]
    fn rows_wait_for_their_gpu_times() {
        let out = Shared::default();
        let mut log = FrameLog::writing_to(Box::new(out.clone()));
        let row = |frame: u64| PendingRow {
            frame,
            line: frame.to_string(),
            gpu: None,
        };
        let lines = || String::from_utf8(out.0.borrow().clone()).expect("text");

        log.pending.extend([row(0), row(1)]);
        log.flush(GpuTimes::Coming, Wait::No);
        assert_eq!(lines(), "");

        log.fill(&[(0, Duration::from_micros(9_310))]);
        log.flush(GpuTimes::Coming, Wait::No);
        assert_eq!(lines(), "0,9310\n");

        // Frame 1's time does not come.
        log.pending.extend((2..=QUERIES as u64 + 1).map(row));
        log.flush(GpuTimes::Coming, Wait::No);
        assert_eq!(lines(), "0,9310\n1,\n");
    }
}
