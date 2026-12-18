// SPDX-License-Identifier: GPL-3.0-or-later
//! A race from its loading screen to its end: the frame loop, the codes typed, the pause,
//! the records saved.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use open_pod_data::{DirSource, GameData, TrackRef};
use open_pod_formats::car::CarSettings;
use open_pod_formats::records::Records;
use open_pod_formats::sequence::Sequence;
use open_pod_formats::track::{Competitor, Track};
use open_pod_frame::ScreenLayout;
use open_pod_hud::ModeWord;
use open_pod_input::{Bindings, Player as InputPlayer};
use open_pod_menu::CarFinish;
use open_pod_menu::codes::Code;
use open_pod_menu::{LoadingBar, Outcome, Rumble, Split};
use open_pod_physics::{DamageMode, Input, RunKind};
use raylib::prelude::*;

use crate::Racer;
use crate::bench::net::Remote;
use crate::bench::{self, Section};
use crate::cheats::{RaceCheats, Screenshots};
use crate::cli::Cli;
use crate::display::Display;
use crate::frame_stats::{FrameStats, Phase, RaceStep, Scene};
use crate::headlights::Headlights;
use crate::hud::GameHud;
use crate::human::Driving;
use crate::menus::Loading;
use crate::menus::Menus;
use crate::net_race::{Certainty, NetRace};
use crate::net_stats::Rollbacks;
use crate::pads::Pads;
use crate::race_render::{Cars, RaceRenderer, chrome_variant};
use crate::race_start::{
    Play, Player, RaceAssets, Run, load_audio, load_rivals, simulation_style, start_session_on,
};
use crate::rear_view::RearView;
use crate::session::{PLAYER, RecordsLock, Session, ViewSwitch};
use crate::speakers::{RaceSound, Speakers};
use crate::track_audio::TrackSounds;
use crate::{
    Escape, RaceEnd, RaceMode, RaceSetup, ghosts, grid, hud, input, menus, net_race, race_render,
    race_start,
};

/// What lasts beside the window from race to race: the sound out, the pads in, what the
/// typed codes left.
pub(crate) struct Peripherals<'a> {
    pub(crate) speakers: &'a Speakers,
    pub(crate) pads: &'a mut Pads,
    /// The window, which follows the graphics options.
    pub(crate) display: Display,
    pub(crate) cheats: RaceCheats,
}

/// What the race codes act on.
struct CodeTargets<'r> {
    setup: &'r RaceSetup,
    session: &'r mut Session,
    hud: &'r mut GameHud,
    rear: &'r mut RearView,
    headlights: &'r mut Headlights,
}

/// Which typed codes a race takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionCodes {
    All,
    /// A network race's: those changing this machine's view only; the others would change
    /// one machine's race alone.
    ViewOnly,
}

/// The typed codes, not in a test drive: the racer one of the race's, `CHAMP` only in a
/// championship (game mode bit 2); the mirror, the map and the names with one view only.
fn cheat(
    rl: &mut RaylibHandle,
    cheats: &mut RaceCheats,
    race: CodeTargets<'_>,
    mut menus: Option<&mut Menus>,
    taken: SessionCodes,
) {
    let mut codes = cheats.read(rl);
    if taken == SessionCodes::ViewOnly {
        codes.retain(|code| code.in_session());
    }
    let CodeTargets {
        setup,
        session,
        hud,
        rear,
        headlights,
    } = race;
    if setup.mode == RaceMode::TestDrive {
        return;
    }
    let racers = session.cars.len();
    let alone = session.viewers.len() == 1;
    for code in codes {
        match code {
            Code::Race(racer) if racer < racers => session.win_race(racer),
            Code::Championship(racer) if racer < racers && setup.championship.is_some() => {
                if let Some(menus) = menus.as_deref_mut() {
                    menus.make_last_championship_race();
                    session.win_race(racer);
                }
            }
            Code::Headlights(racer) => headlights.toggle(racer),
            Code::Debug => {
                cheats.debug = open_pod_hud::DebugKeys::On;
                hud.enable_debug();
            }
            Code::Wreck => session.wreck_all(),
            Code::Repair => session.mend_all(),
            Code::Collisions => session.toggle_collisions(),
            Code::Screenshots => cheats.screenshots = Screenshots::On,
            Code::Mirror if alone => rear.toggle(),
            Code::Map if alone => {
                let mode = cheats.toggle_map();
                hud.set_map_mode(mode);
            }
            Code::Labels if alone => cheats.toggle_labels(),
            _ => {}
        }
    }
}

/// How the race is left this frame, if it is: the end countdown run out leaves it for the results,
/// the computer drivers raced to the line first, with the track's records and this race's
/// finishers, as does Escape in free practice; Escape otherwise early. A pad's Start is Escape. A
/// network race's end counts only when certain.
fn leaving(
    rl: &RaylibHandle,
    pads: &Pads,
    session: &mut Session,
    setup: &RaceSetup,
    certainty: Certainty,
) -> Option<RaceEnd> {
    let escape = rl.is_key_pressed(KeyboardKey::KEY_ESCAPE) || pads.start_pressed();
    let over = session.race_over() && certainty == Certainty::Certain;
    if over {
        session.finish_rivals();
    }
    if over || (escape && setup.on_escape() == Escape::Finish) {
        return Some(RaceEnd::Finished(Box::new(session.results())));
    }
    escape.then_some(RaceEnd::Left)
}

