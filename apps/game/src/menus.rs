// SPDX-License-Identifier: GPL-3.0-or-later
//! The front end in the window: `BETAMNU.BIN`'s menus until a race starts.

use std::sync::mpsc::Sender;
use std::time::Instant;

use anyhow::{Context, Result};
use open_pod_audio::{Command, Director, Listener, Source, SourceId};
use open_pod_data::{
    AssetSource, GHOST_RANKS, GameData, Language, RecordTable, TrackDirection, TrackRef,
};
use open_pod_formats::AssetVariant;
use open_pod_formats::car_list::CarListEntry;
use open_pod_formats::image::MenuImage;
use open_pod_formats::records::Records;
use open_pod_hud::HudFonts;
use open_pod_input::{Key, Source as InputSource};
use open_pod_menu::{
    Action, Antialiasing, AssetGroups, Assets, BORROWED_IMAGES, CarChoice, CarLists, Catalog,
    ChampionshipRace, ChampionshipRequest, Columns, ControlTexts, EditKey, FrontEnd, GhostLine,
    GhostTransfer, LOADING_SCREEN, LoadingBar, MenuId, MenuInput, MusicPlayer, Outcome,
    PLAYER_IMAGE_MENU, PLAYER_IMAGES, RaceChoice, RaceResults, RaceTrack, RecordCell, RecordRow,
    RecordsOrigin, RecordsRequest, ResultTexts, Settings, SoundSettings, Start, TEST_TRACK,
    TrackChoice, TrackInfoTexts, TrackRecordsRequest, loading_frame,
};
use open_pod_physics::{DamageMode, Difficulty, RunKind};
use open_pod_render::GpuMenu;
use raylib::prelude::*;

use crate::bench::menu::{MenuPlayer, Scene as BenchScene};
use crate::bench::{self, Pass, Section};
use crate::championship_files::{self, CarsRecord};
use crate::cinema::{Cinema, Ending};
use crate::cli::Cli;
use crate::display::Display;
use crate::frame_stats::{FrameStats, Phase, Scene};
use crate::hud::GameHud;
use crate::net::DataDigest;
use crate::pads::Pads;
use crate::race_loop::Peripherals;
use crate::session::Session;
use crate::speakers::{SoundOutput, Speakers};
use crate::{RaceMode, RaceSetup, SecondPlayer};

const SCREEN_WIDTH: f32 = 640.0;
const SCREEN_HEIGHT: f32 = 480.0;
/// A track's previews take sprite ids from `627 + 3·track`, a car's from `600 + 3·slot`; a bonus
/// car's from here, clear of every screen's (up to 504), track's and the player images'.
/// The game loads one bonus car's at a time, at 624.
const TRACK_PREVIEWS: i32 = 627;
const CAR_PREVIEWS: i32 = 600;
const BONUS_PREVIEWS: i32 = 2048;
const PREVIEW_STRIDE: i32 = 3;
/// Player 2's place in the names.
const SECOND_PLAYER: usize = 1;
/// The menus' dictionary, and its section of the results screens.
const MENU_TEXTS: &str = "DIC_MNU";
/// Computer drivers without `settings.toml`: the most.
const DEFAULT_OPPONENTS: u8 = 7;
const RESULT_SECTION: &str = "ENDRACE";
const INFO_SECTION: &str = "INFOS";
/// Metres in a kilometre: the length's unit when the dictionary gives none.
const KILOMETRE: u32 = 1000;
/// The text waiting for the other machines.
const WAIT_KEY: &str = "WAITOP";

/// The loading screen, shown since `opened`, its bar as far as the race has loaded.
pub(crate) struct Loading {
    opened: Instant,
    waiting: String,
    bar: LoadingBar,
}

/// A championship race's cars: the humans' by file, then the rivals' by place in the
/// catalog.
#[derive(Clone, Copy)]
pub(crate) struct GridCars<'a> {
    pub(crate) humans: &'a [&'a str],
    pub(crate) rivals: &'a [usize],
}

/// What the loading screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadingShown {
    /// The bar as far as loaded.
    Loading,
    /// The bar as loaded, full by then; the others still loading.
    LoadedWaiting,
    /// The bar empty, the others still picking: the meeting before the load.
    Meeting,
}

/// The front end with its images.
pub(crate) struct Menus {
    front_end: FrontEnd,
    gpu: GpuMenu,
    language: Language,
    /// The options' sounds, if there is a device and `FIX.MEG`.
    sounds: Option<MenuSounds>,
    /// A championship's cars across its races.
    championship: ChampionshipCars,
    /// What shows the films the front end asks for.
    cinema: Option<Cinema>,
    /// Where the options' volume and sides go.
    output: SoundOutput,
    /// The options as `settings.toml` last had them.
    saved: Settings,
    /// The race and bonus cars' records, for saving the lists the car swap leaves.
    car_records: Vec<CarListEntry>,
    /// Testing (`--menu`, `--screenshot`): where the menu's picture goes.
    screenshot: Option<std::path::PathBuf>,
    /// Testing (`--frame-stats`).
    stats: FrameStats,
    /// The 3-D views the menus show.
    views: crate::menu_views::MenuViews,
    /// The network's session, and its race until it starts.
    lobby: NetworkLobby,
    /// Testing (`--bench-menu`): the scene played in place of the player.
    bench: Option<MenuPlayer>,
}

/// A championship's cars across its races.
#[derive(Default)]
struct ChampionshipCars {
    /// The damage between its races.
    carried: crate::carry::CarriedDamage,
    /// The cars as a save keeps them.
    cars: CarsRecord,
    /// A network championship's racers.
    entrants: crate::net_entrants::Entrants,
}

/// The network's session, and its race until every machine has picked and the host starts.
#[derive(Default)]
struct NetworkLobby {
    /// The sockets behind the network menus.
    network: crate::net::Network,
    /// The game data's digest, once a session was asked for.
    digest: Option<DataDigest>,
    /// A session's race chosen here, waiting for the host's start.
    waiting: Option<Box<RaceChoice>>,
    /// The loading screen shown meanwhile.
    screen: Option<Loading>,
    /// The host's start, for the race to come.
    seated: Option<crate::net_meet::Seated>,
}

/// Testing: the frames drawn before the screenshot, so the images are in.
const SCREENSHOT_FRAMES: u32 = 10;

/// Plays the menus' `FIX.MEG` events without a place (source 1).
struct MenuSounds {
    director: Director,
    out: Sender<Command>,
}

impl MenuSounds {
    fn play(&mut self, events: Vec<u16>) {
        for event in events {
            self.director.play(
                event,
                SourceId::Screen,
                Source::default(),
                &[Listener::default()],
            );
        }
        for command in self.director.drain() {
            // Only fails when the device's thread has gone: then nothing is heard anyway.
            let _ = self.out.send(command);
        }
    }
}

