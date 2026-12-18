// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use open_pod_formats::track::TrackDirection;
use open_pod_physics::Difficulty;

use crate::bench::menu::MenuScene;
use crate::bench::net::NetScene;
use crate::cinema::Intro;
use crate::music::Playback;

/// POD, rebuilt: drive a car around a track with the original physics.
#[derive(Debug, Parser)]
#[command(version, about)]
#[command(group(clap::ArgGroup::new("benched").args(["drive_ticks", "bench_menu"])))]
pub(crate) struct Cli {
    // Plain help string instead of a doc comment: clap prints it verbatim, so no Markdown.
    #[arg(
        long,
        value_name = "DIR",
        help = "The game's DATA directory [default: $OPEN_POD_DATA_DIR, else DATA beside the program or in the current directory, else the folder chosen before, else the setup wizard]"
    )]
    pub(crate) data: Option<PathBuf>,

    /// Imports a POD disc's image (its cue sheet) or GOG's installer (`setup_pod_….exe`) into a
    /// folder the setup wizard asks for.
    #[arg(long, value_name = "FILE")]
    pub(crate) import: Option<PathBuf>,

    #[arg(
        long,
        value_name = "DIR",
        help = "The folder for settings and saves [default: $OPEN_POD_SAVE_DIR, or open-pod in the system's data folder]"
    )]
    pub(crate) save_dir: Option<PathBuf>,

    /// Skip the menus: race at once with the options below.
    #[arg(long)]
    pub(crate) race: bool,

    /// Track, by file name; with the menus, the one first chosen [default: the last one taken,
    /// else BELTANE].
    #[arg(long, value_name = "NAME")]
    pub(crate) track: Option<String>,

    /// Car, by file name; with the menus, the one first chosen [default: settings.toml's, else
    /// the race list's first].
    #[arg(long, value_name = "NAME")]
    pub(crate) car: Option<String>,

    /// Difficulty: sets how fast the cars are [default: settings.toml's, else easy].
    #[arg(long, value_enum)]
    pub(crate) difficulty: Option<Level>,

    /// Language of the texts, images and films; English counts in mph, the others in km/h
    /// [default: settings.toml's, else the system's, else en, else the first installed].
    #[arg(long, value_enum)]
    pub(crate) language: Option<HudLanguage>,

    /// Damage: off, global (every hit spread over the car) or local (only where it hits). As
    /// in the game, normal and hard difficulty turn off into local, and hard global into local
    /// [default: settings.toml's, else off].
    #[arg(long, value_enum)]
    pub(crate) damage: Option<DamageSetting>,

    /// Computer drivers, at most the track's and the grid's: the competitors of the difficulty in
    /// their file's order [default: settings.toml's, else 7].
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=7))]
    pub(crate) opponents: Option<u8>,
    /// With `--race`: the track as built, or mirrored (its reverse block, the other way round).
    #[arg(long, value_enum, default_value_t = Way::Forward)]
    pub(crate) direction: Way,

    /// With `--race`: players on the screen; two split it, player 2 driving the same car with
    /// player 2's controls.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=2))]
    pub(crate) players: u8,

    /// Laps of the race.
    #[arg(long, default_value_t = open_pod_physics::DEFAULT_LAPS, value_parser = clap::value_parser!(u8).range(1..=9))]
    pub(crate) laps: u8,

    /// Frame limit; 0 means none. Physics does not depend on it.
    #[arg(long, value_name = "HZ", default_value_t = 0)]
    pub(crate) fps: u32,

    /// The intro after the logo at start; skipped as with `PlayIntroAtStart=0` [default:
    /// settings.toml's, else shown].
    #[arg(long, value_enum)]
    pub(crate) intro: Option<Intro>,

    /// The race music: GOG's `Track02.mp3` (or `.wav`, or a disc image's `.flac`) beside `DATA`, for
    /// the CD's track 2.
    #[arg(long, value_enum, default_value_t = Playback::On)]
    pub(crate) music: Playback,

    /// Do not wait for the display's refresh.
    #[arg(long)]
    pub(crate) no_vsync: bool,

    /// Testing: log where the frames' time goes (update, draw, present), once a second.
    #[arg(long, value_enum, default_value_t = crate::frame_stats::Timing::Off)]
    pub(crate) frame_stats: crate::frame_stats::Timing,

    /// Testing: each race frame's times, ticks and interpolation, appended to this CSV file.
    #[arg(long, value_name = "FILE")]
    pub(crate) frame_log: Option<PathBuf>,

    /// Testing: the attract cycle's demo race on --track, with this many views; any key ends it.
    #[arg(long, value_name = "VIEWS", value_parser = clap::value_parser!(u8).range(1..=2))]
    pub(crate) demo: Option<u8>,

    /// Testing: a computer driver drives the player's car along the driving line.
    #[arg(long)]
    pub(crate) autopilot: bool,

    /// Testing: hold the throttle until this tick, log the time taken, then quit.
    #[arg(long, value_name = "TICKS")]
    pub(crate) drive_ticks: Option<u32>,

    /// Testing: open this menu at once; with --screenshot, save its first frames' picture and
    /// quit.
    #[arg(long, value_name = "ID")]
    pub(crate) menu: Option<i32>,

    /// Testing: with --drive-ticks or --menu, save the last frame to this PNG file.
    #[arg(long, value_name = "FILE")]
    pub(crate) screenshot: Option<PathBuf>,

    /// Testing: with --drive-ticks and --screenshot, also save a frame every this many ticks,
    /// numbered by tick: `shot.png` gives `shot-000300.png`, ….
    #[arg(long, value_name = "TICKS", requires = "screenshot")]
    pub(crate) screenshot_every: Option<u32>,

    /// Testing: with --drive-ticks or --bench-menu, every frame stands for the same time; each
    /// section's time per frame written to this file.
    #[arg(long, value_name = "FILE", requires = "benched")]
    pub(crate) bench: Option<PathBuf>,

    /// Testing: with --bench, this menu, played by itself.
    #[arg(long, value_name = "SCENE", value_enum, requires = "bench")]
    pub(crate) bench_menu: Option<MenuScene>,

    /// Testing: with --bench and --drive-ticks, a network race against another human played here,
    /// whose inputs come late.
    #[arg(long, value_name = "SCENE", value_enum, requires_all = ["bench", "drive_ticks"], conflicts_with = "bench_menu")]
    pub(crate) bench_net: Option<NetScene>,

    /// Testing: run every benchmark, one after the other, and write the results to this folder.
    #[arg(long, value_name = "DIR")]
    pub(crate) bench_suite: Option<PathBuf>,

    /// Testing: draw the race without its HUD, e.g. for clean screenshots.
    #[arg(long, value_enum, default_value_t = HudVisibility::Shown)]
    pub(crate) hud: HudVisibility,
}

