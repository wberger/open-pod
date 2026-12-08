// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive 3-D viewer for the POD tracks (`.BL3` / `.BL4`).

mod app_state;
mod cli;
mod command;
mod input;
mod ui;

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use open_pod_data::{DirSource, GameData, TrackEntry, locate_data_dir};
use open_pod_formats::track::{Track, TrackDirection};
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::SkyStyle;
use open_pod_mesh::{TrackMarkers, TrackScene};
use open_pod_physics::{AnimationPlayer, Script};
use open_pod_render::{FlareView, GpuSky, GpuTrack, LensFlare, Occluders, draw};
use raylib::prelude::*;

use crate::app_state::AppState;
use crate::cli::Cli;
use crate::command::Command;
use crate::ui::TrackInfo;

/// Background of tracks without a sky.
const BACKGROUND: Color = Color::new(40, 44, 52, 255);
/// Frames rendered before a `--screenshot` is taken, so the swap chain is filled.
const SCREENSHOT_FRAMES: u32 = 3;

/// A loaded track and what was built from it.
struct Loaded {
    track: Track,
    scene: TrackScene,
    gpu: GpuTrack,
    sky: GpuSky,
    /// The render profile the scene and its GPU data were built for.
    profile: RenderProfile,
    /// The sky style the GPU sky was built for.
    sky_style: SkyStyle,
    /// Markers of the direction and difficulty in `built_for`.
    markers: TrackMarkers,
    built_for: (TrackDirection, usize),
    /// The track's event chains, which the animations run.
    script: Script,
    animations: AnimationPlayer,
    /// The viewer's clock when the animations were last advanced.
    played: f32,
}

/// The track currently on screen, or why it could not be shown.
struct Shown {
    index: usize,
    content: Result<Loaded, String>,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();

    let root = locate_data_dir(cli.data.as_deref())
        .context("POD data directory not found; pass --data or set OPEN_POD_DATA_DIR")?;
    log::info!("using data in {}", root.display());
    let data = GameData::new(DirSource::new(root));
    let tracks = data.tracks(cli.variant.into())?;
    ensure!(!tracks.is_empty(), "no {:?} track files found", cli.variant);
    let start = match &cli.track {
        Some(name) => match tracks.iter().position(|t| t.id.eq_ignore_ascii_case(name)) {
            Some(i) => i,
            None => bail!("track {name} not found"),
        },
        None => 0,
    };

    let (mut rl, thread) = raylib::init()
        .size(1280, 800)
        .title("open-pod track viewer")
        .resizable()
        .msaa_4x()
        .log_level(TraceLogLevel::LOG_WARNING)
        .build();
    rl.set_target_fps(60);

    let mut state = AppState::new(tracks.len(), start, cli.direction());
    state.profile = cli.profile();
    state.sky_style = cli.sky.into();
    let mut shown: Option<Shown> = None;
    let mut frame = 0;
    while !rl.window_should_close() {
        for command in input::poll(&rl) {
            state.apply(command);
        }
        state.advance(rl.get_frame_time());
        if shown.as_ref().is_none_or(|s| s.index != state.track_index) {
            // Free the previous track's GPU resources before uploading the next one.
            drop(shown.take());
            shown = Some(show(
                &mut rl,
                &thread,
                &data,
                &tracks[state.track_index],
                &mut state,
            ));
            if cli.overview {
                state.apply(Command::TopView);
            }
        }
        let shown = shown.as_mut().expect("a track was just loaded");
        if let Ok(loaded) = &mut shown.content
            && (loaded.profile != state.profile || loaded.sky_style != state.sky_style)
            && let Err(e) = rebuild_look(&mut rl, &thread, loaded, state.profile, state.sky_style)
        {
            shown.content = Err(format!("{e:#}"));
        }
        if let Ok(loaded) = &mut shown.content {
            refresh_markers(loaded, &mut state);
            // The viewer has no viewed sector: every animation runs.
            let dt = state.seconds - loaded.played;
            loaded.animations.advance(&loaded.script, dt, |_| true);
            loaded.played = state.seconds;
            let animations = &loaded.animations;
            (loaded.gpu).animate(&loaded.scene, |k| animations.shown(k), state.seconds);
            loaded.gpu.set_view(state.track_view());
        }
        render(&mut rl, &thread, &tracks[shown.index], shown, &state);

        frame += 1;
        if let Some(path) = &cli.screenshot
            && frame == SCREENSHOT_FRAMES
        {
            save_screenshot(&rl, &thread, path)?;
            break;
        }
    }
    Ok(())
}