impl Menus {
    /// Loads the menus, the catalog and every preview; starts on the main menu with the command
    /// line's track, car and options.
    pub(crate) fn load<S: AssetSource>(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
        cli: &Cli,
        settings: Settings,
        speakers: &Speakers,
        window_antialiasing: Antialiasing,
    ) -> Result<Self> {
        let menus = data.load_menus()?;
        let font_file = data.load_menu_fonts()?;
        let (catalog, car_records) = catalog(data)?;

        let language = settings.language;
        let previews = previews(data, &catalog, language)?;
        let gpu = GpuMenu::upload(
            rl,
            thread,
            &font_file,
            previews.iter().map(|(id, image)| (*id, image)),
        )
        .context("menu images")?;

        let dictionary = data.load_dictionary(language, MENU_TEXTS)?;
        let text = |key: &str| dictionary.text(RESULT_SECTION, key).to_owned();
        let result_texts = ResultTexts {
            ranking: text("CLASST"),
            track: text("TRACK"),
            best_lap: text("BESTLAP"),
            your_best: text("YOURBST"),
            players_best: text("PBESTLP"),
            all_time: text("RBESTXL"),
            all_time_laps: text("RBESTL"),
            hall_of_fame: text("TA_HOF"),
            best_sectors: text("BESTINT"),
            virtual_lap: [text("VIRT1"), text("VIRT2")],
            best_total: text("BEST3L"),
            race_results: text("PILORAN"),
            overall: text("PILOGEN"),
            ranking_after: [text("RANKX1"), text("RANKX2")],
            teams_race: text("TEAMRAN"),
            teams_overall: text("TEAMGEN"),
            columns: Columns {
                rank: text("RANK"),
                name: text("NAME"),
                time: text("TIME"),
                best: text("BEST"),
                points: text("POINTS"),
                team: text("TEAM"),
                pilot_rank: text("PILRANK"),
            },
            lap_record: text("RECLAP"),
            penalty: text("PENALTY"),
        };
        let info = |key: &str| dictionary.text(INFO_SECTION, key).to_owned();
        let track_texts = TrackInfoTexts {
            distance: info("KM"),
            metres_per_unit: info("UNIT").parse().unwrap_or(KILOMETRE),
            laps: info("LAPS"),
        };
        let start = start(&settings, &catalog);
        let fonts = HudFonts::new(&font_file);
        let assets = asset_groups(data, &catalog);
        let mut front_end = FrontEnd::new(&menus, fonts, catalog, settings.clone(), start)
            .with_monitor(crate::display::monitor())
            .with_window_antialiasing(window_antialiasing)
            .with_assets(assets);
        if let Some(menu) = cli.menu {
            front_end.open(MenuId::from(menu));
        }
        let bench = MenuPlayer::from_cli(cli, &mut front_end);
        Ok(Self {
            front_end: front_end
                .with_result_texts(result_texts)
                .with_track_texts(track_texts)
                .with_bindings(crate::input::load_bindings(data))
                .with_control_texts(ControlTexts::from_dictionary(
                    &dictionary,
                    pad_word(language),
                )),
            gpu,
            language,
            sounds: menu_sounds(data, speakers),
            championship: ChampionshipCars::default(),
            cinema: None,
            output: speakers.output_settings().clone(),
            saved: settings,
            car_records,
            screenshot: cli.menu.and(cli.screenshot.clone()),
            stats: FrameStats::new(cli.frame_stats, None),
            views: crate::menu_views::MenuViews::new(),
            lobby: NetworkLobby::default(),
            bench,
        })
    }

    /// Saves the car lists the car swap left: the races and the next start take them from the save
    /// folder.
    fn save_car_lists<S: AssetSource>(&self, data: &GameData<S>, lists: &CarLists) {
        let records = |files: &[String]| -> Vec<CarListEntry> {
            files
                .iter()
                .filter_map(|file| self.car_records.iter().find(|car| &car.file == file))
                .cloned()
                .collect()
        };
        if let Err(error) = data.save_car_lists(&records(&lists.race), &records(&lists.bonus)) {
            log::warn!("car lists not saved: {error}");
        }
    }

    pub(crate) fn with_cinema(mut self, cinema: Cinema) -> Self {
        self.cinema = Some(cinema);
        self
    }