/// The pause: the race's sound holds while the pause menu runs, which clicks; `None` to go on
/// racing.
fn pause(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    menus: &mut Menus,
    peripherals: &mut Peripherals<'_>,
) -> Result<Option<RaceEnd>> {
    let speakers = peripherals.speakers;
    speakers.set_race(RaceSound::Held);
    let outcome = menus.pause(rl, thread, data, peripherals)?;
    speakers.set_race(RaceSound::Playing);
    Ok(match outcome {
        Some(Outcome::Resume | Outcome::Race(_) | Outcome::Demo(_)) => None,
        Some(Outcome::EndRace) => Some(RaceEnd::Left),
        Some(Outcome::Quit) => Some(RaceEnd::Quit),
        None => Some(RaceEnd::Closed),
    })
}

/// `--screenshot-every`: the tick to save a frame for, once per multiple reached.
pub(crate) fn series_tick(cli: &Cli, ticks: u32, last: &mut u32) -> Option<u32> {
    let every = cli.screenshot_every.filter(|&every| every > 0)?;
    let tick = ticks / every * every;
    (tick > *last).then(|| {
        *last = tick;
        tick
    })
}

/// A series frame's file: `shot.png` at tick 300 gives `shot-000300.png`.
pub(crate) fn numbered_shot(path: &Path, tick: u32) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{stem}-{tick:06}.png"))
}

/// The test drive (`--drive-ticks`) is over: logs its pace and saves the screenshot.
pub(crate) fn test_drive_over(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    cli: &Cli,
    session: &Session,
    started: Instant,
) -> Result<bool> {
    let Some(limit) = cli.drive_ticks.filter(|&limit| session.ticks >= limit) else {
        return Ok(false);
    };
    let seconds = started.elapsed().as_secs_f32();
    log::info!(
        "{} ticks of {limit} in {seconds:.3} s, {:.1} ticks/s, {:.0} km/h, gear {}",
        session.ticks,
        session.ticks as f32 / seconds,
        session.speed_kmh(),
        session.gear_name(),
    );
    if let Some(path) = &cli.screenshot {
        save_screenshot(rl, thread, path)?;
    }
    Ok(true)
}

/// The session's drivers: the player's name, one player or two in turn; in a championship the cars
/// take the damage carried over, and their cars and grid are kept for a save.
fn seat_drivers(
    session: &mut Session,
    setup: &RaceSetup,
    rival_cars: &[usize],
    menus: Option<&mut Menus>,
) {
    let racers = setup.racers();
    for (human, racer) in session.humans.iter_mut().zip(&racers) {
        racer.name.clone_into(&mut human.name);
    }
    session.players = setup.players;
    if let (Some(race), Some(menus)) = (setup.championship, menus) {
        let human_cars: Vec<&str> = racers.iter().map(|racer| racer.car).collect();
        let cars = menus::GridCars {
            humans: &human_cars,
            rivals: rival_cars,
        };
        menus.start_championship_race(race, session, cars, setup.slots());
    }
}

/// What a race runs in: the window, the files, the command line, the race's setup, what
/// lasts beside it, and the menus when it was started from them.
struct RaceHost<'h, 'p> {
    rl: &'h mut RaylibHandle,
    thread: &'h RaylibThread,
    data: &'h GameData<DirSource>,
    cli: &'h Cli,
    setup: &'h RaceSetup,
    peripherals: &'h mut Peripherals<'p>,
    menus: Option<&'h mut Menus>,
}

/// The computer drivers with their cars.
type Rivals<'a> = [(&'a Competitor, open_pod_formats::car::Car)];

/// What each start of a race is built from: Ctrl+Y starts again from here.
struct Lineup<'a> {
    /// The look's track, and the one simulated: a session's the 3dfx files' (`simulation_style`).
    track: &'a Track,
    sim_track: &'a Track,
    track_id: &'a str,
    course: TrackRef<'a>,
    /// The humans' cars, as shown and as simulated.
    humans: &'a [open_pod_formats::car::Car],
    sim_humans: &'a [open_pod_formats::car::Car],
    /// The computer drivers, as shown and as simulated, and their car slots.
    rivals: &'a Rivals<'a>,
    sim_rivals: &'a Rivals<'a>,
    rival_cars: &'a [usize],
    ghost_runs: &'a [(Sequence, open_pod_formats::car::Car)],
    racers: &'a [Racer<'a>],
    damage: DamageMode,
    mode: ModeWord,
    /// The humans shown here: every one, but in a network race this machine's.
    views: usize,
}

/// Why a race's frames stopped.
enum Stop {
    End(RaceEnd),
    /// Ctrl+Y: the race starts again.
    Restart,
}

