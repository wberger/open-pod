// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive 3-D viewer for the POD car models (`.BV3` / `.BV4`).

mod app_state;
mod cli;
mod command;
mod input;
mod ui;

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use open_pod_data::{CarEntry, DirSource, GameData, locate_data_dir};
use open_pod_formats::car::Car;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{SceneOptions, VehicleScene};
use open_pod_render::{CarLook, GpuScene, OrbitCamera, draw};
use raylib::prelude::*;

use crate::app_state::AppState;
use crate::cli::Cli;
use crate::ui::CarInfo;

const BACKGROUND: Color = Color::new(40, 44, 52, 255);
const GRID_SIZE: i32 = 20;
/// Frames rendered before a `--screenshot` is taken, so the swap chain is filled.
const SCREENSHOT_FRAMES: u32 = 3;

/// The car currently on screen, or why it could not be shown.
struct Shown {
    index: usize,
    /// The render profile the GPU data was built for.
    profile: RenderProfile,
    content: Result<(Car, GpuScene), String>,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();

    let root = locate_data_dir(cli.data.as_deref())
        .context("POD data directory not found; pass --data or set OPEN_POD_DATA_DIR")?;
    log::info!("using data in {}", root.display());
    let data = GameData::new(DirSource::new(root));
    let cars = data.cars(cli.variant.into())?;
    ensure!(!cars.is_empty(), "no {:?} car files found", cli.variant);
    let start = match &cli.car {
        Some(name) => match cars.iter().position(|c| c.id.eq_ignore_ascii_case(name)) {
            Some(i) => i,
            None => bail!("car {name} not found"),
        },
        None => 0,
    };

    let (mut rl, thread) = raylib::init()
        .size(1280, 800)
        .title("open-pod car viewer")
        .resizable()
        .msaa_4x()
        .log_level(TraceLogLevel::LOG_WARNING)
        .build();
    rl.set_target_fps(60);

    let mut state = AppState::new(cars.len(), start);
    state.profile = cli.profile();
    let mut shown: Option<Shown> = None;
    let mut frame = 0;
    while !rl.window_should_close() {
        for command in input::poll(&rl) {
            state.apply(command);
        }
        if shown.as_ref().is_none_or(|s| s.index != state.car_index) {
            // Free the previous car's GPU resources before uploading the next one.
            drop(shown.take());
            shown = Some(show(
                &mut rl,
                &thread,
                &data,
                &cars[state.car_index],
                &mut state,
            ));
        }
        let shown = shown.as_mut().expect("a car was just loaded");
        if shown.profile != state.profile {
            switch_profile(&mut rl, &thread, shown, state.profile);
        }
        render(&mut rl, &thread, &cars[shown.index], shown, &state);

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

/// Loads, converts and uploads a car; on success also re-frames the camera.
fn show(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    data: &GameData<DirSource>,
    entry: &CarEntry,
    state: &mut AppState,
) -> Shown {
    let content = (|| -> Result<_> {
        let car = data.load_car(entry)?;
        let scene = VehicleScene::from_car(&car, state.profile);
        // Frame the intact car so the camera does not jump when toggling damage or LOD.
        let (lo, hi) = scene
            .bounds(&SceneOptions::default())
            .context("car has no visible geometry")?;
        state.frame(lo, hi);
        let gpu = GpuScene::upload(rl, thread, &scene, state.profile, CarLook::Solid)?;
        log::info!("showing {} ({})", car.name, entry.path());
        Ok((car, gpu))
    })()
    .map_err(|e| {
        log::error!("{}: {e:#}", entry.path());
        format!("{e:#}")
    });
    if content.is_err() {
        state.camera = OrbitCamera::default();
    }
    Shown {
        index: state.car_index,
        profile: state.profile,
        content,
    }
}

/// Rebuilds the shown car for another render profile. The camera stays where it is.
fn switch_profile(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    shown: &mut Shown,
    profile: RenderProfile,
) {
    shown.profile = profile;
    if let Ok((car, gpu)) = &mut shown.content {
        let scene = VehicleScene::from_car(car, profile);
        match GpuScene::upload(rl, thread, &scene, profile, CarLook::Solid) {
            Ok(uploaded) => *gpu = uploaded,
            Err(e) => shown.content = Err(format!("{e:#}")),
        }
    }
}

fn render(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    entry: &CarEntry,
    shown: &Shown,
    state: &AppState,
) {
    let mut d = rl.begin_drawing(thread);
    d.clear_background(BACKGROUND);
    {
        let mut d3 = d.begin_mode3D(state.camera.to_camera3d());
        if state.grid {
            draw::ground_grid(&mut d3, GRID_SIZE);
            draw::axes(&mut d3, 1.0);
        }
        if let Ok((_, gpu)) = &shown.content {
            gpu.draw(&mut d3, &state.scene, state.fill());
        }
    }
    let info = match &shown.content {
        Ok((car, _)) => CarInfo::Loaded(car),
        Err(message) => CarInfo::Failed(message),
    };
    ui::draw(&mut d, entry, &info, state);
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