    /// Runs the menus until the player starts a race or quits; `None` when the window closes.
    pub(crate) fn run<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
        peripherals: &mut Peripherals<'_>,
    ) -> Result<Option<Outcome>> {
        self.frames(rl, thread, data, peripherals.pads, &mut peripherals.display)
    }

    /// A session's race waits for every machine's cars and the host's start: the network's
    /// frame, and the race once started.
    fn meet<S: AssetSource>(
        &mut self,
        data: &GameData<S>,
        outcome: Option<&Outcome>,
    ) -> Option<Outcome> {
        if let Some(Outcome::Race(choice)) = outcome
            && self.front_end.role() != open_pod_menu::Role::Alone
        {
            let setup = self.race_setup(choice);
            let start = crate::net_start::NetStart::new(&setup);
            self.lobby
                .network
                .pick(crate::net_start::picks(&setup), start);
            self.lobby.waiting = Some(choice.clone());
        }
        // Read once, when a session is first asked for: the 3dfx files, 69 MB shipped.
        let known = &mut self.lobby.digest;
        let mut digest = || {
            *known.get_or_insert_with(|| match data.network_digest() {
                Ok(digest) => DataDigest::Of(digest),
                Err(error) => {
                    log::warn!("no network play: {error}");
                    DataDigest::No3dfxData
                }
            })
        };
        self.lobby.network.frame(&mut self.front_end, &mut digest);
        // The session gone: back to the menus.
        if !self.lobby.network.picked() {
            self.lobby.waiting = None;
        }
        let seated = self.lobby.network.take_start()?;
        let choice = self.lobby.waiting.take()?;
        self.lobby.seated = Some(seated);
        Some(Outcome::Race(choice))
    }

    /// The internet's tickets go by the clipboard: the host's copied, a client's read.
    fn clipboard(&mut self, rl: &mut RaylibHandle) {
        // Only while ours: a ticket is copied elsewhere, then the window taken back.
        if rl.is_window_focused() && self.lobby.network.wants_paste() {
            self.lobby.network.paste(crate::clipboard::text(rl));
        }
        if let Some(ticket) = self.lobby.network.take_copy() {
            match rl.set_clipboard_text(&ticket) {
                Ok(()) => self.front_end.key_copied(),
                Err(error) => log::warn!("the ticket not copied: {error}"),
            }
        }
    }

    /// The front end's frame on this frame's input.
    fn update(
        &mut self,
        rl: &mut RaylibHandle,
        pads: &mut Pads,
        elapsed_ms: u32,
    ) -> Option<Outcome> {
        if let Some(player) = &mut self.bench {
            let input = player.input(&self.front_end);
            return self.front_end.update(&input);
        }
        // The front end drops the keys of its first frame after a race.
        pads.poll();
        if self.lobby.waiting.is_some() {
            // The menu is left: its timers run, its keys do not.
            return self.front_end.update(&MenuInput {
                elapsed_ms,
                ..MenuInput::default()
            });
        }
        if !self.front_end.capturing() {
            return self.front_end.update(&input(rl, pads, elapsed_ms));
        }
        // The press that gives the source is not the menu's.
        match captured(rl, pads) {
            Some(source) => {
                self.front_end.capture(source);
                None
            }
            None => self.front_end.update(&waiting_input(rl, elapsed_ms)),
        }
    }

    /// The loading screen while the session's machines meet: the bar empty, WAITOP blinking.
    fn draw_meeting<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
    ) -> Result<()> {
        let screen = match self.lobby.screen.take() {
            Some(screen) => screen,
            None => self.open_loading(rl, thread, data)?,
        };
        self.draw_loading(rl, thread, &screen, LoadingShown::Meeting);
        self.lobby.screen = Some(screen);
        Ok(())
    }

    /// The menu frames until an outcome: poll the input and the network, serve what the
    /// front end asks for, draw.
    fn frames<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
        pads: &mut Pads,
        display: &mut Display,
    ) -> Result<Option<Outcome>> {
        let mut clock = MenuClock::new(Instant::now());
        let mut drawn = 0;
        if self.bench.is_some() {
            bench::start(bench::menu::FRAME_MICROS);
        }
        while !rl.window_should_close() {
            let frame_started = Instant::now();
            let elapsed_ms = clock.elapsed_ms(frame_started);

            let update = || self.update(rl, pads, elapsed_ms);
            let outcome = bench::time(Section::MenuUpdate, update);
            self.clipboard(rl);
            if let Some(race) = self.meet(data, outcome.as_ref()) {
                self.lobby.screen = None;
                return Ok(Some(race));
            }
            // Chosen: the loading screen waits for the others, not the menu.
            if self.lobby.waiting.is_some() {
                self.draw_meeting(rl, thread, data)?;
                continue;
            }
            self.lobby.screen = None;

            self.keep_options(rl, data, display);
            self.save_requested(data);
            if let Some(showing) = self.front_end.take_showing()
                && let Some(cinema) = &self.cinema
            {
                if cinema.show(rl, thread, pads, showing)? == Ending::Closed {
                    return Ok(None);
                }
                clock = MenuClock::new(Instant::now());
            }
            if let Some(url) = self.front_end.take_link() {
                raylib::open_url(url);
            }
            if let Some(outcome) = outcome {
                return Ok(Some(outcome));
            }
            self.look_up_requested(data);

            self.draw_menu(rl, thread, data)?;
            bench::add(Section::Frame, frame_started.elapsed());
            bench::frame_end();
            if let Some(player) = &self.bench
                && player.frame_drawn(rl, thread)? == BenchScene::Over
            {
                return Ok(Some(Outcome::Quit));
            }
            drawn += 1;
            if drawn == SCREENSHOT_FRAMES
                && let Some(path) = &self.screenshot
            {
                crate::race_loop::save_screenshot(rl, thread, path)?;
                return Ok(Some(Outcome::Quit));
            }
        }
        Ok(None)
    }

    /// The options take effect: the sound's volume, the window, the options' sounds; a
    /// changed option goes to the file at once, as the original's to `Ubi.ini`.
    fn keep_options<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        data: &GameData<S>,
        display: &mut Display,
    ) {
        self.output.set(self.front_end.settings().sound);
        if *self.front_end.settings() != self.saved {
            self.saved = self.front_end.settings().clone();
            save_settings(data, &self.saved);
        }
        display.apply(rl, &self.front_end.settings().graphics);
        if let Some(sounds) = &mut self.sounds {
            sounds.play(self.front_end.take_sounds());
        }
    }

    /// The files the front end changed: setups, controls, car lists, championship saves.
    fn save_requested<S: AssetSource>(&mut self, data: &GameData<S>) {
        // A setup saved into a slot goes to its car's file at once.
        for (car, slots) in self.front_end.take_saves() {
            if let Err(error) = data.save_setup_slots(&car, &slots) {
                log::warn!("setups of {car} not saved: {error}");
            }
        }
        if let Some(bindings) = self.front_end.take_bindings()
            && let Err(error) = data.save_controls(&bindings.to_toml())
        {
            log::warn!("controls not saved: {error}");
        }
        if let Some(lists) = self.front_end.take_car_lists() {
            self.save_car_lists(data, &lists);
        }
        if let Some(request) = self.front_end.take_championship_request() {
            self.championship_files(data, request);
        }
    }

    /// The ghosts moved and the records and ghost lists read that the front end asked for.
    fn look_up_requested<S: AssetSource>(&mut self, data: &GameData<S>) {
        if let Some(transfer) = self.front_end.ghost_transfer_wanted() {
            transfer_ghosts(data, &transfer);
        }
        if let Some(request) = self.front_end.records_wanted() {
            self.front_end.show_records(records_page(data, &request));
        }
        if let Some(request) = self.front_end.track_records_wanted() {
            self.front_end
                .show_track_records(&track_records(data, &request));
        }
        // The Top 5 view lists the track's ghosts, re-sorted.
        if let Some(track) = self.front_end.ghost_list_wanted() {
            let track = TrackRef::new(&track, self.front_end.track_direction());
            self.front_end.show_ghost_list(ghost_list(data, track));
        }
    }

    /// The menu's frame on the screen: its images, texts and 3-D views.
    fn draw_menu<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
    ) -> Result<()> {
        let (mut frame, views) = bench::time(Section::MenuFrame, || {
            (self.front_end.frame(), self.front_end.model_views())
        });
        if let Some(player) = &self.bench {
            player.hide_border(&mut frame);
        }
        bench::time(Section::MenuLoad, || -> Result<()> {
            if self.gpu.screen() != Some(frame.menu)
                && let Some(images) = data.load_menu_screen(self.language, frame.menu)?
            {
                self.gpu.set_screen(rl, thread, frame.menu, &images)?;
            }
            let style = self.front_end.settings().graphics.style;
            self.views.prepare(rl, thread, data, &views, style);
            Ok(())
        })?;
        self.stats.mark(Scene::Menu, Phase::Update);
        bench::gpu_begin();
        let mut d = rl.begin_drawing(thread);
        d.clear_background(Color::BLACK);
        bench::gpu_pass(Pass::Clear);
        let screen = (d.get_screen_width(), d.get_screen_height());
        bench::time(Section::MenuDraw, || {
            self.gpu
                .draw(&mut d, screen, self.front_end.fonts(), &frame);
        });
        bench::gpu_pass(Pass::Menu);
        bench::time(Section::MenuViews, || {
            self.views.draw(&mut d, screen, &views);
        });
        bench::gpu_pass(Pass::MenuViews);
        self.stats.mark(Scene::Menu, Phase::Draw);
        bench::time(Section::Swap, move || drop(d));
        bench::gpu_end();
        self.stats.mark(Scene::Menu, Phase::Present);
        Ok(())
    }

    /// The race the front end chose.
    pub(crate) fn race_setup(&self, choice: &RaceChoice) -> RaceSetup {
        let catalog = self.front_end.catalog();
        RaceSetup {
            mode: match choice.track {
                RaceTrack::Listed(_) => RaceMode::Race,
                RaceTrack::Test => RaceMode::TestDrive,
            },
            kind: choice.kind,
            style: self.front_end.settings().graphics.style,
            rumble: self.front_end.settings().rumble,
            direction: choice.direction,
            ghosts: choice.ghosts.clone(),
            track: match choice.track {
                RaceTrack::Listed(track) => catalog.tracks[track].file.clone(),
                RaceTrack::Test => TEST_TRACK.to_owned(),
            },
            car: catalog.cars[choice.car].file.clone(),
            settings: Some(choice.settings),
            gearbox: choice.gearbox,
            difficulty: choice.options.difficulty,
            damage: choice.options.damage,
            opponents: choice.options.opponents,
            laps: choice.laps,
            player: choice.options.players[choice.driver.index()].clone(),
            language: choice.options.language,
            camera: choice.options.camera,
            players: choice.players,
            second: choice.second.map(|second| SecondPlayer {
                name: choice.options.players[SECOND_PLAYER].clone(),
                car: catalog.cars[second.car].file.clone(),
                settings: Some(second.settings),
                gearbox: second.gearbox,
            }),
            split: choice.options.split,
            split_cameras: choice.options.split_cameras,
            championship: choice.championship,
            finish: choice.finish,
            network: None,
        }
    }

    /// The attract cycle's demo race: its track's laps, the menus' settings.
    pub(crate) fn demo_setup(&self, choice: open_pod_menu::DemoChoice) -> crate::demo::DemoSetup {
        let track = &self.front_end.catalog().tracks[choice.track];
        let options = self.front_end.settings();
        crate::demo::DemoSetup {
            track: track.file.clone(),
            screen: choice.views,
            split: options.split,
            difficulty: options.difficulty,
            damage: options.damage,
            laps: track.laps,
            language: options.language,
            style: options.graphics.style,
        }
    }

    /// Back from the demo race.
    pub(crate) fn after_demo(&mut self) {
        self.front_end.after_demo();
    }

    /// The pause menu over a race, until it resumes, is given up or the game quits.
    pub(crate) fn pause<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
        peripherals: &mut Peripherals<'_>,
    ) -> Result<Option<Outcome>> {
        self.front_end.pause();
        self.run(rl, thread, data, peripherals)
    }

    /// Back from a race: its results, or the main menu.
    /// The camera a race ended with, kept for the next and written at once: the game may
    /// quit before the menus show again.
    pub(crate) fn keep_cameras<S: AssetSource>(
        &mut self,
        data: &GameData<S>,
        cameras: &[open_pod_physics::CameraMode],
    ) {
        match *cameras {
            [single] => self.front_end.set_camera(single),
            [one, two] => self.front_end.set_split_cameras([one, two]),
            _ => return,
        }
        self.saved = self.front_end.settings().clone();
        save_settings(data, &self.saved);
    }

    /// Shows the loading screen: its image, the bar empty.
    pub(crate) fn open_loading<S: AssetSource>(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
    ) -> Result<Loading> {
        let images = data
            .load_preview(&LOADING_SCREEN.to_string())?
            .context("no loading image")?;
        self.gpu.set_screen(rl, thread, LOADING_SCREEN, &images)?;
        let language = self.front_end.settings().language;
        let waiting = data
            .load_dictionary(language, open_pod_data::GAME_TEXTS)?
            .text(crate::hud::MESSAGES, WAIT_KEY)
            .to_owned();
        let loading = Loading {
            opened: Instant::now(),
            waiting,
            bar: LoadingBar::Empty,
        };
        self.draw_loading(rl, thread, &loading, LoadingShown::Loading);
        Ok(loading)
    }

    /// The race loaded as far as `bar` shows.
    pub(crate) fn show_loading(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        loading: &mut Loading,
        bar: LoadingBar,
    ) {
        loading.bar = bar;
        self.draw_loading(rl, thread, loading, LoadingShown::Loading);
    }

    /// Shows the full loading screen, the waiting text blinking: the others still load.
    pub(crate) fn draw_waiting(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        loading: &Loading,
    ) {
        self.draw_loading(rl, thread, loading, LoadingShown::LoadedWaiting);
    }

    fn draw_loading(
        &mut self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        loading: &Loading,
        shown: LoadingShown,
    ) {
        let waiting = Some(loading.waiting.as_str());
        let (bar, waiting) = match shown {
            LoadingShown::Loading => (loading.bar, None),
            LoadingShown::LoadedWaiting => (loading.bar, waiting),
            LoadingShown::Meeting => (LoadingBar::Empty, waiting),
        };
        let frame = loading_frame(
            elapsed_ms(loading.opened),
            bar,
            waiting,
            self.front_end.fonts(),
        );
        let mut d = rl.begin_drawing(thread);
        d.clear_background(Color::BLACK);
        let screen = (d.get_screen_width(), d.get_screen_height());
        self.gpu
            .draw(&mut d, screen, self.front_end.fonts(), &frame);
    }

    /// Whether every machine of the session has loaded the race.
    pub(crate) fn racing(&self) -> bool {
        self.lobby.network.racing()
    }

    pub(crate) fn after_race(&mut self, results: Option<RaceResults>) {
        self.lobby.network.race_over();
        self.front_end.after_race(results);
    }

    /// A network championship's results by entrant, not by this race's racer.
    pub(crate) fn renumber(&self, results: &mut RaceResults) {
        self.championship.entrants.renumber(results);
    }

    /// This machine leaves its session for the main menu.
    pub(crate) fn quit_session(&mut self) {
        self.front_end.quit_session();
    }

    /// A session's race: the host's start, this machine's humans viewed.
    pub(crate) fn seat_network(&mut self, setup: &mut RaceSetup) {
        if let Some(seated) = self.lobby.seated.take() {
            seated.start.seat(setup, seated.mine, seated.route);
        }
    }

    /// A session's race frame: the network's barrier, then the lockstep.
    pub(crate) fn race_frame(
        &mut self,
        race: &mut crate::net_race::NetRace,
        local: crate::net_race::LocalFrame<'_>,
    ) -> std::io::Result<()> {
        self.lobby.network.race_frame(race, local)
    }

    /// A championship race's grid, by racer (humans on `slots` in a session): after the first race
    /// the last result reversed, on a restart the race's own; `None` for the usual.
    pub(crate) fn championship_grid(
        &mut self,
        race: ChampionshipRace,
        slots: &[u8],
        racers: usize,
    ) -> Option<Vec<usize>> {
        if race.grid == open_pod_menu::Grid::Standard {
            return None;
        }
        let last = self.championship.entrants.reseat(slots, racers, race.race);
        Some(crate::grid::reversed(
            &self.championship.cars.grid_ranks(race.grid, &last),
        ))
    }

    /// A championship race begins: the cars take their entrants' damage (humans on `slots`
    /// in a session); their cars and grid are kept.
    pub(crate) fn start_championship_race(
        &mut self,
        race: ChampionshipRace,
        session: &mut Session,
        cars: GridCars<'_>,
        slots: &[u8],
    ) {
        let order = self
            .championship
            .entrants
            .seat(slots, session.cars.len(), race.race);
        self.championship
            .carried
            .start_race(race, &mut session.cars, order);
        let catalog = self.front_end.catalog();
        let slot = |file: &&str| {
            catalog
                .cars
                .iter()
                .position(|c| c.file.eq_ignore_ascii_case(file))
                .unwrap_or_default()
        };
        let cars: Vec<usize> = (cars.humans.iter())
            .map(slot)
            .chain(cars.rivals.iter().copied())
            .collect();
        self.championship.cars.start_race(session, &cars);
    }

    /// A championship race ends: the cars' damage and progress kept.
    /// The `CHAMP` cheat: this championship race becomes the last.
    pub(crate) fn make_last_championship_race(&mut self) {
        self.front_end.make_last_championship_race();
    }

    pub(crate) fn end_championship_race(&mut self, session: &Session, hud: &GameHud) {
        self.championship
            .carried
            .end_race(&session.cars, self.championship.entrants.order());
        self.championship
            .cars
            .end_race(session, |mark| hud.damage_mark_look(mark));
    }

    /// The championship files: the slots read, a save written, a save loaded.
    fn championship_files<S: AssetSource>(
        &mut self,
        data: &GameData<S>,
        request: ChampionshipRequest,
    ) {
        match request {
            ChampionshipRequest::Slots(files) => {
                let saves = files
                    .iter()
                    .map(|file| {
                        data.load_championship(file).unwrap_or_else(|error| {
                            log::warn!("{error}");
                            None
                        })
                    })
                    .collect();
                self.front_end.show_championship_slots(saves);
            }
            ChampionshipRequest::Save { file, mut save } => {
                let catalog = self.front_end.catalog();
                championship_files::complete(
                    &mut save,
                    data,
                    catalog,
                    &self.championship.cars,
                    &self.championship.carried,
                );
                if let Err(error) = data.save_championship(&file, &save) {
                    log::warn!("championship not saved: {error}");
                    self.front_end.championship_not_saved();
                }
            }
            ChampionshipRequest::Load(save) => {
                championship_files::take_cars(
                    &save,
                    &mut self.championship.cars,
                    &mut self.championship.carried,
                );
                let results = championship_files::results(&save, data, self.front_end.catalog());
                self.front_end.championship_loaded(results);
            }
        }
    }

    /// The run became the session's own ghost.
    pub(crate) fn own_ghost_kept(&mut self) {
        self.front_end.own_ghost_kept();
    }
}