/// Runs a race until it ends, is left or the window closes. With the menus, Escape pauses;
/// without, it leaves.
///
/// ```text
/// load files, upload graphics ─▶ RaceLoop::start ─▶ RaceLoop::run ─▶ end_race
///                                      ▲                  │ Ctrl+Y
///                                      └──────────────────┘
/// ```
pub(crate) fn run_race(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    cli: &Cli,
    setup: &RaceSetup,
    peripherals: &mut Peripherals<'_>,
    mut menus: Option<&mut Menus>,
) -> Result<RaceEnd> {
    // The loading screen while the race loads: a step of its bar after each part, the last two
    // in `RaceLoop::start`.
    let mut loading = match menus.as_deref_mut() {
        Some(menus) => Some(menus.open_loading(rl, thread, data)?),
        None => None,
    };
    let mut step = |rl: &mut RaylibHandle, menus: &mut Option<&mut Menus>, part| {
        step_loading(rl, thread, menus.as_deref_mut(), loading.as_mut(), part);
    };
    let RaceAssets {
        track_entry,
        direction,
        track,
        mut human_data,
        ghost_runs,
    } = RaceAssets::load(data, setup, setup.style)?;
    // `DURAL` welded the chromed car's normals, for its light as for its chrome.
    if setup.finish == CarFinish::Chrome {
        open_pod_mesh::chrome::weld_normals(&mut human_data[PLAYER].models);
    }
    step(rl, &mut menus, LoadingPart::TrackAndCars);
    let difficulty = setup.difficulty;
    let racers = setup.racers();
    let human_cars: Vec<&str> = racers.iter().map(|racer| racer.car).collect();
    let wanted = setup.opponents.into();
    let (rivals, rival_cars) =
        load_rivals(data, setup.style, &track, difficulty, &human_cars, wanted)?;
    step(rl, &mut menus, LoadingPart::Rivals);
    let simulated = (simulation_style(setup))
        .map(|style| RaceAssets::load(data, setup, style))
        .transpose()?;
    let simulated_rivals = (simulated.as_ref())
        .map(|assets| {
            let style = open_pod_menu::Style::Voodoo;
            load_rivals(data, style, &assets.track, difficulty, &human_cars, wanted)
        })
        .transpose()?;
    step(rl, &mut menus, LoadingPart::Simulation);
    let (sim_track, sim_humans, sim_rivals) = match (&simulated, &simulated_rivals) {
        (Some(assets), Some((rivals, _))) => (&assets.track, &assets.human_data, rivals),
        _ => (&track, &human_data, &rivals),
    };
    let human_refs: Vec<&open_pod_formats::car::Car> = human_data.iter().collect();
    let rival_data: Vec<&open_pod_formats::car::Car> = rivals.iter().map(|(_, car)| car).collect();
    let ghost_data: Vec<&open_pod_formats::car::Car> =
        ghost_runs.iter().map(|(_, car)| car).collect();
    let chrome = match setup.finish {
        CarFinish::Chrome => Some(data.load_chrome(chrome_variant(&human_data[PLAYER]))?),
        CarFinish::Plain => None,
    };
    step(rl, &mut menus, LoadingPart::Chrome);
    let cars = Cars {
        humans: &human_refs,
        rivals: &rival_data,
        ghosts: &ghost_data,
        chrome: chrome.as_ref(),
    };
    let mut renderer = RaceRenderer::upload(rl, thread, &track, cars, setup.split, setup.style)?;
    step(rl, &mut menus, LoadingPart::Graphics);
    let lineup = Lineup {
        track: &track,
        sim_track,
        track_id: &track_entry.id,
        course: TrackRef::new(&track_entry.id, direction),
        humans: &human_data,
        sim_humans,
        rivals: &rivals,
        sim_rivals,
        rival_cars: &rival_cars,
        ghost_runs: &ghost_runs,
        racers: &racers,
        damage: setup.damage.for_run(difficulty, setup.kind),
        mode: ghosts::mode_word(setup.kind, &setup.ghosts),
        views: (setup.network.as_ref()).map_or(human_data.len(), |net| net.mine.len()),
    };

    let mut host = RaceHost {
        rl,
        thread,
        data,
        cli,
        setup,
        peripherals,
        menus,
    };
    race_to_the_end(&mut host, &lineup, &mut renderer, loading.as_mut())
}

/// The parts of a race's loading, in order, each a step of the loading screen's bar. A part a
/// race does not need counts too, as the original steps past a track part it lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadingPart {
    TrackAndCars,
    Rivals,
    /// The simulation's assets, where they differ from the drawn ones.
    Simulation,
    Chrome,
    Graphics,
    Hud,
    Session,
}

impl LoadingPart {
    const ALL: [Self; 7] = [
        Self::TrackAndCars,
        Self::Rivals,
        Self::Simulation,
        Self::Chrome,
        Self::Graphics,
        Self::Hud,
        Self::Session,
    ];

    /// The parts loaded once this one is: its place in [`Self::ALL`], from 1.
    const fn done(self) -> u32 {
        self as u32 + 1
    }
}

/// The parts of a race's loading.
const LOADING_PARTS: u32 = LoadingPart::ALL.len() as u32;

