// SPDX-License-Identifier: GPL-3.0-or-later
//! `--bench-suite DIR`: every benchmark, each in a process of its own, so a crash loses only one.
//! The player's settings and saves are left alone: each run has fresh ones in a temporary folder.
//!
//! ```text
//!  round 1..3 ─ each case ─▶ open-pod --bench … ─▶ its report ─┐
//!                            ├ its log ─▶ DIR/log.txt          ├─▶ DIR/result.txt
//!                            └ round 1: its frames ─▶ DIR/frames/<case>.csv
//!  the medians of the rounds ──────────────────────────────────┘
//! ```
//!
//! `result.txt` and `frames/` are the files to send: no user or folder names.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// Each case runs this often; the medians count.
const ROUNDS: usize = 3;
/// A race's length: 25 s.
const TICKS: &str = "1500";
/// BELTANE's first lap and the next one's bridge and jump, at the autopilot's pace (lap 2 starts
/// near tick 8000): 2 min 50 s.
const LAP_TICKS: &str = "10200";
/// Where each case's frames go in the results.
const FRAMES_DIR: &str = "frames";
/// Between runs: the GPU idles and the machine writes its files.
const PAUSE: Duration = Duration::from_secs(2);
/// A run taking longer hangs.
const LIMIT: Duration = Duration::from_mins(10);
/// How often a run is looked at.
const POLL: Duration = Duration::from_millis(100);

/// The window a case draws to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Window {
    /// The same on every machine.
    Fixed,
    /// The monitor's size.
    Monitor,
}

/// The window's antialiasing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Antialiasing {
    /// The game's default.
    Msaa4,
    Off,
}

/// The graphics style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    /// The game's default.
    Optimized,
    Voodoo,
    /// The original sky.
    Software,
}

/// The settings file: no V-Sync, no frame limit.
fn settings(window: Window, antialiasing: Antialiasing, style: Style) -> String {
    let window = match window {
        Window::Fixed => "windowed",
        Window::Monitor => "borderless",
    };
    let antialiasing = match antialiasing {
        Antialiasing::Msaa4 => "msaa4",
        Antialiasing::Off => "off",
    };
    let style = match style {
        Style::Optimized => "optimized",
        Style::Voodoo => "voodoo",
        Style::Software => "software",
    };
    format!(
        "[graphics]\nwindow = \"{window}\"\nresolution = \"1280x720\"\nvsync = \"off\"\n\
         frame_rate = 0\nstyle = \"{style}\"\nantialiasing = \"{antialiasing}\"\n"
    )
}

/// How often a case runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rounds {
    All,
    /// Round 1 only: a long case, for its frames.
    First,
}

/// A benchmark: its name, window, antialiasing, style, arguments and rounds.
struct Case {
    name: &'static str,
    window: Window,
    antialiasing: Antialiasing,
    style: Style,
    arguments: Vec<&'static str>,
    rounds: Rounds,
}

fn race(name: &'static str, window: Window, track: &'static str, players: &'static str) -> Case {
    race_of(name, window, (track, players), TICKS)
}

/// A race of `ticks` on `track` with `players`.
fn race_of(
    name: &'static str,
    window: Window,
    (track, players): (&'static str, &'static str),
    ticks: &'static str,
) -> Case {
    let arguments = vec![
        "--race",
        "--autopilot",
        "--drive-ticks",
        ticks,
        "--track",
        track,
        "--players",
        players,
    ];
    Case {
        name,
        window,
        antialiasing: Antialiasing::Msaa4,
        style: Style::Optimized,
        arguments,
        rounds: Rounds::All,
    }
}

/// A lap of BELTANE and more, once: where frames are slow, the first time and again.
fn lap() -> Case {
    let mut case = race_of("beltane-lap", Window::Fixed, ("BELTANE", "1"), LAP_TICKS);
    case.rounds = Rounds::First;
    case
}

fn net(name: &'static str, scene: &'static str) -> Case {
    let mut case = race(name, Window::Fixed, "BELTANE", "1");
    case.arguments.extend(["--bench-net", scene]);
    case
}

fn menu(name: &'static str, window: Window, scene: &'static str) -> Case {
    Case {
        name,
        window,
        antialiasing: Antialiasing::Msaa4,
        style: Style::Optimized,
        arguments: vec!["--bench-menu", scene],
        rounds: Rounds::All,
    }
}