/// The records screen's page: per track, from the main menu its race best (the difficulty's table),
/// Time Attack's best total and lap; from Time Attack its three best laps. A track without a Time
/// Attack file gets the generated table, as the game's loader makes it.
fn records_page<S: AssetSource>(data: &GameData<S>, request: &RecordsRequest) -> Vec<RecordRow> {
    let cell = |name: &str, time| RecordCell {
        name: name.to_owned(),
        time,
    };
    let lap = |records: &Records, k: usize| {
        records
            .laps
            .get(k)
            .map_or_else(RecordCell::default, |e| cell(&e.name, e.lap))
    };
    let total = |records: &Records| {
        records
            .totals
            .first()
            .map_or_else(RecordCell::default, |e| cell(&e.name, e.total))
    };
    request
        .tracks
        .iter()
        .map(|(track, direction)| {
            let course = TrackRef::new(track, *direction);
            let attack = attack_table(data, course).unwrap_or_default();
            match request.origin {
                RecordsOrigin::TimeAttack => std::array::from_fn(|k| lap(&attack, k)),
                RecordsOrigin::Main => {
                    let table = crate::hud::record_table(RunKind::Race, request.difficulty);
                    let race = data
                        .load_records(&course.records_stem(), table)
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    [total(&race), total(&attack), lap(&attack, 0)]
                }
            }
        })
        .collect()
}

