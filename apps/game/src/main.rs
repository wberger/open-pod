// SPDX-License-Identifier: GPL-3.0-or-later
//! POD, rebuilt. First step: drive a car around a track with the original physics.

mod audio;
mod bench;
mod carry;
mod championship_files;
mod cheats;
mod cinema;
mod cli;
mod clipboard;
mod correction;
mod countdown;
mod cross_fade;
mod demo;
mod demo_director;
mod display;
#[cfg(test)]
mod fixtures;
mod frame_stats;
mod ghosts;
#[cfg(windows)]
mod gpu;
mod gpu_timer;
mod grid;
mod headlights;
mod hud;
mod human;
mod import;
mod input;
mod keep_awake;
mod look;
mod menu_views;
mod menus;
mod music;
mod net;
mod net_entrants;
mod net_meet;
mod net_race;
mod net_start;
mod net_stats;
mod pads;
mod race_loop;
mod race_render;
mod race_start;
mod rear_view;
mod rivals;
mod rumble;
mod session;
mod setup_wizard;
mod speakers;
mod track_audio;
mod trails;
mod viewer;

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use open_pod_data::{
    DirSource, GameData, Language, SAVE_DIR_ENV, SETTINGS_FILE, TrackDirection, data_dir_of,
    locate_data_dir, locate_save_dir,
};
use open_pod_formats::car::CarSettings;
use open_pod_menu::CarFinish;
use open_pod_menu::{Antialiasing, GhostChoice, Outcome, RaceResults, Resolution, Split};
use open_pod_physics::{DamageMode, Difficulty, Gearbox, RunKind};
use raylib::prelude::*;

use crate::cheats::RaceCheats;
use crate::cinema::{Cinema, Ending};
use crate::cli::Cli;
use crate::display::Display;
use crate::menus::Menus;
use crate::music::Playback;
use crate::pads::Pads;
use crate::race_loop::{Peripherals, run_race};
use crate::race_render::chrome_variant;
use crate::setup_wizard::Setup;
use crate::speakers::Speakers;

/// Microseconds in a second.
const MICROS_PER_SECOND: u64 = 1_000_000;

/// A race, or the setup screen's test drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RaceMode {
    Race,
    /// No countdown; Escape ends it.
    TestDrive,
}

/// What Escape does in a race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Escape {
    /// The pause menu.
    Pause,
    /// Back to the menus at once.
    Leave,
    /// The race is over: its results.
    Finish,
}

/// Players on a split screen.
const SPLIT_PLAYERS: u8 = 2;

/// The track without `--track` or a last one taken.
pub(crate) const DEFAULT_TRACK: &str = "BELTANE";
/// `--race`'s car unless one is kept: the race list's first as shipped (`VOITURES.BIN`).
const DEFAULT_CAR: &str = "GAMMA";

/// A race to run: what the menus or the command line chose.
pub(crate) struct RaceSetup {
    pub(crate) mode: RaceMode,
    pub(crate) kind: RunKind,
    /// The ghosts a Time Attack run races.
    pub(crate) ghosts: GhostChoice,
    /// The track's file stem.
    pub(crate) track: String,
    /// Its direction: as built, or mirrored.
    pub(crate) direction: TrackDirection,
    /// The car's file stem.
    pub(crate) car: String,
    /// The car's settings; `None` for its file's.
    pub(crate) settings: Option<CarSettings>,
    pub(crate) gearbox: Gearbox,
    pub(crate) difficulty: Difficulty,
    /// As set: the difficulty may override it.
    pub(crate) damage: DamageMode,
    /// Computer drivers wanted.
    pub(crate) opponents: u8,
    pub(crate) laps: u8,
    /// The player's name: with two players taking turns, the driver's.
    pub(crate) player: String,
    /// The HUD's language.
    pub(crate) language: Language,
    /// The camera the race starts with.
    pub(crate) camera: open_pod_physics::CameraMode,
    /// One player, or two taking turns.
    pub(crate) players: open_pod_hud::Players,
    /// Player 2 in split screen.
    pub(crate) second: Option<SecondPlayer>,
    /// How two players' views share the screen.
    pub(crate) split: Split,
    /// The split screen's cameras to start with, by view.
    pub(crate) split_cameras: [open_pod_physics::CameraMode; 2],
    /// A championship race, which carries the cars' damage.
    pub(crate) championship: Option<open_pod_menu::ChampionshipRace>,
    /// The race's assets and look.
    pub(crate) style: open_pod_menu::Style,
    /// Player 1's car's look: chromed by `DURAL`.
    pub(crate) finish: CarFinish,
    /// A network race's humans, every machine's.
    pub(crate) network: Option<net_start::NetSeats>,
    /// Whether the players' gamepads rumble.
    pub(crate) rumble: open_pod_menu::Rumble,
}

