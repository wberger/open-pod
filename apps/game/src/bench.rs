// SPDX-License-Identifier: GPL-3.0-or-later
//! *Port:* `--bench FILE`: repeatable benchmarks of a race, a race with rollbacks (`net.rs`) and
//! the menus (`menu.rs`). Every frame stands for the same time, so every run draws the same
//! frames; each section's time per frame is kept after a warm-up and written to `FILE` with the
//! machine's description, and every frame's to `FILE`'s `.frames.csv` beside it, to find where a
//! frame is slow (in a race, frame n runs tick n). `suite.rs` runs them all.
//!
//! ```text
//!  race ─ Input ─ Physics (Humans, Rivals) ─ AfterTicks ─ Animate ─ Shots ─ Lighting ─ Views ─ Hud ─┐
//!                 NetFrame (Restore, Resimulate, Snapshot, Checksum)                                ├─ Swap
//!  menu ─ MenuUpdate ─ MenuFrame ─ MenuLoad ─ MenuDraw ─ MenuViews ─────────────────────────────────┘
//!  Frame: the whole of it.    Gpu: what the GPU took for the frame's drawing, beside it.
//!
//!  Gpu per pass: Clear ─ per view: SkyPlane ─ Panorama ─ Track ─ Mirrors ─ Marks ─ Cars ─ Smoke ─ Flare ─┐
//!                Rear ─ Hud ─ Present,  or in a menu: Clear ─ Menu ─ MenuViews ─ Present ┘
//! ```

mod gl;
mod machine;
pub(crate) mod menu;
pub(crate) mod net;
pub(crate) mod suite;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use gl::{GpuStamps, GpuTimer};
pub(crate) use machine::Screen;

/// A race frame's time: exactly one tick (`TICK_DT` is 1092 units of 1/65 ms).
pub(crate) const FRAME_MICROS: u64 = 16_800;

/// Frames left out at the start: shaders compile and caches fill.
pub(crate) const WARM_UP_FRAMES: usize = 120;

/// A frame longer than this misses 60 Hz.
const BUDGET_MICROS: f64 = 1e6 / 60.0;

/// Where a frame's time goes. Sections may nest: `Humans` and `Rivals` are part of `Physics`, and
/// of `Resimulate` after a rollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    /// Controls, view keys, codes.
    Input,
    /// The ticks due.
    Physics,
    /// The human cars' ticks.
    Humans,
    /// The computer drivers and their cars.
    Rivals,
    /// A network race's frame: the messages, the rollback, the ticks due.
    NetFrame,
    /// The race kept before each tick, in case of a misprediction.
    Snapshot,
    /// The race put back to before a misprediction.
    Restore,
    /// The ticks resimulated after it, with their snapshots.
    Resimulate,
    /// The race's digest, once a second.
    Checksum,
    /// The sounds, trails, HUD and mirror after the ticks.
    AfterTicks,
    /// Animations and decorations placed.
    Animate,
    /// Each view's camera, lens flare and sign.
    Shots,
    /// Cars and objects lit for each view.
    Lighting,
    /// Each view's world drawn.
    Views,
    /// The HUD drawn.
    Hud,
    /// The front end's input and animations.
    MenuUpdate,
    /// The menu's images, texts and border listed.
    MenuFrame,
    /// Images, models and tracks loaded: frames that stall.
    MenuLoad,
    /// The menu's 2-D drawn.
    MenuDraw,
    /// The menu's 3-D views drawn.
    MenuViews,
    /// The frame handed to the GPU: `EndDrawing`, V-Sync off.
    Swap,
    /// The whole frame.
    Frame,
}

const SECTIONS: [Section; 22] = [
    Section::Input,
    Section::Physics,
    Section::Humans,
    Section::Rivals,
    Section::NetFrame,
    Section::Snapshot,
    Section::Restore,
    Section::Resimulate,
    Section::Checksum,
    Section::AfterTicks,
    Section::Animate,
    Section::Shots,
    Section::Lighting,
    Section::Views,
    Section::Hud,
    Section::MenuUpdate,
    Section::MenuFrame,
    Section::MenuLoad,
    Section::MenuDraw,
    Section::MenuViews,
    Section::Swap,
    Section::Frame,
];