/// The track menu's records: a race's of the difficulty's table, else Time Attack's.
fn track_records<S: AssetSource>(data: &GameData<S>, request: &TrackRecordsRequest) -> Records {
    let track = TrackRef::new(&request.track, request.direction);
    match request.kind {
        RunKind::Race => data
            .load_records(
                &track.records_stem(),
                crate::hud::record_table(request.kind, request.difficulty),
            )
            .ok()
            .flatten(),
        RunKind::TimeAttack | RunKind::FreePractice => attack_table(data, track),
    }
    .unwrap_or_default()
}

/// A track's Time Attack records: as saved or shipped, else generated from the direction's
/// reference times.
fn attack_table<S: AssetSource>(data: &GameData<S>, track: TrackRef<'_>) -> Option<Records> {
    let stem = track.records_stem();
    if let Some(records) = data
        .load_records(&stem, RecordTable::TimeAttack)
        .ok()
        .flatten()
    {
        return Some(records);
    }
    let entry = data
        .tracks(AssetVariant::Voodoo)
        .ok()?
        .into_iter()
        .find(|t| t.id.eq_ignore_ascii_case(track.name))?;
    let mut loaded = data.load_track(&entry).ok()?;
    if track.direction == TrackDirection::Mirrored {
        loaded.forward = loaded.reverse.take()?;
    }
    let sectors = open_pod_physics::Race::new(&loaded, 1, RunKind::TimeAttack)?.sectors();
    crate::race_loop::generated_records(&loaded, sectors)
}