/// A human's part of a race: name, car and how it is set up.
pub(crate) struct Racer<'s> {
    pub(crate) name: &'s str,
    /// The car's file stem.
    pub(crate) car: &'s str,
    /// The car's settings; `None` for its file's.
    pub(crate) settings: Option<CarSettings>,
    pub(crate) gearbox: Gearbox,
}

/// Player 2's choice in split screen.
pub(crate) struct SecondPlayer {
    pub(crate) name: String,
    /// The car's file stem.
    pub(crate) car: String,
    /// The car's settings; `None` for its file's.
    pub(crate) settings: Option<CarSettings>,
    pub(crate) gearbox: Gearbox,
}

impl RaceSetup {
    /// The race the command line describes.
    fn from_cli(cli: &Cli, settings: &open_pod_menu::Settings) -> Self {
        Self {
            mode: RaceMode::Race,
            kind: RunKind::Race,
            ghosts: GhostChoice::None,
            player: settings.players[0].clone(),
            language: settings.language,
            camera: settings.camera,
            players: open_pod_hud::Players::One,
            second: (cli.players == SPLIT_PLAYERS).then(|| SecondPlayer {
                name: settings.players[1].clone(),
                car: settings
                    .car
                    .clone()
                    .unwrap_or_else(|| DEFAULT_CAR.to_owned()),
                settings: None,
                gearbox: Gearbox::Automatic,
            }),
            split: settings.split,
            split_cameras: settings.split_cameras,
            championship: None,
            finish: CarFinish::Plain,
            network: None,
            style: settings.graphics.style,
            rumble: settings.rumble,
            track: settings
                .track
                .clone()
                .unwrap_or_else(|| DEFAULT_TRACK.to_owned()),
            direction: TrackDirection::from(cli.direction),
            car: settings
                .car
                .clone()
                .unwrap_or_else(|| DEFAULT_CAR.to_owned()),
            settings: None,
            gearbox: Gearbox::Automatic,
            difficulty: settings.difficulty,
            damage: settings.damage,
            opponents: settings.opponents,
            laps: cli.laps,
        }
    }

    /// The humans, by racer: a network race's every machine's, else player 1 and 2.
    /// A session's humans' roster slots; none alone.
    fn slots(&self) -> &[u8] {
        self.network
            .as_ref()
            .map_or(&[][..], |network| &network.slots)
    }

    pub(crate) fn racers(&self) -> Vec<Racer<'_>> {
        if let Some(network) = &self.network {
            let racers = network.racers.iter().map(|racer| Racer {
                name: &racer.name,
                car: &racer.car,
                settings: Some(racer.settings),
                gearbox: racer.gearbox,
            });
            return racers.collect();
        }
        let first = Racer {
            name: &self.player,
            car: &self.car,
            settings: self.settings,
            gearbox: self.gearbox,
        };
        let second = self.second.as_ref().map(|second| Racer {
            name: &second.name,
            car: &second.car,
            settings: second.settings,
            gearbox: second.gearbox,
        });
        std::iter::once(first).chain(second).collect()
    }

    /// The race loop sets "over" instead of pausing in a test drive and in free practice.
    fn on_escape(&self) -> Escape {
        match (self.mode, self.kind) {
            (RaceMode::TestDrive, _) => Escape::Leave,
            (RaceMode::Race, RunKind::FreePractice) => Escape::Finish,
            (RaceMode::Race, RunKind::Race | RunKind::TimeAttack) => Escape::Pause,
        }
    }
}

/// How a race ended.
#[derive(Clone, Debug, PartialEq, Eq)]
enum RaceEnd {
    /// Run to its end: the results.
    Finished(Box<RaceResults>),
    /// Given up: left early.
    Left,
    /// The game quit from the pause.
    Quit,
    /// The window closed, or the test drive is over.
    Closed,
}

/// Why the game can't start without its data.
const NO_DATA: &str = "POD data directory not found: choose the game's folder, put the game beside DATA, pass --data or set OPEN_POD_DATA_DIR";
/// Said when the player leaves the setup wizard.
const NO_DATA_HINT: &str = "no POD data: put open-pod beside the game's DATA, or start it again and choose the game's folder or disc image";