/// The `--hud` choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum HudVisibility {
    Shown,
    Hidden,
}

/// The `--difficulty` values.
/// The `--direction` choices.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Way {
    Forward,
    Mirrored,
}

impl From<Way> for TrackDirection {
    fn from(way: Way) -> Self {
        match way {
            Way::Forward => Self::Forward,
            Way::Mirrored => Self::Mirrored,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(crate) enum Level {
    Easy,
    Normal,
    Hard,
}

impl From<Level> for Difficulty {
    fn from(level: Level) -> Self {
        match level {
            Level::Easy => Self::Easy,
            Level::Normal => Self::Normal,
            Level::Hard => Self::Hard,
        }
    }
}

/// The languages with texts on the CD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum HudLanguage {
    /// English.
    En,
    /// French.
    Fr,
    /// German.
    De,
    /// Spanish.
    Es,
    /// Italian.
    It,
}

impl From<HudLanguage> for open_pod_data::Language {
    fn from(language: HudLanguage) -> Self {
        match language {
            HudLanguage::En => Self::English,
            HudLanguage::Fr => Self::French,
            HudLanguage::De => Self::German,
            HudLanguage::Es => Self::Spanish,
            HudLanguage::It => Self::Italian,
        }
    }
}

/// The damage setting (`Damage` in `Ubi.ini`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum DamageSetting {
    /// No damage, on easy only.
    Off,
    /// Every hit spread over all six zones.
    Global,
    /// Only the zones that hit.
    Local,
}

impl From<DamageSetting> for open_pod_physics::DamageMode {
    fn from(setting: DamageSetting) -> Self {
        match setting {
            DamageSetting::Off => Self::Off,
            DamageSetting::Global => Self::Global,
            DamageSetting::Local => Self::Local,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_is_shown_unless_hidden() {
        let shown = Cli::try_parse_from(["open-pod"]).unwrap();
        let hidden = Cli::try_parse_from(["open-pod", "--hud", "hidden"]).unwrap();
        assert_eq!(shown.hud, HudVisibility::Shown);
        assert_eq!(hidden.hud, HudVisibility::Hidden);
    }

    #[test]
    fn a_benchmark_needs_its_scene() {
        let parse = |arguments: &str| {
            let words = std::iter::once("open-pod").chain(arguments.split(' '));
            Cli::try_parse_from(words).is_ok()
        };
        assert!(!parse("--bench a.csv"));
        assert!(!parse("--bench-menu lobby"));
        assert!(!parse("--bench a.csv --bench-menu lobby --bench-net worst"));
        assert!(parse("--bench a.csv --bench-menu lobby"));
        assert!(parse("--bench a.csv --drive-ticks 9"));
        assert!(parse("--bench a.csv --drive-ticks 9 --bench-net worst"));
    }

    #[test]
    fn screenshot_every_needs_a_screenshot() {
        assert!(Cli::try_parse_from(["open-pod", "--screenshot-every", "30"]).is_err());
        let cli = Cli::try_parse_from([
            "open-pod",
            "--screenshot",
            "a.png",
            "--screenshot-every",
            "30",
        ])
        .unwrap();
        assert_eq!(cli.screenshot_every, Some(30));
    }
}