/// The ghost list's import or export; a failure is logged, as the game shows none.
fn transfer_ghosts<S: AssetSource>(data: &GameData<S>, transfer: &GhostTransfer) {
    let done = match transfer {
        GhostTransfer::Import {
            track,
            direction,
            replace,
        } => data.import_ghosts(TrackRef::new(track, *direction), replace),
        GhostTransfer::Export {
            track,
            direction,
            track_index,
            ranks,
        } => data.export_ghosts(TrackRef::new(track, *direction), *track_index as u32, ranks),
    };
    match done {
        Ok(count) => log::info!("{transfer:?}: {count} ghosts"),
        Err(error) => log::warn!("{transfer:?} failed: {error}"),
    }
}

/// A track's ghosts as the Top 5 lists them: total, best lap, driver; none where a file is missing
/// or unreadable.
fn ghost_list<S: AssetSource>(
    data: &GameData<S>,
    track: TrackRef<'_>,
) -> [Option<GhostLine>; GHOST_RANKS] {
    if let Err(error) = data.sort_track_ghosts(track) {
        log::warn!("ghosts of {} not sorted: {error}", track.name);
    }
    let ghosts = data.track_ghosts(track).unwrap_or_default();
    std::array::from_fn(|rank| {
        let ghost = ghosts.get(rank)?.as_ref()?;
        let times = ghost.info.times?;
        // The best of laps 1 to 3.
        let best_lap = times.laps[1..].iter().copied().min().unwrap_or_default();
        Some(GhostLine {
            total: times.total,
            best_lap,
            name: ghost.info.racers.first()?.name.clone(),
        })
    })
}

/// The menus' sounds; `None` without a device or `FIX.MEG`: the menus are silent then.
fn menu_sounds<S: AssetSource>(data: &GameData<S>, speakers: &Speakers) -> Option<MenuSounds> {
    if !speakers.on() {
        return None;
    }
    match data.load_sound_bank(open_pod_data::FIXED_SOUNDS) {
        Ok(fixed) => Some(MenuSounds {
            director: Director::new(&fixed, None),
            out: speakers.menu(),
        }),
        Err(error) => {
            log::warn!("no menu sounds: {error}");
            None
        }
    }
}

/// The language when none is set: the system's, else English; `installed_language` then picks
/// English or the first installed if the data lacks it.
fn system_language() -> Language {
    sys_locale::get_locale()
        .as_deref()
        .and_then(Language::from_locale)
        .unwrap_or_default()
}

/// The language asked for if its texts are installed, else the installed one (GOG's German
/// edition has only `Dicos/German`).
fn installed_language<S: AssetSource>(data: &GameData<S>, asked: Language) -> Language {
    let installed = data.available_language(asked);
    if installed != asked {
        log::warn!("{asked:?} texts missing; {installed:?} instead");
    }
    installed
}

/// The options: the defaults, `settings.toml` over them, the command line's over that.
pub(crate) fn settings<S: AssetSource>(
    data: &GameData<S>,
    cli: &Cli,
    speakers: &Speakers,
) -> Result<Settings> {
    let text = match data.load_settings() {
        Ok(text) => text,
        Err(error) => {
            log::warn!("{error}; the default settings apply");
            None
        }
    };
    // As the game without `Ubi.ini` values: easy, no damage.
    let defaults = |language, players| Settings {
        difficulty: Difficulty::Easy,
        damage: DamageMode::Off,
        opponents: DEFAULT_OPPONENTS,
        players,
        sound: SoundSettings {
            music: if speakers.music_present() {
                MusicPlayer::Present
            } else {
                MusicPlayer::Absent
            },
            ..SoundSettings::default()
        },
        intro: open_pod_menu::Intro::Shown,
        rumble: open_pod_menu::Rumble::On,
        language,
        track: None,
        car: None,
        camera: open_pod_physics::CameraMode::ChaseFar,
        split: open_pod_menu::Split::Vertical,
        split_cameras: [open_pod_physics::CameraMode::SplitNear; 2],
        graphics: open_pod_menu::GraphicsSettings::for_monitor(crate::display::monitor()),
        mirrors: open_pod_menu::MirrorUnlocks::NONE,
        lan_port: open_pod_net::DISCOVERY_PORT,
        championship_saves: open_pod_menu::ChampionshipSaves::EveryFourthRace,
        data: None,
    };

    // The language first: the default names are in it.
    let language = cli.language.map_or_else(
        || {
            text.as_deref()
                .and_then(|text| {
                    defaults(system_language(), Default::default())
                        .with_toml(text)
                        .ok()
                })
                .map_or_else(system_language, |settings| settings.language)
        },
        Language::from,
    );
    let language = installed_language(data, language);
    let defaults = defaults(language, player_names(data, language)?);
    let mut settings = match text {
        Some(text) => defaults.clone().with_toml(&text).unwrap_or_else(|error| {
            log::warn!("settings.toml: {error}; the defaults apply");
            defaults
        }),
        None => defaults,
    };

    settings.language = language;
    if let Some(car) = &cli.car {
        settings.car = Some(car.clone());
    }
    if let Some(track) = &cli.track {
        settings.track = Some(track.clone());
    }
    if let Some(level) = cli.difficulty {
        settings.difficulty = level.into();
    }
    if let Some(damage) = cli.damage {
        settings.damage = damage.into();
    }
    settings.damage = settings.damage.for_difficulty(settings.difficulty);
    if let Some(opponents) = cli.opponents {
        settings.opponents = opponents;
    }
    if let Some(intro) = cli.intro {
        settings.intro = intro.into();
    }
    Ok(settings)
}

/// Writes `settings.toml` when it differs: the command line's values are kept too.
pub(crate) fn save_settings<S: AssetSource>(data: &GameData<S>, settings: &Settings) {
    let text = settings.to_toml();
    if data.load_settings().ok().flatten().as_deref() == Some(text.as_str()) {
        return;
    }
    if let Err(error) = data.save_settings(&text) {
        log::warn!("settings not saved: {error}");
    }
}

/// The players' names without `Ubi.ini`: the dictionary's `INFOS/PLAYER` and the number.
pub(crate) fn player_names<S: AssetSource>(
    data: &GameData<S>,
    language: Language,
) -> Result<[String; 2]> {
    let player = data
        .load_dictionary(language, MENU_TEXTS)?
        .text("INFOS", "PLAYER")
        .to_owned();
    Ok([format!("{player} 1"), format!("{player} 2")])
}

/// The track and car the menus start on: the kept ones, else the defaults.
fn start(settings: &Settings, catalog: &Catalog) -> Start {
    let track = settings.track.as_deref().unwrap_or(crate::DEFAULT_TRACK);
    Start {
        track: catalog
            .tracks
            .iter()
            .position(|t| t.file.eq_ignore_ascii_case(track))
            .unwrap_or_default(),
        // The race list's first unless one is kept (`Player1DefaultCar`, default 0).
        car: settings
            .car
            .as_deref()
            .and_then(|car| {
                catalog
                    .cars
                    .iter()
                    .position(|c| c.file.eq_ignore_ascii_case(car))
            })
            .unwrap_or_default(),
    }
}