/// Where the game's `DATA` came from.
enum DataDir {
    /// `--data`, the variable, beside the program, or kept in `settings.toml`.
    Found(PathBuf),
    /// Chosen in the setup wizard: to be kept in `settings.toml`.
    Chosen(PathBuf),
}

/// The game's `DATA` without asking: `--data`, else found, else kept in `settings`, the
/// settings file's text.
fn found_data_dir(cli: &Cli, settings: Option<&str>) -> Result<Option<PathBuf>> {
    if let Some(data) = locate_data_dir(cli.data.as_deref()) {
        return Ok(Some(data));
    }
    if cli.data.is_some() {
        anyhow::bail!(NO_DATA);
    }

    Ok(settings
        .and_then(open_pod_menu::data_dir_in_settings)
        .and_then(|path| data_dir_of(&path)))
}

/// The window, at its size until the settings are applied.
fn open_window(antialiasing: Antialiasing) -> (RaylibHandle, RaylibThread) {
    let mut builder = raylib::init();
    builder
        .size(WIDTH as i32, HEIGHT as i32)
        .title("open-pod")
        .resizable()
        .log_level(TraceLogLevel::LOG_WARNING);
    if antialiasing == Antialiasing::Msaa4 {
        builder.msaa_4x();
    }
    let (mut rl, thread) = builder.build();
    // Escape is the menus' and the race's, not the window's.
    rl.set_exit_key(None);
    (rl, thread)
}

/// The game's data, saving into `saves` if there is a save folder.
fn game_data(root: PathBuf, saves: Option<PathBuf>) -> GameData<DirSource> {
    let data = GameData::new(DirSource::new(root));
    let Some(saves) = saves else {
        log::warn!("no save folder: pass --save-dir or set {SAVE_DIR_ENV}; nothing is saved");
        return data;
    };
    log::info!("saving to {}", saves.display());
    data.with_saves(DirSource::new(saves))
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();

    let saves = locate_save_dir(cli.save_dir.as_deref());
    let settings_text = (saves.as_deref())
        .and_then(|saves| std::fs::read_to_string(saves.join(SETTINGS_FILE)).ok());
    let found = found_data_dir(&cli, settings_text.as_deref())?;

    // MSAA is the window's, chosen as it opens: a change in the settings waits for a restart.
    let antialiasing = (settings_text.as_deref()).map_or_else(
        Antialiasing::default,
        open_pod_menu::antialiasing_in_settings,
    );
    let (mut rl, thread) = open_window(antialiasing);
    // Until the end: pads don't keep the desktop awake.
    let _awake = keep_awake::hold();
    let mut pads = Pads::start();

    // Without the data, or asked to import, the setup wizard gets it.
    let data_dir = match (found, cli.import.as_deref()) {
        (Some(path), None) => DataDir::Found(path),
        (_, import) => match setup_wizard::run(&mut rl, &thread, &mut pads, import) {
            Setup::Data(path) => DataDir::Chosen(path),
            Setup::Quit => {
                log::info!("{NO_DATA_HINT}");
                return Ok(());
            }
        },
    };
    // No system pointer: the menus draw their glove, the race none.
    rl.hide_cursor();

    let root = match &data_dir {
        DataDir::Found(path) | DataDir::Chosen(path) => path.clone(),
    };
    if let Some(results) = &cli.bench_suite {
        return bench::suite::run(&root, results);
    }
    let data = game_data(root, saves);

    let music = match cli.music {
        Playback::On => data.music_path(),
        Playback::Off => None,
    };
    if let Some(path) = &music {
        log::info!("music: {}", path.display());
    }
    let speakers = Speakers::start(music);
    let mut peripherals = Peripherals {
        speakers: &speakers,
        pads: &mut pads,
        display: Display::new(&cli, Resolution::new(WIDTH, HEIGHT)),
        cheats: RaceCheats::default(),
    };
    let mut settings = menus::settings(&data, &cli, &speakers)?;
    if let DataDir::Chosen(path) = data_dir {
        settings.data = Some(path);
    }
    menus::save_settings(&data, &settings);
    peripherals.display.apply(&mut rl, &settings.graphics);
    speakers.output_settings().set(settings.sound);
    if let Some(views) = cli.demo {
        let race = RaceSetup::from_cli(&cli, &settings);
        let screen = match views {
            1 => open_pod_physics::Views::Single,
            _ => open_pod_physics::Views::Split,
        };
        let setup = demo::DemoSetup::from_race(&race, screen);
        let end = demo::run_demo(&mut rl, &thread, &data, &cli, &setup, &mut peripherals)?;
        log::info!("demo: {end:?}");
        return Ok(());
    }
    if cli.race || cli.drive_ticks.is_some() {
        let mut setup = RaceSetup::from_cli(&cli, &settings);
        if cli.bench_net.is_some() {
            setup.network = Some(bench::net::seats(&setup, &data)?);
        }
        run_race(
            &mut rl,
            &thread,
            &data,
            &cli,
            &setup,
            &mut peripherals,
            None,
        )?;
        return Ok(());
    }
    let cinema = Cinema::new(&data, &speakers, settings.language);
    if let Some(scene) = cli.bench_menu {
        settings.graphics.cars = scene.cars().unwrap_or(settings.graphics.cars);
    } else if cinema.start(&mut rl, &thread, peripherals.pads, settings.intro.into())?
        == Ending::Closed
    {
        return Ok(());
    }
    let mut menus = Menus::load(
        &mut rl,
        &thread,
        &data,
        &cli,
        settings,
        &speakers,
        antialiasing,
    )?
    .with_cinema(cinema);
    play(&mut rl, &thread, &data, &cli, &mut menus, &mut peripherals)
}