/// The loading screen's bar up to `part`, when it is shown.
fn step_loading(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    menus: Option<&mut Menus>,
    loading: Option<&mut Loading>,
    part: LoadingPart,
) {
    if let (Some(menus), Some(loading)) = (menus, loading) {
        let bar = LoadingBar::Loaded {
            done: part.done(),
            parts: LOADING_PARTS,
        };
        menus.show_loading(rl, thread, loading, bar);
    }
}

/// The race run, and run again on each restart, until it ends: then its records and results
/// are kept.
fn race_to_the_end(
    host: &mut RaceHost<'_, '_>,
    lineup: &Lineup<'_>,
    renderer: &mut RaceRenderer,
    mut loading: Option<&mut Loading>,
) -> Result<RaceEnd> {
    let mut restart_held = false;
    let mut race = RaceLoop::start(host, lineup, loading.as_deref_mut())?;
    loop {
        let stop = race.run(host, renderer, loading.as_deref(), &mut restart_held)?;
        host.peripherals.pads.stop_rumble();
        match stop {
            // A restart loads nothing: the loading screen stays away.
            Stop::Restart => race = RaceLoop::start(host, lineup, None)?,
            Stop::End(end) => {
                let speakers = host.peripherals.speakers;
                let (session, hud) = (&mut race.session, &race.hud);
                end_race(
                    host.data,
                    lineup.course,
                    host.setup,
                    speakers,
                    session,
                    hud,
                    host.menus.as_deref_mut(),
                )?;
                return Ok(end);
            }
        }
    }
}

/// One start of a race and its frames.
struct RaceLoop {
    session: Session,
    hud: GameHud,
    /// A session's race runs in lockstep with the other machines.
    net_race: Option<NetRace>,
    /// Testing (`--bench-net`): the other machine, played here.
    remote: Option<Remote>,
    bindings: Bindings,
    /// The setting's, Shift+F switching it for this race.
    rumble: Rumble,
    camera_views: open_pod_physics::Views,
    stats: FrameStats,
    /// When the race started, the pauses left out, and when its last frame was.
    started: Instant,
    last: Instant,
    /// The last `--screenshot-every` frame's tick.
    last_series_tick: u32,
    /// The frame times snapped to the display's refresh, with V-Sync.
    snap: Option<open_pod_physics::FrameSnap>,
}

impl RaceLoop {
    /// The race on its grid with its HUD, the loading screen's last two steps.
    fn start(
        host: &mut RaceHost<'_, '_>,
        lineup: &Lineup<'_>,
        mut loading: Option<&mut Loading>,
    ) -> Result<Self> {
        let setup = host.setup;
        let race = hud::HudRace {
            track: lineup.track,
            difficulty: setup.difficulty,
            mode: lineup.mode,
            humans: lineup.views,
        };
        let mut hud = GameHud::load(host.rl, host.thread, host.data, setup.language, race)?;
        let cheats = &mut host.peripherals.cheats;
        // The session's codes: the map mode holds for one view only.
        if lineup.views > 1 {
            cheats.map = open_pod_hud::MapMode::Off;
        }
        hud.set_map_mode(cheats.map);
        hud.set_visibility(host.cli.hud);
        if cheats.debug == open_pod_hud::DebugKeys::On {
            hud.enable_debug();
        }
        let menus = host.menus.as_deref_mut();
        step_loading(
            host.rl,
            host.thread,
            menus,
            loading.as_deref_mut(),
            LoadingPart::Hud,
        );
        let (session, camera_views) = new_session(host, lineup)?;
        let menus = host.menus.as_deref_mut();
        step_loading(host.rl, host.thread, menus, loading, LoadingPart::Session);

        // Read at each race, so the controls screen's changes count from the next one.
        let bindings = input::load_bindings(host.data);
        let net_race = (setup.network.as_ref())
            .map(|net| NetRace::new(net.racers.len(), net.mine.clone(), net.route.clone()));
        let remote = host.cli.bench_net.map(Remote::new).transpose()?;

        if host.cli.bench.is_some() {
            bench::start(bench::FRAME_MICROS);
        }
        let started = Instant::now();
        Ok(Self {
            session,
            hud,
            net_race,
            remote,
            bindings,
            rumble: setup.rumble,
            camera_views,
            stats: FrameStats::new(host.cli.frame_stats, host.cli.frame_log.as_deref()),
            started,
            last: started,
            last_series_tick: 0,
            snap: host.peripherals.display.frame_snap(),
        })
    }

