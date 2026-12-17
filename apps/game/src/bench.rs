// SPDX-License-Identifier: GPL-3.0-or-later
//! *Port:* `--bench FILE`: a repeatable race benchmark. One frame per tick at a fixed frame time,
//! so every run draws the same frames from the same places; each section's time per frame is
//! kept after a warm-up and written to `FILE` with the machine's description.
//!
//! ```text
//!  frame ─ Input ─ Physics (Humans, Rivals) ─ AfterTicks ─ Animate ─ Shots ─ Lighting
//!        ─ Views ─ Hud ─ Swap ─▶ next frame          (Frame: the whole of it)
//! ```

use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

/// A frame's time: exactly one tick (`TICK_DT` is 1092 units of 1/65 ms).
pub(crate) const FRAME_MICROS: u64 = 16_800;

/// Frames left out at the start: shaders compile and caches fill.
const WARM_UP_FRAMES: usize = 120;

/// Where a frame's time goes. Sections may nest: `Humans` and `Rivals` are part of `Physics`.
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
    /// The frame handed to the GPU: `EndDrawing`, V-Sync off.
    Swap,
    /// The whole frame.
    Frame,
}

const SECTIONS: [Section; 12] = [
    Section::Input,
    Section::Physics,
    Section::Humans,
    Section::Rivals,
    Section::AfterTicks,
    Section::Animate,
    Section::Shots,
    Section::Lighting,
    Section::Views,
    Section::Hud,
    Section::Swap,
    Section::Frame,
];

/// The frames' sections, while benchmarking.
struct Recorder {
    /// This frame's time per section.
    frame: [Duration; SECTIONS.len()],
    /// Every frame's, after the warm-up, in microseconds.
    frames: Vec<[f64; SECTIONS.len()]>,
    seen: usize,
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// Starts recording.
pub(crate) fn start() {
    RECORDER.with_borrow_mut(|recorder| {
        *recorder = Some(Recorder {
            frame: [Duration::ZERO; SECTIONS.len()],
            frames: Vec::new(),
            seen: 0,
        });
    });
}

/// Whether a benchmark runs.
pub(crate) fn running() -> bool {
    RECORDER.with_borrow(Option::is_some)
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
            recorder.frame[section as usize] += spent;
        }
    });
}

/// Ends a frame.
pub(crate) fn frame_end() {
    RECORDER.with_borrow_mut(|recorder| {
        let Some(recorder) = recorder else { return };
        recorder.seen += 1;
        let frame = std::mem::replace(&mut recorder.frame, [Duration::ZERO; SECTIONS.len()]);
        if recorder.seen > WARM_UP_FRAMES {
            recorder
                .frames
                .push(frame.map(|d| d.as_secs_f64() * 1_000_000.0));
        }
    });
}

/// Writes the report and stops recording.
pub(crate) fn finish(path: &Path) -> Result<()> {
    let Some(recorder) = RECORDER.with_borrow_mut(Option::take) else {
        return Ok(());
    };
    let report = report(&recorder.frames, &machine());
    std::fs::write(path, &report).with_context(|| format!("writing {}", path.display()))?;
    log::info!("benchmark written to {}", path.display());
    Ok(())
}

/// The report: the machine, the run, then a CSV line per section in microseconds.
fn report(frames: &[[f64; SECTIONS.len()]], machine: &str) -> String {
    let mut out = String::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let _ = writeln!(out, "# open-pod {} benchmark", env!("CARGO_PKG_VERSION"));
    out += machine;
    let _ = writeln!(out, "# args: {}", args.join(" "));
    let _ = writeln!(out, "# frames: {} after {WARM_UP_FRAMES}", frames.len());
    out += "section,mean_us,p50_us,p95_us,p99_us,max_us\n";
    for (k, section) in SECTIONS.iter().enumerate() {
        let mut times: Vec<f64> = frames.iter().map(|frame| frame[k]).collect();
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / times.len().max(1) as f64;
        let at = |q: f64| percentile(&times, q);
        let _ = writeln!(
            out,
            "{section:?},{mean:.1},{:.1},{:.1},{:.1},{:.1}",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0),
        );
    }
    out
}

/// The `q` quantile of sorted `times`, nearest rank; 0 without any.
fn percentile(times: &[f64], q: f64) -> f64 {
    if times.is_empty() {
        return 0.0;
    }
    let rank = (q * times.len() as f64).ceil() as usize;
    times[rank.clamp(1, times.len()) - 1]
}

/// The OS, the CPU and its threads, as comment lines.
fn machine() -> String {
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    format!(
        "# os: {} {}\n# cpu: {}\n# threads: {threads}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        cpu_name(),
    )
}

fn cpu_name() -> String {
    // Linux names it in /proc/cpuinfo, Windows in the environment.
    let linux = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| {
            info.lines()
                .find(|line| line.starts_with("model name"))
                .and_then(|line| line.split_once(':'))
                .map(|(_, name)| name.trim().to_owned())
        });
    linux
        .or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok())
        .unwrap_or_else(|| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_take_the_nearest_rank() {
        let times: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&times, 0.5), 50.0);
        assert_eq!(percentile(&times, 0.95), 95.0);
        assert_eq!(percentile(&times, 1.0), 100.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    #[test]
    fn the_report_has_a_line_per_section() {
        let frames = vec![[10.0; SECTIONS.len()], [30.0; SECTIONS.len()]];
        let report = report(&frames, "# machine\n");
        assert!(report.contains("Physics,20.0,10.0,30.0,30.0,30.0"));
        let lines = report.lines().filter(|line| !line.starts_with('#')).count();
        assert_eq!(lines, SECTIONS.len() + 1);
    }

    #[test]
    fn one_bench_frame_is_one_tick() {
        let mut clock = open_pod_physics::FrameClock::default();
        for _ in 0..1000 {
            assert_eq!(clock.advance(FRAME_MICROS), 1);
        }
    }
}
