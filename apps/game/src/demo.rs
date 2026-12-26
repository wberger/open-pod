// SPDX-License-Identifier: GPL-3.0-or-later
//! The demo race of the attract cycle: the track's computer drivers alone, the views cut by the
//! [`Director`], until 94 s have passed or a key, button or click ends it. Nothing is saved.
//!
//! ```text
//! load track, drivers ─▶ session without humans ─▶ views on the director's racers
//!                                                        │ each frame: cut, frame, sound, draw
//!                                                        ▼
//!                                          94 s ─▶ Over    key ─▶ Interrupted
//! ```

use std::time::Instant;

use anyhow::{Result, ensure};
use open_pod_data::{DirSource, GameData, Language, TrackDirection};
use open_pod_hud::ModeWord;
use open_pod_math::Rand;
use open_pod_menu::DemoChoice;
use open_pod_menu::Split;
use open_pod_physics::{CameraMode, DamageMode, Difficulty, RunKind, Views};
use raylib::prelude::*;

use crate::cheats::Labels;
use crate::cli::Cli;
use crate::demo_director::{Beat, Cut, Director, Shown};
use crate::frame_stats::{FrameStats, Phase, RaceStep, Scene};
use crate::hud::{GameHud, HudRace, frame_dt};
use crate::menus::Menus;
use crate::pads::Pads;
use crate::race_loop::{Peripherals, numbered_shot, save_screenshot, series_tick, test_drive_over};
use crate::race_render::{Cars, Overlays, RaceRenderer};
use crate::race_start::{Field, Play, Run, load_audio, load_course, load_rivals, start_session_on};
use crate::session::{Session, ViewSwitch};
use crate::track_audio::TrackSounds;
use crate::{MICROS_PER_SECOND, RaceSetup, grid};

/// The computer drivers the demo asks for: the grid's eight.
const DEMO_RACERS: usize = 8;

/// The demo race as the attract cycle draws it; the rest is the menus' settings.
pub(crate) struct DemoSetup {
    /// The track's file stem.
    pub(crate) track: String,
    /// One view, or split screen's two.
    pub(crate) screen: Views,
    pub(crate) split: Split,
    pub(crate) difficulty: Difficulty,
    pub(crate) damage: DamageMode,
    pub(crate) laps: u8,
    pub(crate) language: Language,
    pub(crate) style: open_pod_menu::Style,
}

impl DemoSetup {
    /// On `race`'s track, with its settings.
    pub(crate) fn from_race(race: &RaceSetup, screen: Views) -> Self {
        Self {
            track: race.track.clone(),
            screen,
            split: race.split,
            difficulty: race.difficulty,
            damage: race.damage,
            laps: race.laps,
            language: race.language,
            style: race.style,
        }
    }
}

/// How the demo ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DemoEnd {
    /// Its 94 s are over.
    Over,
    /// A key, button or click.
    Interrupted,
    /// The window closed, or the test drive's ticks ran out.
    Closed,
}

/// The attract cycle's demo race, then back to the menus. A demo that cannot load is left out.
pub(crate) fn from_menus(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    cli: &Cli,
    menus: &mut Menus,
    choice: DemoChoice,
    peripherals: &mut Peripherals<'_>,
) -> DemoEnd {
    let setup = menus.demo_setup(choice);
    let end = match run_demo(rl, thread, data, cli, &setup, peripherals) {
        Ok(end) => end,
        Err(error) => {
            log::warn!("demo race on {}: {error:#}", setup.track);
            DemoEnd::Over
        }
    };
    menus.after_demo();
    end
}