    /// The frames until the race stops or the window closes. `restart_held`: Ctrl+Y, held
    /// since the last restart.
    fn run(
        &mut self,
        host: &mut RaceHost<'_, '_>,
        renderer: &mut RaceRenderer,
        loading: Option<&Loading>,
        restart_held: &mut bool,
    ) -> Result<Stop> {
        while !host.rl.window_should_close() {
            if let Some(stop) = self.leave_or_pause(host)? {
                return Ok(stop);
            }
            let frame_started = Instant::now();
            let now = Instant::now();
            let measured = (now - self.last).as_micros() as u64;
            self.last = now;
            let frame_micros = if bench::running() {
                bench::FRAME_MICROS
            } else {
                (self.snap.as_mut()).map_or(measured, |snap| snap.snap(measured))
            };

            let input = || self.handle_input(host, renderer, restart_held);
            let Some(driving) = bench::time(Section::Input, input) else {
                return Ok(Stop::Restart);
            };
            let ticks = self.session.ticks;
            if let Some(stop) = self.step(host, renderer, &driving, frame_micros, *restart_held) {
                return Ok(stop);
            }
            self.stats.step(RaceStep {
                ticks: self.session.ticks.wrapping_sub(ticks),
                alpha: self.session.interpolation_alpha(),
            });
            self.present(host, renderer, loading);
            bench::add(Section::Frame, frame_started.elapsed());
            bench::frame_end();
            if self.capture(host)? {
                if let Some(path) = &host.cli.bench {
                    self.note_race(host.setup);
                    bench::finish(path, bench::Screen::of(host.rl))?;
                }
                break;
            }
        }
        Ok(Stop::End(RaceEnd::Closed))
    }

    /// What a benchmark's report tells of its race. The checksum: the same on every run.
    fn note_race(&self, setup: &RaceSetup) {
        let (views, cars) = (self.session.viewers.len(), self.session.cars.len());
        let race = format!(
            "{}, {views} view(s), {cars} cars, {:?}",
            setup.track, setup.style
        );
        bench::note("race", race);
        bench::note("checksum", format!("{:016x}", self.session.checksum()));
        if let Some(race) = &self.net_race {
            let Rollbacks {
                frames,
                deepest,
                ticks,
            } = race.rollbacks();
            let rollbacks = format!("{frames}, deepest {deepest} ticks, {ticks} ticks resimulated");
            bench::note("rollbacks", rollbacks);
        }
    }

    /// Escape or the race's end: the pause, or the race left.
    fn leave_or_pause(&mut self, host: &mut RaceHost<'_, '_>) -> Result<Option<Stop>> {
        let certainty = (self.net_race.as_ref()).map_or(Certainty::Certain, NetRace::certainty);
        let pads = &*host.peripherals.pads;
        let Some(left) = leaving(host.rl, pads, &mut self.session, host.setup, certainty) else {
            return Ok(None);
        };
        // *Port:* a session's race is left, not paused: the others would wait.
        if left == RaceEnd::Left
            && host.setup.on_escape() == Escape::Pause
            && self.net_race.is_none()
            && let Some(menus) = host.menus.as_deref_mut()
        {
            host.peripherals.pads.stop_rumble();
            self.session.rumble.stop();
            let paused = Instant::now();
            if let Some(end) = pause(host.rl, host.thread, host.data, menus, host.peripherals)? {
                return Ok(Some(Stop::End(end)));
            }
            // The race, its animations and sky stood still during the pause. The race frame
            // runs now: raylib renews the keys only when a frame ends, so checking again first
            // would see the Escape that resumed and pause once more.
            self.started += paused.elapsed();
            self.last = Instant::now();
            return Ok(None);
        }
        Ok(Some(Stop::End(left)))
    }

    /// The controls, the view keys and the typed codes: each human's driving, or `None` when
    /// Ctrl+Y restarts the race.
    fn handle_input(
        &mut self,
        host: &mut RaceHost<'_, '_>,
        renderer: &mut RaceRenderer,
        restart_held: &mut bool,
    ) -> Option<Vec<Driving>> {
        let (rl, setup, session) = (&mut *host.rl, host.setup, &mut self.session);
        let pads = &mut *host.peripherals.pads;
        pads.poll();
        let locals = session.locals();
        let controls = input::poll(rl, pads, &self.bindings, locals.len());
        let alone = self.net_race.is_none();
        for (view, (controls, human)) in controls.iter().zip(locals).enumerate() {
            if controls.next_camera {
                session.next_camera(view, self.camera_views);
            }
            // A session's race respawns through the lockstep, below.
            if controls.respawn && alone {
                session.respawn(human);
            }
        }
        self.hud.handle_keys(rl);
        if input::rumble_key(rl) {
            self.rumble = match self.rumble {
                Rumble::On => Rumble::Off,
                Rumble::Off => Rumble::On,
            };
            pads.stop_rumble();
            session.rumble.stop();
        }
        let keys = input::view_keys(rl, setup.language);
        if alone && keys.watch_first {
            session.watch_next(0, ViewSwitch::ByCar);
        }
        if alone && keys.watch_second {
            session.watch_next(1, ViewSwitch::Direct);
        }
        session.set_nudge(keys.nudge);
        // The original restarts on every frame Ctrl+Y is held: here once, then the race waits on
        // the grid until it is let go.
        let restart = keys.restart && alone;
        if restart && !*restart_held {
            *restart_held = true;
            return None;
        }
        *restart_held = restart;

        let race = CodeTargets {
            setup,
            session,
            hud: &mut self.hud,
            rear: &mut renderer.rear,
            headlights: &mut renderer.headlights,
        };
        let session_codes = if alone {
            SessionCodes::All
        } else {
            SessionCodes::ViewOnly
        };
        let menus = host.menus.as_deref_mut();
        cheat(rl, &mut host.peripherals.cheats, race, menus, session_codes);

        let mut driving: Vec<Driving> = controls.iter().map(|controls| controls.driving).collect();
        if !alone {
            for (driving, controls) in driving.iter_mut().zip(&controls) {
                if controls.respawn {
                    driving.presses |= net_race::RESPAWN;
                }
            }
        }
        if host.cli.drive_ticks.is_some() {
            for driving in &mut driving {
                driving.held |= Input::ACCELERATE;
            }
        }
        Some(driving)
    }