/// The menus and what they start, until the game quits or the window closes.
fn play(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    cli: &Cli,
    menus: &mut Menus,
    peripherals: &mut Peripherals<'_>,
) -> Result<()> {
    loop {
        let choice = match menus.run(rl, thread, data, peripherals)? {
            Some(Outcome::Race(choice)) => choice,
            Some(Outcome::Demo(choice)) => {
                let shown = demo::from_menus(rl, thread, data, cli, menus, choice, peripherals);
                if shown == demo::DemoEnd::Closed {
                    break;
                }
                continue;
            }
            _ => break,
        };
        let mut setup = menus.race_setup(&choice);
        menus.seat_network(&mut setup);
        match run_race(rl, thread, data, cli, &setup, peripherals, Some(menus))? {
            RaceEnd::Finished(mut results) => {
                if setup.network.is_some() && setup.championship.is_some() {
                    menus.renumber(&mut results);
                }
                menus.after_race(Some(*results));
            }
            RaceEnd::Left => {
                menus.after_race(None);
                // The others race on without this machine: the host retires its humans.
                if setup.network.is_some() {
                    menus.quit_session();
                }
            }
            RaceEnd::Quit | RaceEnd::Closed => break,
        }
    }
    Ok(())
}

/// The window's size until the settings are applied.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn setup(mode: RaceMode, kind: RunKind) -> RaceSetup {
        RaceSetup {
            mode,
            kind,
            ghosts: GhostChoice::None,
            direction: TrackDirection::Forward,
            track: String::new(),
            car: String::new(),
            settings: None,
            gearbox: Gearbox::Automatic,
            difficulty: Difficulty::Normal,
            damage: DamageMode::Off,
            opponents: 0,
            laps: 1,
            player: String::new(),
            language: Language::English,
            camera: open_pod_physics::CameraMode::ChaseFar,
            players: open_pod_hud::Players::One,
            second: None,
            split: Split::Horizontal,
            split_cameras: [open_pod_physics::CameraMode::SplitNear; 2],
            championship: None,
            finish: CarFinish::Plain,
            network: None,
            style: open_pod_menu::Style::Voodoo,
            rumble: open_pod_menu::Rumble::On,
        }
    }

    /// Escape pauses a race and a Time Attack run; a test drive it ends, back to the setup screen;
    /// free practice it finishes, for the results.
    #[test]
    fn escape_pauses_a_race_and_ends_a_test_drive() {
        assert_eq!(
            setup(RaceMode::Race, RunKind::Race).on_escape(),
            Escape::Pause
        );
        let attack = setup(RaceMode::Race, RunKind::TimeAttack);
        assert_eq!(attack.on_escape(), Escape::Pause);
        let drive = setup(RaceMode::TestDrive, RunKind::Race);
        assert_eq!(drive.on_escape(), Escape::Leave);
        let free = setup(RaceMode::Race, RunKind::FreePractice);
        assert_eq!(free.on_escape(), Escape::Finish);
    }
}