/// Runs the demo race until it ends.
pub(crate) fn run_demo(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    cli: &Cli,
    setup: &DemoSetup,
    peripherals: &mut Peripherals<'_>,
) -> Result<DemoEnd> {
    let style = setup.style;
    let (entry, _, track) = load_course(data, &setup.track, TrackDirection::Forward, style)?;
    let (rivals, _) = load_rivals(data, style, &track, setup.difficulty, &[], DEMO_RACERS)?;
    ensure!(!rivals.is_empty(), "no computer drivers on {}", entry.id);
    let rival_data: Vec<&open_pod_formats::car::Car> = rivals.iter().map(|(_, car)| car).collect();
    let cars = Cars {
        humans: &[],
        rivals: &rival_data,
        ghosts: &[],
        chrome: None,
    };
    let mut renderer = RaceRenderer::upload(rl, thread, &track, cars, setup.split, style)?;

    let places = grid::standard(RunKind::Race, 0, rivals.len());
    let field = Field {
        humans: &[],
        rivals: &rivals,
        places: &places,
    };
    let run = Run {
        kind: RunKind::Race,
        laps: setup.laps,
        play: Play::Alone,
    };
    let damage = setup.damage.for_run(setup.difficulty, RunKind::Race);
    let mut session = start_session_on(&track, field, setup.difficulty, damage, run)?;
    let mut director = Director::new(Rand::from_clock());
    let views = match setup.screen {
        Views::Single => 1,
        Views::Split => 2,
    };
    // As the game: the race start settles each view behind the car it had, racer 0 or 1, then the
    // director gives it its racer, the camera left where it was: it swings round from ahead.
    let racers = session.cars.len();
    for view in 0..views {
        session.watch(view.min(racers - 1));
    }
    session.start_cameras(&vec![CameraMode::first(setup.screen); views]);
    for (view, racer) in director.start(views, racers).into_iter().enumerate() {
        session.watch_racer(view, racer, ViewSwitch::ByCar);
    }

    let speakers = peripherals.speakers;
    speakers.new_race();
    if speakers.on() {
        let places = TrackSounds::new(&track, session.start_sounds());
        session.audio = load_audio(data, places, &entry.id, &[], &rivals);
    }
    let race = HudRace {
        track: &track,
        difficulty: setup.difficulty,
        mode: ModeWord::SINGLE_RACE,
        humans: views,
    };
    let mut hud = GameHud::load(rl, thread, data, setup.language, race)?;
    hud.set_visibility(cli.hud);

    let end = frames(
        rl,
        thread,
        cli,
        &mut session,
        &mut director,
        Canvas {
            renderer: &mut renderer,
            hud: &mut hud,
        },
        peripherals,
    )?;
    speakers.new_race();
    Ok(end)
}

/// What the frames draw on.
struct Canvas<'g> {
    renderer: &'g mut RaceRenderer,
    hud: &'g mut GameHud,
}

/// The demo's frames until it ends.
fn frames(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    cli: &Cli,
    session: &mut Session,
    director: &mut Director,
    canvas: Canvas<'_>,
    peripherals: &mut Peripherals<'_>,
) -> Result<DemoEnd> {
    let Canvas { renderer, hud } = canvas;
    let mut stats = FrameStats::new(cli.frame_stats, cli.frame_log.as_deref());
    let started = Instant::now();
    let mut last = started;
    let mut last_series_tick = 0;
    let mut snap = crate::display::frame_snap();
    while !rl.window_should_close() {
        if interrupted(rl, peripherals.pads) {
            return Ok(DemoEnd::Interrupted);
        }
        let now = Instant::now();
        let measured = (now - last).as_micros() as u64;
        last = now;
        let frame_micros = (snap.as_mut()).map_or(measured, |snap| snap.snap(measured));

        let shown: Vec<Shown> = (0..session.viewers.len())
            .map(|view| Shown {
                camera: session.camera(view).mode,
                racer: session.watched(view),
            })
            .collect();
        match director.frame(frame_dt(frame_micros), &shown, session.cars.len()) {
            Beat::Over => return Ok(DemoEnd::Over),
            Beat::Running(Some(Cut::Camera { view, mode })) => session.set_camera(view, mode),
            Beat::Running(Some(Cut::Racer { view, racer })) => {
                session.watch_racer(view, racer, ViewSwitch::ByCar);
            }
            Beat::Running(None) => {}
        }

        let ticks = session.ticks;
        session.frame(&[], frame_micros);
        stats.step(RaceStep {
            ticks: session.ticks.wrapping_sub(ticks),
            alpha: session.interpolation_alpha(),
        });
        if let Some(audio) = &mut session.audio {
            for command in audio.drain() {
                peripherals.speakers.race(command);
            }
            if let Some(music) = audio.take_music() {
                peripherals.speakers.music(music);
            }
        }
        renderer.update_trails(session);
        hud.update(session, frame_micros);

        let seconds = started.elapsed().as_micros() as f32 / MICROS_PER_SECOND;
        let overlays = Overlays {
            hud: &mut *hud,
            labels: Labels::Off,
        };
        renderer.draw(rl, thread, session, seconds, overlays, &mut stats);
        stats.mark(Scene::Race, Phase::Present);
        if let Some(tick) = series_tick(cli, session.ticks, &mut last_series_tick)
            && let Some(path) = &cli.screenshot
        {
            save_screenshot(rl, thread, &numbered_shot(path, tick))?;
        }
        if test_drive_over(rl, thread, cli, session, started)? {
            return Ok(DemoEnd::Closed);
        }
    }
    Ok(DemoEnd::Closed)
}

/// A key, a mouse button or a pad's button ends the demo, as any key or click the game's.
fn interrupted(rl: &mut RaylibHandle, pads: &mut Pads) -> bool {
    pads.poll();
    let clicked = [
        MouseButton::MOUSE_BUTTON_LEFT,
        MouseButton::MOUSE_BUTTON_RIGHT,
    ]
    .into_iter()
    .any(|button| rl.is_mouse_button_pressed(button));
    rl.get_key_pressed().is_some() || clicked || pads.any_pressed()
}