    /// The race's ticks due, alone or in lockstep, and what follows them: the sounds, the
    /// cars' light and trails, the HUD, the mirror. A session's race lost stops it.
    fn step(
        &mut self,
        host: &mut RaceHost<'_, '_>,
        renderer: &mut RaceRenderer,
        driving: &[Driving],
        frame_micros: u64,
        restart_held: bool,
    ) -> Option<Stop> {
        if let Some(race) = &mut self.net_race {
            let local = net_race::LocalFrame {
                session: &mut self.session,
                driving,
                micros: frame_micros,
            };
            let menus = host.menus.as_deref_mut();
            let ran = bench::time(Section::NetFrame, || match (&mut self.remote, menus) {
                (Some(remote), _) => remote.frame(race, local),
                (None, Some(menus)) => menus.race_frame(race, local),
                (None, None) => Ok(()),
            });
            if let Err(error) = ran {
                log::warn!("network race: {error}");
                return Some(Stop::End(RaceEnd::Left));
            }
        } else if !restart_held {
            // Ctrl+Y held: the race waits on the grid.
            bench::time(Section::Physics, || {
                self.session.frame(driving, frame_micros);
            });
        }
        bench::time(Section::AfterTicks, || {
            self.after_ticks(host, renderer, frame_micros);
        });
        None
    }

    /// What follows the ticks: the rumble, the sounds, the cars' light and trails, the HUD, the mirror.
    fn after_ticks(
        &mut self,
        host: &mut RaceHost<'_, '_>,
        renderer: &mut RaceRenderer,
        frame_micros: u64,
    ) {
        self.play_rumble(host.peripherals.pads);
        let speakers = host.peripherals.speakers;
        if let Some(audio) = &mut self.session.audio {
            for command in audio.drain() {
                speakers.race(command);
            }
            if let Some(music) = audio.take_music() {
                speakers.music(music);
            }
        }
        renderer.update_trails(&self.session);
        self.hud.update(&mut self.session, frame_micros);
        let frame = Duration::from_micros(frame_micros);
        renderer.rear.step(frame.as_secs_f32());
    }

    /// The rumble due, on each view's player's pads; none when switched off.
    fn play_rumble(&mut self, pads: &mut Pads) {
        let rumble = &mut self.session.rumble;
        if self.rumble == Rumble::Off {
            rumble.stop();
            return;
        }
        for (view, effect) in rumble.drain() {
            let Some(&player) = InputPlayer::ALL.get(view) else {
                continue;
            };
            for pad in self.bindings.pads_of(player) {
                pads.rumble(pad, effect);
            }
        }
    }

    /// The frame on the screen. A session's race stays on the loading screen until every
    /// machine has loaded.
    fn present(
        &mut self,
        host: &mut RaceHost<'_, '_>,
        renderer: &mut RaceRenderer,
        loading: Option<&Loading>,
    ) {
        // A benchmark's scene moves with its ticks, so every run draws the same.
        let seconds = if bench::running() {
            Duration::from_micros(u64::from(self.session.ticks) * bench::FRAME_MICROS).as_secs_f32()
        } else {
            self.started.elapsed().as_secs_f32()
        };
        match (loading, host.menus.as_deref_mut()) {
            (Some(loading), Some(menus)) if self.net_race.is_some() && !menus.racing() => {
                menus.draw_waiting(host.rl, host.thread, loading);
            }
            _ => {
                let overlays = race_render::Overlays {
                    hud: &mut self.hud,
                    labels: host.peripherals.cheats.labels,
                };
                let session = &self.session;
                renderer.draw(
                    host.rl,
                    host.thread,
                    session,
                    seconds,
                    overlays,
                    &mut self.stats,
                );
            }
        }
        self.stats.mark(Scene::Race, Phase::Present);
    }

    /// The screenshots asked for: F12 after the code, `--screenshot-every`, the test drive's
    /// last. Whether the test drive is over.
    fn capture(&mut self, host: &mut RaceHost<'_, '_>) -> Result<bool> {
        let (rl, thread, cli) = (&mut *host.rl, host.thread, host.cli);
        let cheats = &mut host.peripherals.cheats;
        if cheats.screenshots == Screenshots::On && rl.is_key_pressed(KeyboardKey::KEY_F12) {
            let name = cheats.next_shot();
            if let Some(path) = host.data.save_path(&name) {
                save_screenshot(rl, thread, &path)?;
            }
        }
        if let Some(tick) = series_tick(cli, self.session.ticks, &mut self.last_series_tick)
            && let Some(path) = &cli.screenshot
        {
            save_screenshot(rl, thread, &numbered_shot(path, tick))?;
        }
        test_drive_over(rl, thread, cli, &self.session, self.started)
    }
}