/// The GPU's passes, each timed from the end of the one before. A view's passes add up over
/// the views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pass {
    /// The screen cleared.
    Clear,
    /// The sky plane.
    SkyPlane,
    /// The background panorama, over the plane.
    Panorama,
    /// The track's layers and objects, but its mirrors.
    Track,
    /// The mirror faces and the cars in them.
    Mirrors,
    /// Skid marks.
    Marks,
    /// The cars and ghosts.
    Cars,
    /// The tyres' smoke and the wrong-way sign.
    Smoke,
    /// The lens flare.
    Flare,
    /// The rear-view mirror, all of its passes.
    Rear,
    Hud,
    /// The menu's 2-D.
    Menu,
    /// The menu's 3-D views.
    MenuViews,
    /// The frame shown: `EndDrawing`, with the MSAA resolve.
    Present,
}

const PASSES: [Pass; 14] = [
    Pass::Clear,
    Pass::SkyPlane,
    Pass::Panorama,
    Pass::Track,
    Pass::Mirrors,
    Pass::Marks,
    Pass::Cars,
    Pass::Smoke,
    Pass::Flare,
    Pass::Rear,
    Pass::Hud,
    Pass::Menu,
    Pass::MenuViews,
    Pass::Present,
];

/// A frame's time per pass, in microseconds; `None` where it has not run.
type PassTimes = [Option<f64>; PASSES.len()];