/// The shown tracks and the eight cars, each with its file's settings.
/// The menus' tracks and cars, and the cars' records.
fn catalog<S: AssetSource>(data: &GameData<S>) -> Result<(Catalog, Vec<CarListEntry>)> {
    let tracks = data
        .track_list()?
        .into_iter()
        .filter(|track| track.shown)
        .map(|track| TrackChoice {
            name: track.level,
            file: track.file,
            laps: track.laps,
            length: track.length,
            mirrored: track.mirrored,
        })
        .collect();
    let files = data.cars(AssetVariant::Voodoo)?;
    let choices = |list: &[CarListEntry], previews: i32| {
        list.iter()
            .zip((previews..).step_by(PREVIEW_STRIDE as usize))
            .map(|(car, preview)| {
                let entry = files
                    .iter()
                    .find(|f| f.id == car.file)
                    .with_context(|| format!("car {} not found", car.file))?;
                Ok(CarChoice {
                    defaults: data.load_car(entry)?.settings,
                    slots: data.load_setup_slots(&car.file)?,
                    name: car.name.clone(),
                    file: car.file.clone(),
                    preview,
                })
            })
            .collect::<Result<Vec<_>>>()
    };
    let race = data.race_car_list()?;
    let bonus = data.bonus_car_list()?;
    let catalog = Catalog {
        tracks,
        cars: choices(&race, CAR_PREVIEWS)?,
        bonus_cars: choices(&bonus, BONUS_PREVIEWS)?,
        factory_cars: data
            .factory_car_list()?
            .into_iter()
            .map(|car| car.file)
            .collect(),
    };
    Ok((catalog, race.into_iter().chain(bonus).collect()))
}

/// The keys the help screen waits for.
const MENU_KEYS: [KeyboardKey; 12] = [
    KeyboardKey::KEY_HOME,
    KeyboardKey::KEY_BACKSPACE,
    KeyboardKey::KEY_TAB,
    KeyboardKey::KEY_UP,
    KeyboardKey::KEY_DOWN,
    KeyboardKey::KEY_LEFT,
    KeyboardKey::KEY_RIGHT,
    KeyboardKey::KEY_ENTER,
    KeyboardKey::KEY_KP_ENTER,
    KeyboardKey::KEY_ESCAPE,
    KeyboardKey::KEY_F1,
    KeyboardKey::KEY_SPACE,
];

/// The frame's keys and mouse, the mouse on the 640×480 screen. Milliseconds since `since`,
/// saturated.
fn elapsed_ms(since: Instant) -> u32 {
    u32::try_from(since.elapsed().as_millis()).unwrap_or(u32::MAX)
}

fn input(rl: &mut RaylibHandle, pads: &Pads, elapsed_ms: u32) -> MenuInput {
    let shift =
        rl.is_key_down(KeyboardKey::KEY_LEFT_SHIFT) || rl.is_key_down(KeyboardKey::KEY_RIGHT_SHIFT);
    let keys = [
        (KeyboardKey::KEY_UP, Action::Up),
        (KeyboardKey::KEY_DOWN, Action::Down),
        (KeyboardKey::KEY_LEFT, Action::Left),
        (KeyboardKey::KEY_RIGHT, Action::Right),
        (
            KeyboardKey::KEY_TAB,
            if shift {
                Action::Previous
            } else {
                Action::Next
            },
        ),
        (KeyboardKey::KEY_ENTER, Action::Activate),
        (KeyboardKey::KEY_KP_ENTER, Action::Activate),
        (KeyboardKey::KEY_ESCAPE, Action::Escape),
        (KeyboardKey::KEY_F1, Action::Help),
    ];
    let mut actions: Vec<Action> = keys
        .into_iter()
        .filter(|(key, _)| rl.is_key_pressed(*key))
        .map(|(_, action)| action)
        .collect();
    actions.extend(pads.menu_actions());

    let (width, height) = (rl.get_screen_width() as f32, rl.get_screen_height() as f32);
    let scale = (width / SCREEN_WIDTH).min(height / SCREEN_HEIGHT);
    let mouse = rl.get_mouse_position();
    let moved = rl.get_mouse_delta() != Vector2::zero();
    let pointer = moved.then(|| {
        (
            ((mouse.x - (width - SCREEN_WIDTH * scale) / 2.0) / scale) as i32,
            ((mouse.y - (height - SCREEN_HEIGHT * scale) / 2.0) / scale) as i32,
        )
    });
    MenuInput {
        actions,
        activate_held: rl.is_key_down(KeyboardKey::KEY_ENTER)
            || rl.is_key_down(KeyboardKey::KEY_KP_ENTER)
            || rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT)
            || pads.activate_held(),
        menu_keys_held: MENU_KEYS.iter().any(|&key| rl.is_key_down(key)) || pads.menu_keys_held(),
        pointer,
        click: rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_LEFT),
        keys: edit_keys(rl),
        elapsed_ms,
    }
}

/// Whether each asset group holds every track and car of the menus: BL3 and BV3, BL4 and BV4.
fn asset_groups<S: AssetSource>(data: &GameData<S>, catalog: &Catalog) -> AssetGroups {
    let complete = |variant| {
        let tracks: Vec<String> = data
            .tracks(variant)
            .map(|t| t.into_iter().map(|e| e.id).collect())
            .unwrap_or_default();
        let cars: Vec<String> = data
            .cars(variant)
            .map(|c| c.into_iter().map(|e| e.id).collect())
            .unwrap_or_default();
        let all_tracks = holds(&tracks, catalog.tracks.iter().map(|t| &t.file));
        let cars_shown = catalog.cars.iter().chain(&catalog.bonus_cars);
        if all_tracks && holds(&cars, cars_shown.map(|c| &c.file)) {
            Assets::Complete
        } else {
            Assets::Incomplete
        }
    };
    AssetGroups {
        software: complete(AssetVariant::Software),
        voodoo: complete(AssetVariant::Voodoo),
    }
}

/// Every file is in the list.
fn holds<'a>(list: &[String], mut files: impl Iterator<Item = &'a String>) -> bool {
    files.all(|file| list.iter().any(|id| id.eq_ignore_ascii_case(file)))
}