/// The session on its grid, its cameras, drivers, ghosts, records and sounds; and the camera
/// modes its views take.
fn new_session(
    host: &mut RaceHost<'_, '_>,
    lineup: &Lineup<'_>,
) -> Result<(Session, open_pod_physics::Views)> {
    let (data, setup) = (host.data, host.setup);
    let difficulty = setup.difficulty;
    let settings: Vec<CarSettings> = (lineup.racers.iter().zip(lineup.sim_humans))
        .map(|(racer, car)| racer.settings.unwrap_or(car.settings))
        .collect();
    let players: Vec<Player<'_>> = (lineup.racers.iter().zip(lineup.sim_humans).zip(&settings))
        .map(|((racer, car), settings)| Player {
            car,
            settings,
            gearbox: racer.gearbox,
        })
        .collect();
    let run = Run {
        kind: setup.kind,
        laps: setup.laps,
        play: if setup.network.is_some() {
            Play::Network
        } else {
            Play::Alone
        },
    };
    let rivals = lineup.rivals.len();
    let racer_count = players.len() + rivals;
    let places = (setup.championship.zip(host.menus.as_deref_mut()))
        .and_then(|(race, menus)| menus.championship_grid(race, setup.slots(), racer_count))
        .unwrap_or_else(|| grid::standard(run.kind, players.len(), rivals));
    let field = race_start::Field {
        humans: &players,
        rivals: lineup.sim_rivals,
        places: &places,
    };
    let mut session = start_session_on(lineup.sim_track, field, difficulty, lineup.damage, run)?;
    if let Some(network) = &setup.network {
        session.join_network(&network.mine, network.pacers);
    }
    let camera_views = camera_views(ScreenLayout::of(lineup.views, setup.split));
    let cameras: Vec<_> = match lineup.views {
        1 => vec![setup.camera],
        _ => setup.split_cameras.to_vec(),
    };
    let cameras: Vec<_> = (cameras.into_iter())
        .map(|c| c.within(camera_views))
        .collect();
    session.start_cameras(&cameras);
    seat_drivers(
        &mut session,
        setup,
        lineup.rival_cars,
        host.menus.as_deref_mut(),
    );
    session.ghosts = ghosts::Ghosts::start(lineup.ghost_runs, setup, difficulty, lineup.damage);
    session.records = race_records(data, lineup.course, setup, lineup.track, &session)?;
    if setup.mode == RaceMode::TestDrive {
        session.start_at_once();
    }
    if host.cli.autopilot && !session.engage_autopilot(lineup.sim_track, difficulty) {
        log::warn!("no driving line on {}: no autopilot", lineup.track_id);
    }

    let speakers = host.peripherals.speakers;
    speakers.new_race();
    if speakers.on() {
        let sounds: Vec<_> = lineup.humans.iter().map(|car| car.sounds).collect();
        let places = TrackSounds::new(lineup.sim_track, session.start_sounds());
        session.audio = load_audio(data, places, lineup.track_id, &sounds, lineup.rivals);
    }
    Ok((session, camera_views))
}

/// The race's end: its sounds stop, the records are saved, the run is kept as a ghost.
fn end_race(
    data: &GameData<DirSource>,
    track: TrackRef<'_>,
    setup: &RaceSetup,
    speakers: &Speakers,
    session: &mut Session,
    hud: &GameHud,
    mut menus: Option<&mut Menus>,
) -> Result<()> {
    speakers.new_race();
    log::info!("audio: {} underruns", speakers.underruns());
    if let Some(menus) = menus.as_deref_mut() {
        let cameras: Vec<_> = (0..session.viewers.len())
            .map(|view| session.camera(view).mode)
            .collect();
        menus.keep_cameras(data, &cameras);
    }
    if setup.championship.is_some()
        && let Some(menus) = menus.as_deref_mut()
    {
        menus.end_championship_race(session, hud);
    }
    // The records, with the race's times entered, saved whole, unless a cheat locked them; the test
    // drive has no race. Without a save folder nothing is saved, as the game without its
    // configuration.
    if session.race().is_some() && session.records_lock == RecordsLock::Open {
        let table = hud::record_table(setup.kind, setup.difficulty);
        if let Err(error) = data.save_records(&track.records_stem(), table, &session.records) {
            log::warn!("records of {} not saved: {error}", track.name);
        }
    }
    let progress = session.humans[PLAYER]
        .race
        .as_ref()
        .map(|race| &race.progress);
    if let Some(run) = session.ghosts.finish(progress)
        && ghosts::keep(data, track, &setup.ghosts, run)?
        && let Some(menus) = menus
    {
        menus.own_ghost_kept();
    }
    Ok(())
}