/// The frames' sections, while benchmarking.
struct Recorder {
    /// What each frame stands for, in microseconds.
    frame_micros: u64,
    /// This frame's time per section; `None` where it has not run.
    frame: [Option<Duration>; SECTIONS.len()],
    /// Every frame's, the warm-up's too, in microseconds.
    frames: Vec<[Option<f64>; SECTIONS.len()]>,
    seen: usize,
    /// The GPU's times, if the driver tells them, by frame, in microseconds.
    timer: Option<GpuTimer>,
    gpu: Vec<(usize, f64)>,
    /// The GPU's times per pass, if the driver tells them, by frame.
    stamps: Option<GpuStamps<Pass>>,
    passes: Vec<(usize, PassTimes)>,
    /// The pass all marks count to for now: the rear-view mirror's.
    group: Option<Pass>,
    /// What else the report tells, as `name: value`.
    notes: Vec<(&'static str, String)>,
}

impl Recorder {
    /// The GPU times known by now.
    fn collect(&mut self, wait: gl::Wait) {
        let Some(timer) = &mut self.timer else { return };
        for (frame, time) in timer.take(wait) {
            self.gpu.push((frame, micros(time)));
        }
        let Some(stamps) = &mut self.stamps else {
            return;
        };
        for (frame, marks) in stamps.take(wait) {
            let mut by_pass: PassTimes = [None; PASSES.len()];
            for (pass, time) in marks {
                *by_pass[pass as usize].get_or_insert_default() += micros(time);
            }
            self.passes.push((frame, by_pass));
        }
    }
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// Starts recording frames that stand for `frame_micros` each. The window is open.
pub(crate) fn start(frame_micros: u64) {
    let timer = GpuTimer::new();
    if timer.is_none() {
        log::warn!("the driver does not time the GPU");
    }
    RECORDER.with_borrow_mut(|recorder| {
        *recorder = Some(Recorder {
            frame_micros,
            frame: [None; SECTIONS.len()],
            frames: Vec::new(),
            seen: 0,
            timer,
            gpu: Vec::new(),
            stamps: GpuStamps::new(),
            passes: Vec::new(),
            group: None,
            notes: Vec::new(),
        });
    });
}

/// Whether a benchmark runs.
pub(crate) fn running() -> bool {
    RECORDER.with_borrow(Option::is_some)
}

/// The time the frames so far stand for; `None` without a benchmark.
pub(crate) fn elapsed() -> Option<Duration> {
    RECORDER.with_borrow(|recorder| {
        let recorder = recorder.as_ref()?;
        let micros = recorder.seen as u64 * recorder.frame_micros;
        Some(Duration::from_micros(micros))
    })
}

/// Tells the report something besides the times.
pub(crate) fn note(name: &'static str, value: String) {
    RECORDER.with_borrow_mut(|recorder| {
        if let Some(recorder) = recorder {
            recorder.notes.push((name, value));
        }
    });
}

/// The frame's drawing starts: the GPU is timed from here to [`gpu_end`].
pub(crate) fn gpu_begin() {
    RECORDER.with_borrow_mut(|recorder| {
        let Some(recorder) = recorder else { return };
        if let Some(timer) = &mut recorder.timer {
            timer.begin(recorder.seen);
        }
        if let Some(stamps) = &mut recorder.stamps {
            stamps.begin(recorder.seen);
        }
    });
}

/// `pass` ends here, when benchmarking.
pub(crate) fn gpu_pass(pass: Pass) {
    RECORDER.with_borrow_mut(|recorder| {
        let Some(recorder) = recorder else { return };
        let pass = recorder.group.unwrap_or(pass);
        if let Some(stamps) = &mut recorder.stamps {
            stamps.mark(pass);
        }
    });
}

/// Runs `f`, all of its passes counted to `pass`.
pub(crate) fn gpu_group<R>(pass: Pass, f: impl FnOnce() -> R) -> R {
    RECORDER.with_borrow_mut(|recorder| {
        if let Some(recorder) = recorder {
            recorder.group = Some(pass);
        }
    });
    let result = f();
    gpu_pass(pass);
    RECORDER.with_borrow_mut(|recorder| {
        if let Some(recorder) = recorder {
            recorder.group = None;
        }
    });
    result
}

/// The frame's drawing is handed over: its `Present` pass ends.
pub(crate) fn gpu_end() {
    gpu_pass(Pass::Present);
    RECORDER.with_borrow_mut(|recorder| {
        let Some(recorder) = recorder else { return };
        if let Some(timer) = &mut recorder.timer {
            timer.end();
        }
        if let Some(stamps) = &mut recorder.stamps {
            stamps.end();
        }
    });
}

/// Runs `f`, its time added to `section` when benchmarking.
pub(crate) fn time<R>(section: Section, f: impl FnOnce() -> R) -> R {
    if !running() {
        return f();
    }
    let started = Instant::now();
    let result = f();
    add(section, started.elapsed());
    result
}

/// Adds `spent` to `section` when benchmarking.
pub(crate) fn add(section: Section, spent: Duration) {
    RECORDER.with_borrow_mut(|recorder| {
        if let Some(recorder) = recorder {
            *recorder.frame[section as usize].get_or_insert_default() += spent;
        }
    });
}

/// Ends a frame.
pub(crate) fn frame_end() {
    RECORDER.with_borrow_mut(|recorder| {
        let Some(recorder) = recorder else { return };
        recorder.collect(gl::Wait::No);
        recorder.seen += 1;
        let frame = std::mem::replace(&mut recorder.frame, [None; SECTIONS.len()]);
        recorder.frames.push(frame.map(|time| time.map(micros)));
    });
}

/// Writes the report and stops recording.
pub(crate) fn finish(path: &Path, screen: Screen) -> Result<()> {
    let Some(mut recorder) = RECORDER.with_borrow_mut(Option::take) else {
        return Ok(());
    };
    recorder.collect(gl::Wait::Yes);

    let mut notes = machine::describe(screen);
    notes.append(&mut recorder.notes);
    let warm = recorder.frames.get(WARM_UP_FRAMES..).unwrap_or_default();
    notes.push(("frames", format!("{} after {WARM_UP_FRAMES}", warm.len())));
    let gpu: Vec<f64> = (recorder.gpu.iter())
        .filter(|&&(frame, _)| frame >= WARM_UP_FRAMES)
        .map(|&(_, time)| time)
        .collect();
    let passes: Vec<PassTimes> = (recorder.passes.iter())
        .filter(|&&(frame, _)| frame >= WARM_UP_FRAMES)
        .map(|&(_, times)| times)
        .collect();
    let report = report(warm, &gpu, &passes, &notes);
    std::fs::write(path, &report).with_context(|| format!("writing {}", path.display()))?;

    let frames_path = frames_path(path);
    let table = frame_table(&recorder.frames, &recorder.gpu, &recorder.passes);
    std::fs::write(&frames_path, table)
        .with_context(|| format!("writing {}", frames_path.display()))?;
    log::info!("benchmark written to {}", path.display());
    Ok(())
}

/// Where a report's frames go: `race.csv` gives `race.frames.csv`.
pub(crate) fn frames_path(report: &Path) -> PathBuf {
    report.with_extension(FRAMES_EXTENSION)
}

const FRAMES_EXTENSION: &str = "frames.csv";

/// Every frame's sections that ran in any, the GPU's time, and its passes that ran in any, in
/// microseconds: a CSV line per frame, its number first. A section or pass that did not run in a
/// frame is 0; an unknown GPU time empty, as the passes of a frame without stamps.
fn frame_table(
    frames: &[[Option<f64>; SECTIONS.len()]],
    gpu: &[(usize, f64)],
    passes: &[(usize, PassTimes)],
) -> String {
    let ran: Vec<usize> = (0..SECTIONS.len())
        .filter(|&k| frames.iter().any(|frame| frame[k].is_some()))
        .collect();
    let pass_columns: Vec<usize> = (0..PASSES.len())
        .filter(|&k| passes.iter().any(|(_, times)| times[k].is_some()))
        .collect();
    let gpu: HashMap<usize, f64> = gpu.iter().copied().collect();
    let passes: HashMap<usize, PassTimes> = passes.iter().copied().collect();

    let mut out = String::from("frame");
    for &k in &ran {
        let _ = write!(out, ",{:?}", SECTIONS[k]);
    }
    out += ",Gpu";
    for &k in &pass_columns {
        let _ = write!(out, ",Gpu{:?}", PASSES[k]);
    }
    out += "\n";
    for (n, frame) in frames.iter().enumerate() {
        let _ = write!(out, "{n}");
        for &k in &ran {
            let _ = write!(out, ",{:.1}", frame[k].unwrap_or_default());
        }
        cell(&mut out, gpu.get(&n).copied());
        let times = passes.get(&n);
        for &k in &pass_columns {
            cell(&mut out, times.map(|times| times[k].unwrap_or_default()));
        }
        out += "\n";
    }
    out
}

/// A CSV cell of a time that may be unknown.
fn cell(out: &mut String, time: Option<f64>) {
    match time {
        Some(time) => {
            let _ = write!(out, ",{time:.1}");
        }
        None => out.push(','),
    }
}

fn micros(time: Duration) -> f64 {
    time.as_secs_f64() * 1e6
}

/// The first column's head in a report.
const HEAD_NAME: &str = "section";

/// The report: the notes, then a CSV line per section that ran, the GPU's, and its passes', in
/// microseconds.
fn report(
    frames: &[[Option<f64>; SECTIONS.len()]],
    gpu: &[f64],
    passes: &[PassTimes],
    notes: &[(&'static str, String)],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# open-pod {} benchmark", env!("CARGO_PKG_VERSION"));
    for (name, value) in notes {
        let _ = writeln!(out, "# {name}: {value}");
    }
    out += HEAD_NAME;
    out += ",mean_us,p50_us,p95_us,p99_us,max_us,frames_over_16.7ms\n";
    for (k, section) in SECTIONS.iter().enumerate() {
        if frames.iter().any(|frame| frame[k].is_some()) {
            let times = frames.iter().map(|frame| frame[k].unwrap_or_default());
            row(&mut out, &format!("{section:?}"), times.collect());
        }
    }
    if !gpu.is_empty() {
        row(&mut out, "Gpu", gpu.to_vec());
    }
    for (k, pass) in PASSES.iter().enumerate() {
        if passes.iter().any(|times| times[k].is_some()) {
            let times = passes.iter().map(|times| times[k].unwrap_or_default());
            row(&mut out, &format!("Gpu{pass:?}"), times.collect());
        }
    }
    out
}

/// A section's line.
fn row(out: &mut String, name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len().max(1) as f64;
    let over = times.iter().filter(|&&time| time > BUDGET_MICROS).count();
    let at = |q: f64| percentile(&times, q);
    let _ = writeln!(
        out,
        "{name},{mean:.1},{:.1},{:.1},{:.1},{:.1},{over}",
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0),
    );
}

/// The `q` quantile of sorted `times`, nearest rank; 0 without any.
fn percentile(times: &[f64], q: f64) -> f64 {
    if times.is_empty() {
        return 0.0;
    }
    let rank = (q * times.len() as f64).ceil() as usize;
    times[rank.clamp(1, times.len()) - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line per frame: the sections that ran in any frame, 0 where not in this one, and the
    /// GPU's time where known.
    #[test]
    fn frames_are_listed_one_by_one() {
        let mut first = [None; SECTIONS.len()];
        first[Section::Views as usize] = Some(1.5);
        first[Section::Frame as usize] = Some(4.0);
        let mut second = [None; SECTIONS.len()];
        second[Section::Frame as usize] = Some(5.0);
        let mut passes = [None; PASSES.len()];
        passes[Pass::SkyPlane as usize] = Some(1.0);
        passes[Pass::Present as usize] = Some(2.5);
        let table = frame_table(&[first, second], &[(1, 3.5)], &[(1, passes)]);
        assert_eq!(
            table,
            "frame,Views,Frame,Gpu,GpuSkyPlane,GpuPresent\n0,1.5,4.0,,,\n1,0.0,5.0,3.5,1.0,2.5\n"
        );
        assert_eq!(
            frames_path(Path::new("/r/race.csv")),
            Path::new("/r/race.frames.csv")
        );
    }

    #[test]
    fn percentiles_take_the_nearest_rank() {
        let times: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&times, 0.5), 50.0);
        assert_eq!(percentile(&times, 0.95), 95.0);
        assert_eq!(percentile(&times, 1.0), 100.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    /// Physics at 10 ms and 30 ms, Hud in one frame only; nothing else ran.
    #[test]
    fn the_report_has_a_line_per_section_that_ran() {
        let mut frames = vec![[None; SECTIONS.len()]; 2];
        frames[0][Section::Physics as usize] = Some(10_000.0);
        frames[1][Section::Physics as usize] = Some(30_000.0);
        frames[1][Section::Hud as usize] = Some(8.0);
        let notes = [("track", "BELTANE".to_owned())];

        let mut passes = [None; PASSES.len()];
        passes[Pass::Track as usize] = Some(3.0);
        let text = report(&frames, &[5.0], &[passes], &notes);
        assert!(text.contains("# track: BELTANE\n"));
        let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(
            lines[1..],
            [
                "Physics,20000.0,10000.0,30000.0,30000.0,30000.0,1",
                "Hud,4.0,0.0,8.0,8.0,8.0,0",
                "Gpu,5.0,5.0,5.0,5.0,5.0,0",
                "GpuTrack,3.0,3.0,3.0,3.0,3.0,0",
            ]
        );
    }

    #[test]
    fn one_bench_frame_is_one_tick() {
        let mut clock = open_pod_physics::FrameClock::default();
        for _ in 0..1000 {
            assert_eq!(clock.advance(FRAME_MICROS), 1);
        }
    }
}
