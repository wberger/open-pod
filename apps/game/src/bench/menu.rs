// SPDX-License-Identifier: GPL-3.0-or-later
//! `--bench-menu SCENE`: a menu left alone or clicked at fixed frames, for its border, its
//! previews' changes and its 3-D views.
//!
//! ```text
//!  frame   0 ──── 30 ────── 90 ────── 150 ─ … ─ FRAMES
//!               click 0    click 1    click 2 …    each starts a preview's change
//! ```

use std::path::PathBuf;

use anyhow::Result;
use clap::ValueEnum;
use open_pod_menu::{CarView, FrontEnd, MenuFrame, MenuId, MenuInput, TestOption};
use raylib::prelude::*;

use crate::cli::Cli;
use crate::race_loop::{numbered_shot, save_screenshot};

/// What a menu frame stands for: one step of the menus' 60 Hz animations.
const FRAME_MS: u32 = 1000 / 60;
pub(crate) const FRAME_MICROS: u64 = FRAME_MS as u64 * 1000;

/// The graphics screen's three shots of 6 s, after the warm-up.
const FRAMES: u32 = super::WARM_UP_FRAMES as u32 + 3 * 6 * 1000 / FRAME_MS;

/// The menu is drawn, its first frame's input dropped, before the first click.
const FIRST_CLICK: u32 = 30;

const SEED: u32 = 1;

/// The menus measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum MenuScene {
    /// The main menu: the running border.
    MainBorder,
    /// The same without its border: the difference is its cost.
    MainNoBorder,
    /// The options: the pulsing border.
    OptionsBorder,
    /// The car menu's portraits, another car every 2 s.
    CarsPortrait,
    /// Its turning models: each loaded, then faded in.
    CarsModel,
    /// The track menu, another track every second: the preview squeezed.
    Tracks,
    /// The lobby, another track every second: the preview dissolved in blocks.
    Lobby,
    /// The graphics options: the style's preview, a track with its sky.
    Graphics,
}

impl MenuScene {
    fn menu(self) -> MenuId {
        match self {
            Self::MainBorder | Self::MainNoBorder => MenuId::Main,
            Self::OptionsBorder => MenuId::Options,
            Self::CarsPortrait | Self::CarsModel => MenuId::Cars,
            Self::Tracks => MenuId::Tracks,
            Self::Lobby => MenuId::Lobby,
            Self::Graphics => MenuId::Graphics,
        }
    }

    /// The car menu's pictures the scene wants, if it is one of its.
    pub(crate) fn cars(self) -> Option<CarView> {
        match self {
            Self::CarsPortrait => Some(CarView::Portrait),
            Self::CarsModel => Some(CarView::Model),
            _ => None,
        }
    }

    /// The frames from a click to the next, and what the `n`th clicks.
    fn click(self, n: usize) -> Option<(u32, TestOption)> {
        /// Boxes clicked in turn: never the one shown.
        const BOXES: usize = 4;
        match self {
            Self::CarsPortrait | Self::CarsModel => Some((120, TestOption::NextCar)),
            Self::Tracks => Some((60, TestOption::TrackBox(n % BOXES))),
            Self::Lobby => Some((60, TestOption::LobbyBox(n % BOXES))),
            Self::MainBorder | Self::MainNoBorder | Self::OptionsBorder | Self::Graphics => None,
        }
    }
}

/// A scene played: the input in place of the player's.
pub(crate) struct MenuPlayer {
    scene: MenuScene,
    frame: u32,
    clicks: usize,
    report: PathBuf,
    /// `--screenshot` and `--screenshot-every`, in frames.
    shots: Option<(PathBuf, u32)>,
}

/// Whether a scene goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scene {
    Running,
    Over,
}

impl MenuPlayer {
    /// The command line's scene, its menu opened.
    pub(crate) fn from_cli(cli: &Cli, front_end: &mut FrontEnd) -> Option<Self> {
        let (scene, report) = (cli.bench_menu?, cli.bench.clone()?);
        front_end.seed(SEED);
        front_end.open(scene.menu());
        Some(Self {
            scene,
            frame: 0,
            clicks: 0,
            report,
            shots: cli.screenshot.clone().zip(cli.screenshot_every),
        })
    }

    /// The next frame's input.
    pub(crate) fn input(&mut self, front_end: &FrontEnd) -> MenuInput {
        let frame = self.frame;
        self.frame += 1;
        let mut input = MenuInput::default();
        if let Some((every, option)) = self.scene.click(self.clicks)
            && frame == FIRST_CLICK + every * self.clicks as u32
        {
            self.clicks += 1;
            input = front_end.click_on(option);
        }
        input.elapsed_ms = FRAME_MS;
        input
    }

    /// The scene without a border: the main menu's only lines are its border's.
    pub(crate) fn hide_border(&self, frame: &mut MenuFrame) {
        if self.scene == MenuScene::MainNoBorder {
            frame.spans.clear();
        }
    }

    /// After a frame: its screenshot if due; after the last the report.
    pub(crate) fn frame_drawn(&self, rl: &RaylibHandle, thread: &RaylibThread) -> Result<Scene> {
        if let Some((path, every)) = &self.shots
            && self.frame.is_multiple_of(*every)
        {
            save_screenshot(rl, thread, &numbered_shot(path, self.frame))?;
        }
        if self.frame < FRAMES {
            return Ok(Scene::Running);
        }
        super::note("menu", format!("{:?}", self.scene));
        super::finish(&self.report, super::Screen::of(rl))?;
        Ok(Scene::Over)
    }
}