/// The race's records, loaded at its start: its laps show while racing, its totals after. Time
/// Attack without a file makes its table.
fn race_records(
    data: &GameData<DirSource>,
    course: TrackRef<'_>,
    setup: &RaceSetup,
    track: &Track,
    session: &Session,
) -> Result<Records> {
    let table = hud::record_table(setup.kind, setup.difficulty);
    Ok(data
        .load_records(&course.records_stem(), table)?
        .or_else(|| attack_records(track, session, setup.kind))
        .unwrap_or_default())
}

/// The Time Attack records of a track without a file: from its reference times, the names by the C
/// library's `rand` seeded from the clock (`timeGetTime`). None for a race, or a track without lap
/// and part times.
pub(crate) fn attack_records(track: &Track, session: &Session, kind: RunKind) -> Option<Records> {
    if kind == RunKind::Race {
        return None;
    }
    generated_records(track, session.race()?.sectors())
}

/// A track's generated Time Attack records for its sectors; none without lap and part times.
pub(crate) fn generated_records(track: &Track, sectors: usize) -> Option<Records> {
    let times = track.forward.lap_times;
    let (lap, parts) = (times.lap_avg?, times.part_avg?);
    let clock = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u32);
    let mut rand = open_pod_math::Rand::seeded(clock);
    Some(Records::generated(
        lap,
        &parts[..sectors.min(parts.len())],
        || rand.draw(),
    ))
}

pub(crate) fn save_screenshot(rl: &RaylibHandle, thread: &RaylibThread, path: &Path) -> Result<()> {
    let path_str = path.to_str().context("path is not valid UTF-8")?;
    rl.load_image_from_screen(thread).export_image(path_str);
    ensure!(path.exists(), "could not write {}", path.display());
    Ok(())
}

/// The camera modes for `views` on the screen: a top / bottom view's the original's split
/// screen ones, lower; *port:* side by side, a view as high as the screen, the single player's.
pub(crate) fn camera_views(layout: ScreenLayout) -> open_pod_physics::Views {
    match layout {
        ScreenLayout::Single | ScreenLayout::Split(Split::Vertical) => {
            open_pod_physics::Views::Single
        }
        ScreenLayout::Split(Split::Horizontal) => open_pod_physics::Views::Split,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race_start::start_session;
    use clap::Parser;
    use open_pod_physics::{DamageMode, Difficulty};

    #[test]
    fn series_saves_once_per_multiple() {
        let cli = Cli::try_parse_from([
            "open-pod",
            "--screenshot",
            "s.png",
            "--screenshot-every",
            "30",
        ])
        .unwrap();
        let mut last = 0;
        let ticks = [10, 30, 31, 59, 75, 90];
        let saved: Vec<_> = ticks
            .iter()
            .filter_map(|&t| series_tick(&cli, t, &mut last))
            .collect();
        assert_eq!(saved, [30, 60, 90]);
        assert_eq!(
            numbered_shot(Path::new("/x/s.png"), 300),
            Path::new("/x/s-000300.png")
        );
    }

    #[test]
    fn side_by_side_views_take_the_single_players_cameras() {
        use open_pod_physics::Views;
        let layout = |views| ScreenLayout::of(views, Split::Horizontal);
        assert_eq!(camera_views(layout(1)), Views::Single);
        assert_eq!(camera_views(layout(2)), Views::Split);
        let side_by_side = ScreenLayout::Split(Split::Vertical);
        assert_eq!(camera_views(side_by_side), Views::Single);
    }

    /// Time Attack on a track without records makes the table, one sector table per sector of the
    /// race; a race does not.
    #[test]
    fn time_attack_makes_missing_records() {
        let Some(data) = crate::fixtures::game_data() else {
            return;
        };
        let car = crate::fixtures::car(&data, crate::fixtures::TEST_CAR);
        let track = crate::fixtures::track(&data, crate::fixtures::TEST_TRACK);
        let session = |kind| {
            let player = Player {
                car: &car,
                settings: &car.settings,
                gearbox: open_pod_physics::Gearbox::Automatic,
            };
            let run = Run {
                kind,
                laps: 3,
                play: crate::race_start::Play::Alone,
            };
            start_session(
                &track,
                &[player],
                &[],
                Difficulty::Normal,
                DamageMode::Off,
                run,
            )
            .unwrap()
        };
        let attack = session(RunKind::TimeAttack);
        let records = attack_records(&track, &attack, RunKind::TimeAttack).expect("records");
        let sectors = attack.race().unwrap().sectors();
        assert_eq!((records.totals.len(), records.laps.len()), (15, 15));
        assert_eq!(usize::from(records.lap_parts), sectors);
        assert_eq!(records.sectors[sectors - 1].len(), 15);
        let race = session(RunKind::Race);
        assert!(attack_records(&track, &race, RunKind::Race).is_none());
    }

    /// `ALL` lists the parts in their order: each fills the bar a step further, the last fills it.
    #[test]
    fn loading_parts_step_the_bar_in_order() {
        let done: Vec<u32> = LoadingPart::ALL.iter().map(|part| part.done()).collect();
        assert_eq!(done, (1..=LOADING_PARTS).collect::<Vec<_>>());
    }
}