/// Loads, converts and uploads a track, and points the camera at its start.
fn show(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    entry: &TrackEntry,
    state: &mut AppState,
) -> Shown {
    let content = (|| -> Result<_> {
        let track = data.load_track(entry)?;
        let profile = state.profile;
        let scene = TrackScene::from_track(&track, profile);
        let gpu = GpuTrack::upload(rl, thread, &scene, profile)?;
        let sky_style = state.sky_style;
        let sky = GpuSky::upload(rl, thread, &scene.sky, profile, sky_style)?;
        let built_for = (state.direction, state.difficulty);
        let markers = TrackMarkers::new(&track, track.direction(state.direction), state.difficulty);
        let (lo, hi) = scene.bounds().context("track has no geometry")?;
        state.set_views(markers.start, lo, hi);
        let script = Script::new(&track);
        let animations = AnimationPlayer::new(&track, &script);
        log::info!("showing {}", entry.path());
        Ok(Loaded {
            track,
            scene,
            gpu,
            sky,
            profile,
            sky_style,
            markers,
            built_for,
            script,
            animations,
            played: state.seconds,
        })
    })()
    .map_err(|e| {
        log::error!("{}: {e:#}", entry.path());
        format!("{e:#}")
    });
    Shown {
        index: state.track_index,
        content,
    }
}

/// Rebuilds the markers after a direction or difficulty change. A new direction also has
/// a new start, so the camera moves there.
fn refresh_markers(loaded: &mut Loaded, state: &mut AppState) {
    let wanted = (state.direction, state.difficulty);
    if loaded.built_for == wanted {
        return;
    }
    let track = &loaded.track;
    loaded.markers = TrackMarkers::new(track, track.direction(state.direction), state.difficulty);
    if loaded.built_for.0 != state.direction
        && let Some((lo, hi)) = loaded.scene.bounds()
    {
        state.set_views(loaded.markers.start, lo, hi);
    }
    loaded.built_for = wanted;
}

fn render(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    entry: &TrackEntry,
    shown: &mut Shown,
    state: &AppState,
) {
    let camera = state.view().to_camera3d();
    let eye = state.camera.position;
    let sky_on = state.show.sky && !state.wireframe;
    let background = shown
        .content
        .as_ref()
        .ok()
        .filter(|_| sky_on)
        .map_or(BACKGROUND, |l| {
            open_pod_render::convert::color(l.scene.sky.clear)
        });
    let flare = shown
        .content
        .as_ref()
        .ok()
        .filter(|_| sky_on)
        .and_then(|l| {
            let occluders = if state.show.road {
                Occluders::Track
            } else {
                Occluders::Nothing
            };
            let forward = state.camera.forward();
            let screen = (rl.get_screen_width(), rl.get_screen_height());
            let (scene, sky) = (&l.scene, &l.sky);
            LensFlare::find(
                rl,
                FlareView {
                    camera,
                    size: screen,
                    forward,
                },
                scene,
                sky,
                l.profile,
                occluders,
            )
        });

    let mut d = rl.begin_drawing(thread);
    d.clear_background(background);
    if let Ok(loaded) = &mut shown.content {
        let mut d3 = d.begin_mode3D(camera);
        if sky_on {
            loaded.sky.draw(&mut d3, eye, state.seconds);
        }
        loaded.gpu.draw(
            &mut d3,
            |kind| state.show.layer(kind),
            |_| true,
            state.fill(),
        );
        for set in loaded
            .markers
            .sets
            .iter()
            .filter(|s| state.show.marker(s.kind))
        {
            draw::markers(&mut d3, set);
        }
    }
    if let (Some(flare), Ok(loaded)) = (&flare, &mut shown.content) {
        flare.draw(&mut d, &mut loaded.sky);
    }
    let info = match &shown.content {
        Ok(loaded) => TrackInfo::Loaded(&loaded.track, &loaded.scene),
        Err(message) => TrackInfo::Failed(message),
    };
    ui::draw(&mut d, entry, &info, state);
}

/// Rebuilds what depends on the render profile and the sky style: the scene's vertex colours
/// and the GPU data (textures, shaders). The camera stays where it is.
fn rebuild_look(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    loaded: &mut Loaded,
    profile: RenderProfile,
    sky_style: SkyStyle,
) -> Result<()> {
    let scene = TrackScene::from_track(&loaded.track, profile);
    loaded.gpu = GpuTrack::upload(rl, thread, &scene, profile)?;
    loaded.sky = GpuSky::upload(rl, thread, &scene.sky, profile, sky_style)?;
    loaded.scene = scene;
    loaded.profile = profile;
    loaded.sky_style = sky_style;
    Ok(())
}

fn save_screenshot(rl: &RaylibHandle, thread: &RaylibThread, path: &Path) -> Result<()> {
    let path_str = path
        .to_str()
        .context("screenshot path is not valid UTF-8")?;
    rl.load_image_from_screen(thread).export_image(path_str);
    ensure!(path.exists(), "could not write {}", path.display());
    log::info!("saved {}", path.display());
    Ok(())
}