/// `case` without MSAA.
fn no_msaa(case: Case) -> Case {
    Case {
        antialiasing: Antialiasing::Off,
        ..case
    }
}

/// `case` in `style`.
fn styled(style: Style, case: Case) -> Case {
    Case { style, ..case }
}

/// Every case; the heaviest again at the monitor's size, and without MSAA.
fn cases() -> Vec<Case> {
    use Window::{Fixed, Monitor};
    vec![
        race("beltane-1", Fixed, "BELTANE", "1"),
        race("beltane-2", Fixed, "BELTANE", "2"),
        race("megapol-1", Fixed, "MEGAPOL", "1"),
        race("megapol-2", Fixed, "MEGAPOL", "2"),
        race("sewer-1", Fixed, "SEWER", "1"),
        race("veitland-1", Fixed, "VEITLAND", "1"),
        race("veitland-2", Fixed, "VEITLAND", "2"),
        race("zed-1", Fixed, "ZED", "1"),
        net("net-in-time", "in-time"),
        net("net-wifi", "wifi"),
        net("net-worst", "worst"),
        menu("main-border", Fixed, "main-border"),
        menu("main-no-border", Fixed, "main-no-border"),
        no_msaa(menu("main-no-border-no-msaa", Fixed, "main-no-border")),
        menu("options-border", Fixed, "options-border"),
        menu("cars-portrait", Fixed, "cars-portrait"),
        menu("cars-model", Fixed, "cars-model"),
        menu("tracks", Fixed, "tracks"),
        menu("lobby", Fixed, "lobby"),
        menu("graphics", Fixed, "graphics"),
        race("beltane-2-full", Monitor, "BELTANE", "2"),
        race("veitland-1-full", Monitor, "VEITLAND", "1"),
        menu("main-border-full", Monitor, "main-border"),
        menu("graphics-full", Monitor, "graphics"),
        no_msaa(race("beltane-1-no-msaa", Fixed, "BELTANE", "1")),
        styled(
            Style::Voodoo,
            race("beltane-1-voodoo", Fixed, "BELTANE", "1"),
        ),
        styled(
            Style::Software,
            race("beltane-1-software", Fixed, "BELTANE", "1"),
        ),
        no_msaa(race("beltane-2-full-no-msaa", Monitor, "BELTANE", "2")),
        no_msaa(race("veitland-1-full-no-msaa", Monitor, "VEITLAND", "1")),
        lap(),
    ]
}

/// The folders a suite uses.
struct Folders<'a> {
    data: &'a Path,
    /// Each run's settings and saves.
    saves: PathBuf,
    /// A run's own report, taken into the result.
    report: PathBuf,
    log: PathBuf,
}

/// Runs every case and writes `result.txt` and `log.txt` to `results`.
pub(crate) fn run(data: &Path, results: &Path) -> Result<()> {
    fs::create_dir_all(results).with_context(|| format!("creating {}", results.display()))?;
    let path = results.join("result.txt");
    let mut result = File::create(&path).with_context(|| format!("writing {}", path.display()))?;
    writeln!(result, "# open-pod benchmark suite, {ROUNDS} rounds")?;

    let saves = std::env::temp_dir().join(format!("open-pod-bench-{}", std::process::id()));
    let folders = Folders {
        data,
        report: saves.with_extension("csv"),
        saves,
        log: results.join("log.txt"),
    };
    File::create(&folders.log).context("creating the log")?;

    say("Plug a laptop in, close other programs, and leave the machine alone until it is done.");
    let cases = cases();
    let mut reports: Vec<Vec<String>> = cases.iter().map(|_| Vec::new()).collect();
    let frames = results.join(FRAMES_DIR);
    fs::create_dir_all(&frames).with_context(|| format!("creating {}", frames.display()))?;
    for round in 1..=ROUNDS {
        for (k, case) in cases.iter().enumerate() {
            if case.rounds == Rounds::First && round > 1 {
                continue;
            }
            let (at, of) = (k + 1, cases.len());
            say(&format!("round {round}/{ROUNDS}, {at}/{of}: {}", case.name));
            writeln!(result, "\n## {} round {round}", case.name)?;
            match run_case(case, &folders) {
                Ok(report) => {
                    result.write_all(report.as_bytes())?;
                    reports[k].push(report);
                    if round == 1 {
                        let table = frames.join(format!("{}.csv", case.name));
                        fs::copy(super::frames_path(&folders.report), table)?;
                    }
                }
                Err(error) => {
                    say(&format!("  failed: {error:#}"));
                    writeln!(result, "# failed; see log.txt")?;
                }
            }
            std::thread::sleep(PAUSE);
        }
    }
    // Gone already if the last run failed early.
    let _ = fs::remove_dir_all(&folders.saves);
    let _ = fs::remove_file(&folders.report);
    let _ = fs::remove_file(super::frames_path(&folders.report));

    for (case, reports) in cases.iter().zip(&reports) {
        writeln!(result, "\n## {} median", case.name)?;
        result.write_all(medians(reports).as_bytes())?;
    }
    say(&format!(
        "done; send {} and the folder {}",
        path.display(),
        frames.display()
    ));
    Ok(())
}