/// The images the menus show besides their screens': every track's and car's preview, and
/// menu 11's player images, which the controls screen borrows.
fn previews<S: AssetSource>(
    data: &GameData<S>,
    catalog: &Catalog,
    language: Language,
) -> Result<Vec<(i32, MenuImage)>> {
    let mut previews: Vec<(i32, MenuImage)> = Vec::new();
    let tracks = (catalog.tracks.iter().enumerate())
        .map(|(index, t)| (TRACK_PREVIEWS + PREVIEW_STRIDE * index as i32, &t.file));
    let cars = (catalog.cars.iter().chain(&catalog.bonus_cars)).map(|c| (c.preview, &c.file));
    for (base, file) in tracks.chain(cars) {
        for image in data.load_preview(file)?.unwrap_or_default() {
            previews.push((base + i32::from(image.id), image));
        }
    }
    // The images the graphics screens borrow from other menus.
    let mut menus: Vec<i32> = BORROWED_IMAGES.iter().map(|&(menu, ..)| menu).collect();
    menus.dedup();
    for menu in menus {
        for image in data.load_menu_screen(language, menu)?.unwrap_or_default() {
            if let Some(&(.., id)) = BORROWED_IMAGES
                .iter()
                .find(|&&(from, file_id, _)| from == menu && file_id == i32::from(image.id))
            {
                previews.push((id, image));
            }
        }
    }
    // Menu 11's player images, which the controls screen borrows.
    let images = data.load_menu_screen(language, PLAYER_IMAGE_MENU)?;
    for image in images.unwrap_or_default() {
        if let Some(&(_, id)) = PLAYER_IMAGES
            .iter()
            .find(|&&(file_id, _)| file_id == i32::from(image.id))
        {
            previews.push((id, image));
        }
    }
    Ok(previews)
}

/// The controls screen's word for a pad: the port's, as the original names none.
const fn pad_word(language: Language) -> &'static str {
    match language {
        Language::English | Language::German | Language::Italian => "Pad",
        Language::French => "Manette",
        Language::Spanish => "Mando",
    }
}

/// The source an action waiting on the controls screen takes: the next key but Escape, which
/// gives up, else a pad's button or stick push.
fn captured(rl: &mut RaylibHandle, pads: &Pads) -> Option<InputSource> {
    let key = std::iter::from_fn(|| rl.get_key_pressed())
        .find(|&key| key != KeyboardKey::KEY_ESCAPE)
        .map(|key| InputSource::Key(Key::from_code(key as u16)));
    key.or_else(|| pads.captured())
}

/// While an action waits for its source, the menu takes only Escape, from the keyboard: the
/// pads' buttons are sources.
fn waiting_input(rl: &RaylibHandle, elapsed_ms: u32) -> MenuInput {
    MenuInput {
        actions: rl
            .is_key_pressed(KeyboardKey::KEY_ESCAPE)
            .then_some(Action::Escape)
            .into_iter()
            .collect(),
        elapsed_ms,
        ..MenuInput::default()
    }
}

/// The keys an edit box takes: the typed characters, then the editing keys, held ones
/// repeating.
fn edit_keys(rl: &mut RaylibHandle) -> Vec<EditKey> {
    let mut keys: Vec<EditKey> = std::iter::from_fn(|| rl.get_char_pressed())
        .map(EditKey::Char)
        .collect();
    let editing = [
        (KeyboardKey::KEY_DELETE, EditKey::Delete),
        (KeyboardKey::KEY_BACKSPACE, EditKey::Backspace),
        (KeyboardKey::KEY_LEFT, EditKey::Left),
        (KeyboardKey::KEY_RIGHT, EditKey::Right),
        (KeyboardKey::KEY_HOME, EditKey::Home),
        (KeyboardKey::KEY_END, EditKey::End),
        (KeyboardKey::KEY_ENTER, EditKey::Enter),
        (KeyboardKey::KEY_KP_ENTER, EditKey::Enter),
        (KeyboardKey::KEY_ESCAPE, EditKey::Escape),
    ];
    keys.extend(
        editing
            .into_iter()
            .filter(|(key, _)| rl.is_key_pressed(*key) || rl.is_key_pressed_repeat(*key))
            .map(|(_, edit)| edit),
    );
    keys
}

/// The menu's time in whole milliseconds. The fraction of each frame is kept for the next,
/// so fast frames (no frame limit, no V-Sync) still add up.
struct MenuClock {
    counted: Instant,
}

impl MenuClock {
    fn new(now: Instant) -> Self {
        Self { counted: now }
    }

    /// The whole milliseconds passed since the last call.
    fn elapsed_ms(&mut self, now: Instant) -> u32 {
        let elapsed_ms = (now - self.counted).as_millis() as u32;
        self.counted += std::time::Duration::from_millis(u64::from(elapsed_ms));
        elapsed_ms
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    /// 0.4 ms frames: 40 of them make 16 ms, though none is a whole millisecond.
    #[test]
    fn fast_frames_add_up() {
        let start = Instant::now();
        let mut clock = super::MenuClock::new(start);
        let total: u32 = (1..=40)
            .map(|k| clock.elapsed_ms(start + Duration::from_micros(400 * k)))
            .sum();
        assert_eq!(total, 16);
    }

    use open_pod_data::MemorySource;

    use super::*;

    #[test]
    fn the_installed_language_replaces_a_missing_one() {
        let mut only_german = MemorySource::new();
        only_german.insert("BINARY/DICOS/GERMAN/DIC_MNU.BMD", vec![]);
        let data = GameData::new(only_german.clone());
        assert_eq!(
            installed_language(&data, Language::English),
            Language::German
        );

        only_german.insert("BINARY/DICOS/ENGLISH/DIC_MNU.BMD", vec![]);
        let data = GameData::new(only_german);
        assert_eq!(
            installed_language(&data, Language::English),
            Language::English
        );
        assert_eq!(
            installed_language(&data, Language::German),
            Language::German
        );
    }

    /// The records screen's rows: from Time Attack the three best laps, from the main menu the
    /// race's best and Time Attack's best total and lap.
    #[test]
    fn a_records_page_reads_each_track() {
        let Some(data) = crate::fixtures::game_data() else {
            return;
        };
        let shipped = data
            .load_records("BELTANE", RecordTable::TimeAttack)
            .unwrap()
            .unwrap();
        let request = |origin| RecordsRequest {
            origin,
            difficulty: Difficulty::Normal,
            tracks: vec![("BELTANE".into(), TrackDirection::Forward)],
        };
        let rows = records_page(&data, &request(RecordsOrigin::TimeAttack));
        let laps: Vec<_> = rows[0].iter().map(|c| (c.name.clone(), c.time)).collect();
        let expected: Vec<_> = shipped.laps[..3]
            .iter()
            .map(|e| (e.name.clone(), e.lap))
            .collect();
        assert_eq!(laps, expected);

        let rows = records_page(&data, &request(RecordsOrigin::Main));
        assert_eq!(rows[0][1].time, shipped.totals[0].total);
        assert_eq!(rows[0][2].time, shipped.laps[0].lap);
    }
}