/// To the player watching.
#[expect(clippy::print_stdout, reason = "the suite's progress")]
fn say(text: &str) {
    println!("{text}");
}

/// Runs a case in its own process; its report.
fn run_case(case: &Case, folders: &Folders<'_>) -> Result<String> {
    // Fresh settings and saves: a run leaves records and its last track.
    if folders.saves.exists() {
        fs::remove_dir_all(&folders.saves)?;
    }
    fs::create_dir_all(&folders.saves)?;
    fs::write(
        folders.saves.join(open_pod_data::SETTINGS_FILE),
        settings(case.window, case.antialiasing, case.style),
    )?;
    if folders.report.exists() {
        fs::remove_file(&folders.report)?;
    }

    let mut log = File::options().append(true).open(&folders.log)?;
    writeln!(log, "## {}", case.name)?;
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--data")
        .arg(folders.data)
        .arg("--save-dir")
        .arg(&folders.saves)
        .arg("--bench")
        .arg(&folders.report)
        .args(["--music", "off"])
        .args(&case.arguments)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()
        .context("starting the game")?;

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > LIMIT {
            child.kill()?;
            child.wait()?;
            bail!("stopped after {} s", LIMIT.as_secs());
        }
        std::thread::sleep(POLL);
    };
    if !status.success() {
        bail!("{status}");
    }
    fs::read_to_string(&folders.report).context("no report")
}

/// The reports' numbers, each the median of its column over the rounds.
fn medians(reports: &[String]) -> String {
    let mut head = "";
    let mut order = Vec::new();
    let mut sections: BTreeMap<&str, Vec<Vec<f64>>> = BTreeMap::new();
    for line in reports.iter().flat_map(|report| report.lines()) {
        let Some((name, numbers)) = line.split_once(',').filter(|_| !line.starts_with('#')) else {
            continue;
        };
        if name == super::HEAD_NAME {
            head = line;
            continue;
        }
        if !sections.contains_key(name) {
            order.push(name);
        }
        let numbers = numbers.split(',').filter_map(|n| n.parse().ok()).collect();
        sections.entry(name).or_default().push(numbers);
    }

    let mut out = format!("{head}\n");
    for name in order {
        let rows = &sections[name];
        let columns = rows.iter().map(Vec::len).min().unwrap_or(0);
        out += name;
        for column in 0..columns {
            let mut values: Vec<f64> = rows.iter().map(|row| row[column]).collect();
            values.sort_by(f64::total_cmp);
            let _ = write!(out, ",{}", values[values.len() / 2]);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::cli::Cli;

    /// Three rounds, one a slow outlier; `Hud` ran in all of them.
    #[test]
    fn the_median_of_each_number_counts() {
        let round = |frame: f64, hud: f64| {
            format!("# cpu: X, 8 threads\nsection,mean_us,p50_us\nHud,{hud},1\nFrame,{frame},2\n")
        };
        let reports = [round(10.5, 3.0), round(99.0, 4.0), round(11.0, 5.0)];
        assert_eq!(
            medians(&reports),
            "section,mean_us,p50_us\nHud,4,1\nFrame,11,2\n"
        );
    }

    /// The program takes every case's arguments.
    #[test]
    fn every_case_can_start() {
        for case in cases() {
            let arguments = ["open-pod", "--bench", "a.csv"]
                .iter()
                .chain(&case.arguments);
            let parsed = Cli::try_parse_from(arguments);
            assert!(parsed.is_ok(), "{}: {:?}", case.name, parsed.err());
        }
    }
}
