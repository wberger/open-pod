// SPDX-License-Identifier: GPL-3.0-or-later
//! The front end on the shipped menus: the way to a single race, the setup and the options.
//! Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, Language, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::car::CarSettings;
use open_pod_formats::car_list::CarListEntry;
use open_pod_formats::dictionary::Dictionary;
use open_pod_formats::menu::MenuFile;
use open_pod_formats::records::Records;
use open_pod_formats::setup_slots::{SetupSlot, SetupSlots};
use open_pod_formats::track::TrackDirection;
use open_pod_hud::{FontId, HudFonts, TextSize};
use open_pod_input::{
    Action as InputAction, Direction, Key, Pad, PadAxis, PadButton, Player, Source,
};
use open_pod_menu::{
    Action, AttackResult, BestLap, CarChoice, CarLists, Catalog, Columns, ControlTexts, Dolby,
    EditKey, Finish, FrontEnd, GhostChoice, GhostLine, GhostTimes, GhostTransfer, Intro, MenuId,
    MenuInput, MusicPlayer, Outcome, OwnGhost, RaceResults, RaceTrack, ResultRow, ResultTexts,
    SecondResult, Settings, Showing, SoundSettings, Start, Stereo, TrackChoice, TrackInfoTexts,
    Transport,
};
use open_pod_options::{DamageMode, Difficulty, Gearbox, RunKind};

const MAIN: MenuId = MenuId::Main;
const EXIT: MenuId = MenuId::Exit;
const OPTIONS: MenuId = MenuId::Options;
const RACE_MODE: MenuId = MenuId::RaceMode;
const TRACKS: MenuId = MenuId::Tracks;
const TIME_ATTACK: MenuId = MenuId::TimeAttack;
const CARS: MenuId = MenuId::Cars;
const SETUP: MenuId = MenuId::Setup;
const CAR_SWAP: MenuId = MenuId::CarSwap;
/// The Multi Player screen's connection choice.
const CONNECTION: MenuId = MenuId::Connection;
/// Its session list.
const SESSIONS: MenuId = MenuId::Sessions;
/// The connection screen's SPLIT, NETWORK and INTERNET: centred on the screen, 50 apart, inset
/// from the left as OK from the right (the port's layout, not the file's).
const SPLIT_AT: (i32, i32) = (152, 189);
const NETWORK_AT: (i32, i32) = (152, 239);
const INTERNET_AT: (i32, i32) = (152, 289);
/// The LAN port the tests start with: the original's.
const DEFAULT_LAN_PORT: u16 = 1616;
/// The previews' sprite ids: the race cars' as the game's, the bonus cars' clear of all.
const CAR_PREVIEWS: i32 = 600;
const BONUS_PREVIEWS: i32 = 2048;
const PREVIEW_STRIDE: usize = 3;
const FAST: CarSettings = CarSettings {
    accelerate: 60,
    brakes: 60,
    grip: 60,
    handling: 60,
    speed: 60,
};

fn front_end() -> Option<(FrontEnd, MenuFile)> {
    front_end_with(SoundSettings::default())
}

/// Most tests drive the mirrored tracks: open at every difficulty.
fn all_mirrors() -> open_pod_menu::MirrorUnlocks {
    Difficulty::ALL.into_iter().fold(
        open_pod_menu::MirrorUnlocks::NONE,
        open_pod_menu::MirrorUnlocks::with,
    )
}

fn front_end_with(sound: SoundSettings) -> Option<(FrontEnd, MenuFile)> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let menus = data.load_menus().ok()?;
    let fonts = HudFonts::new(&data.load_menu_fonts().ok()?);
    let tracks = data
        .track_list()
        .ok()?
        .into_iter()
        .filter(|t| t.shown)
        .map(|t| TrackChoice {
            name: t.level,
            file: t.file,
            laps: t.laps,
            length: t.length,
            mirrored: t.mirrored,
        })
        .collect();
    let files = data.cars(AssetVariant::Voodoo).ok()?;
    let choices = |list: Vec<CarListEntry>, previews: i32| {
        list.into_iter()
            .zip((previews..).step_by(PREVIEW_STRIDE))
            .map(|(car, preview)| {
                let entry = files.iter().find(|f| f.id == car.file)?;
                Some(CarChoice {
                    defaults: data.load_car(entry).ok()?.settings,
                    name: car.name,
                    file: car.file,
                    preview,
                    slots: SetupSlots::default(),
                })
            })
            .collect::<Option<Vec<CarChoice>>>()
    };
    let cars = choices(data.race_car_list().ok()?, CAR_PREVIEWS)?;
    let bonus_cars = choices(data.bonus_car_list().ok()?, BONUS_PREVIEWS)?;
    let factory_cars = data
        .factory_car_list()
        .ok()?
        .into_iter()
        .map(|car| car.file)
        .collect();
    // The first car has one setup saved, in its first slot.
    let mut cars = cars;
    cars[0].slots.slots[0] = SetupSlot {
        name: "Fast".into(),
        used: true,
        settings: FAST,
    };
    // An empty name becomes the dictionary's `INFOS/PLAYER` and the number.
    let dictionary = data.load_dictionary(Language::English, "DIC_MNU").ok()?;
    let player = dictionary.text("INFOS", "PLAYER").to_owned();
    let settings = Settings {
        difficulty: Difficulty::Normal,
        damage: DamageMode::Local,
        opponents: 7,
        players: [format!("{player} 1"), format!("{player} 2")],
        sound,
        intro: Intro::Shown,
        rumble: open_pod_menu::Rumble::On,
        language: open_pod_data::Language::English,
        track: None,
        car: None,
        camera: open_pod_options::CameraMode::ChaseFar,
        split: open_pod_menu::Split::Horizontal,
        split_cameras: [open_pod_options::CameraMode::SplitNear; 2],
        graphics: open_pod_menu::GraphicsSettings::default(),
        mirrors: all_mirrors(),
        lan_port: DEFAULT_LAN_PORT,
        championship_saves: open_pod_menu::ChampionshipSaves::EveryFourthRace,
        data: None,
    };
    let texts = result_texts(&dictionary);
    let start = Start { track: 0, car: 0 };
    let catalog = Catalog {
        tracks,
        cars,
        bonus_cars,
        factory_cars,
    };
    let front_end = FrontEnd::new(&menus, fonts, catalog, settings, start).with_result_texts(texts);
    Some((front_end, menus))
}

/// The results pages' texts, `DIC_MNU`'s `ENDRACE` section.
fn result_texts(dictionary: &Dictionary) -> ResultTexts {
    let text = |key: &str| dictionary.text("ENDRACE", key).to_owned();
    ResultTexts {
        ranking: text("CLASST"),
        track: text("TRACK"),
        best_lap: text("BESTLAP"),
        your_best: text("YOURBST"),
        all_time: text("RBESTXL"),
        all_time_laps: text("RBESTL"),
        hall_of_fame: text("TA_HOF"),
        best_sectors: text("BESTINT"),
        virtual_lap: [text("VIRT1"), text("VIRT2")],
        best_total: text("BEST3L"),
        players_best: text("PBESTLP"),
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
    }
}

/// Points at an option and clicks it.
fn click(front_end: &mut FrontEnd, menus: &MenuFile, option: usize) -> Option<Outcome> {
    let frame = menus.menu(front_end.menu_id().id()).unwrap().options[option].frame;
    let centre = (
        i32::midpoint(frame.left, frame.right),
        i32::midpoint(frame.top, frame.bottom),
    );
    front_end.update(&MenuInput {
        pointer: Some(centre),
        click: true,
        ..MenuInput::default()
    })
}

/// The menus' first frame after a race: its keys are the race's and are dropped.
fn dropped_frame(front_end: &mut FrontEnd) {
    front_end.update(&MenuInput::default());
}

fn press(front_end: &mut FrontEnd, action: Action) -> Option<Outcome> {
    front_end.update(&MenuInput {
        actions: vec![action],
        ..MenuInput::default()
    })
}

#[test]
fn one_player_single_race_reaches_the_start() {
    let Some((mut fe, menus)) = front_end() else {
        eprintln!("no game data: skipped");
        return;
    };
    assert_eq!(fe.menu_id(), MAIN);
    click(&mut fe, &menus, 0);
    assert_eq!(fe.menu_id(), RACE_MODE);
    click(&mut fe, &menus, 0);
    assert_eq!(fe.menu_id(), TRACKS);

    // The second page's first track: Azthec, the 17th; OK keeps it for the next start.
    click(&mut fe, &menus, 25);
    click(&mut fe, &menus, 0);
    assert_eq!(fe.settings().track, None);
    click(&mut fe, &menus, 28);
    assert_eq!(fe.menu_id(), CARS);
    assert_eq!(
        fe.settings().track.as_ref(),
        Some(&fe.catalog().tracks[16].file)
    );

    // The next car, then back and forth through the setup.
    click(&mut fe, &menus, 4);
    click(&mut fe, &menus, 1);
    assert_eq!(fe.menu_id(), SETUP);
    click(&mut fe, &menus, 10); // accelerate −1
    click(&mut fe, &menus, 3); // OK
    assert_eq!(fe.menu_id(), CARS);

    // GO keeps the car for the next start.
    assert_eq!(fe.settings().car, None);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(fe.settings().car.as_ref(), Some(&fe.catalog().cars[1].file));
    assert_eq!(choice.track, RaceTrack::Listed(16));
    assert_eq!(choice.laps, 5);
    assert_eq!(choice.car, 1);
    assert_eq!(choice.gearbox, Gearbox::Automatic);
    assert_eq!(choice.options.opponents, 7);
    assert!(choice.settings.total() < 300);
}

/// The connection screen offers what the port implements, on the graphics screen's bare plate:
/// SPLIT, NETWORK and INTERNET centred, a title over them; beside NETWORK the LAN port in
/// Options' volume field (box 14, `MJ_CHANGE_SOCKET_NUMBER`). GAME SERVICE is gone.
#[test]
fn the_connection_screen_offers_split_network_and_internet() {
    /// Where GAME SERVICE and OK are in the file.
    const GAME_SERVICE: usize = 44;
    const OK: usize = 27;
    /// The screen's own background, with every connection painted on.
    const PAINTED: i32 = 0;
    /// Where the port's text is typed: in line with NETWORK, the middle of three buttons
    /// centred on the screen.
    const PORT_AT: (i32, i32) = (262, 240);
    /// OK's right edge, where the title ends.
    const OK_RIGHT: i32 = 538;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 1);
    assert_ne!(fe.frame().sprites[0].id, PAINTED, "the bare plate");
    // Main menu's button's words, as large as the track menu's title, over the buttons.
    // Drawn letter by letter, squeezed to end before OK's right edge.
    let frame = fe.frame();
    let letters: Vec<_> = frame
        .texts
        .iter()
        .filter(|t| (t.font, t.size) == (FontId(0), TextSize::Full))
        .collect();
    let title: String = letters.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(title, "Multi Players");
    assert_eq!(
        letters[0].x,
        (SPLIT_AT.0 - 50) * 3 / 4,
        "¾ of the buttons' inset"
    );
    assert!(letters.last().unwrap().x < OK_RIGHT);
    click(&mut fe, &menus, GAME_SERVICE);
    assert_eq!(fe.menu_id(), CONNECTION, "no game service");

    // The port typed over the original's, in its field.
    click_at(&mut fe, NETWORK_AT);
    assert_eq!(fe.transport(), Transport::Lan);
    let field = |fe: &mut FrontEnd| fe.frame().sprites.iter().any(|s| s.part.is_some());
    assert!(field(&mut fe));
    let port = |fe: &mut FrontEnd, digits: &str| {
        click_at(fe, PORT_AT);
        let keys = digits.chars().map(EditKey::Char).chain([EditKey::Enter]);
        type_keys(fe, &keys.collect::<Vec<_>>());
    };
    port(&mut fe, "50000");
    assert_eq!(fe.settings().lan_port, 50000);
    assert!(texts(&mut fe).contains(&"50000".to_owned()));
    // A privileged port is refused, and the last: the host takes the next.
    port(&mut fe, "00080");
    port(&mut fe, "65535");
    assert_eq!(fe.settings().lan_port, 50000);
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), SESSIONS);

    // INTERNET: no port.
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), CONNECTION);
    click_at(&mut fe, INTERNET_AT);
    assert_eq!(fe.transport(), Transport::Internet);
    assert!(!field(&mut fe));
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), SESSIONS);
}

/// Multi Player: Split on, OK, the lobby's single race; player 1's GO hands the car menu to player
/// 2, whose GO starts the race with both cars.
#[test]
fn split_screen_single_race_reaches_the_start() {
    /// The connection screen's Exit and OK, where the file has them (also on BACK and OK).
    const EXIT_BUTTON: usize = 5;
    const OK: usize = 27;
    /// The race modes' Single Race.
    const SINGLE: usize = 0;
    /// The lobby's first track box, ADD and Continue.
    const LOBBY: MenuId = MenuId::Lobby;
    const LOBBY_BOX: usize = 21;
    const ADD: usize = 17;
    const CONTINUE: usize = 19;
    const NEXT_CAR: usize = 4;
    const GO: usize = 0;
    let Some((mut fe, menus)) = front_end() else {
        eprintln!("no game data: skipped");
        return;
    };
    click(&mut fe, &menus, 1);
    assert_eq!(fe.menu_id(), CONNECTION);

    // OK waits for a connection; Exit goes back.
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), CONNECTION);
    click(&mut fe, &menus, EXIT_BUTTON);
    assert_eq!(fe.menu_id(), MAIN);

    // Split on and off again: OK waits again.
    click(&mut fe, &menus, 1);
    click_at(&mut fe, SPLIT_AT);
    click_at(&mut fe, SPLIT_AT);
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), CONNECTION);

    click_at(&mut fe, SPLIT_AT);
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), LOBBY);
    // Back: the main menu (51's previous); the connection screen starts split off again.
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), MAIN);
    click(&mut fe, &menus, 1);
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), CONNECTION, "split off again");
    click_at(&mut fe, SPLIT_AT);
    click(&mut fe, &menus, OK);

    click(&mut fe, &menus, LOBBY_BOX);
    click(&mut fe, &menus, ADD);
    click(&mut fe, &menus, CONTINUE);
    assert_eq!(fe.menu_id(), CARS);
    assert!(
        click(&mut fe, &menus, GO).is_none(),
        "player 2 chooses next"
    );
    let second_name = fe.settings().players[1].clone();
    assert!(texts(&mut fe).contains(&second_name));
    click(&mut fe, &menus, NEXT_CAR);
    click(&mut fe, &menus, NEXT_CAR);

    // Player 2's test drive: their car alone.
    click(&mut fe, &menus, 1);
    assert_eq!(fe.menu_id(), SETUP);
    let Some(Outcome::Race(test)) = click(&mut fe, &menus, 4) else {
        panic!("no test drive");
    };
    assert_eq!((test.car, test.driver, test.second), (2, Player::Two, None));
    fe.after_race(None);
    dropped_frame(&mut fe);
    click(&mut fe, &menus, 3);
    assert_eq!(fe.menu_id(), CARS);

    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, GO) else {
        panic!("no race");
    };
    assert_eq!((choice.car, choice.driver), (0, Player::One));
    assert_eq!(fe.settings().car, None, "kept only alone");
    let second = choice.second.expect("player 2");
    assert_eq!(second.car, 2);
    assert_eq!(second.settings, fe.catalog().cars[2].defaults);

    // One Player is one player again.
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 1);
    click_at(&mut fe, SPLIT_AT);
    click(&mut fe, &menus, OK);
    press(&mut fe, Action::Escape);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, SINGLE);
    click(&mut fe, &menus, 28);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, GO) else {
        panic!("no race");
    };
    assert_eq!(choice.second, None);
}

/// The page buttons take the chosen track along, 16 on or back, at most to the last.
#[test]
fn a_page_turn_moves_the_chosen_track() {
    const BOX_1: usize = 1;
    const BOX_5: usize = 5;
    const PREVIOUS_PAGE: usize = 24;
    const NEXT_PAGE: usize = 25;
    const OK: usize = 28;
    const GO: usize = 0;
    let raced = |pages: &[usize]| {
        let (mut fe, menus) = front_end()?;
        click(&mut fe, &menus, 0);
        click(&mut fe, &menus, 0);
        for &option in pages {
            click(&mut fe, &menus, option);
        }
        click(&mut fe, &menus, OK);
        match click(&mut fe, &menus, GO) {
            Some(Outcome::Race(choice)) => Some((choice.track, fe.catalog().tracks.len())),
            other => panic!("no race: {other:?}"),
        }
    };
    let Some((track, count)) = raced(&[BOX_5, NEXT_PAGE]) else {
        return;
    };
    if count <= 16 {
        return;
    }
    assert_eq!(track, RaceTrack::Listed((5 + 16).min(count - 1)));
    let back = raced(&[NEXT_PAGE, BOX_1, PREVIOUS_PAGE]).map(|(track, _)| track);
    assert_eq!(back, Some(RaceTrack::Listed(1)));
}

#[test]
fn escape_asks_before_quitting() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), EXIT);
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), MAIN);
    press(&mut fe, Action::Escape);
    assert_eq!(click(&mut fe, &menus, 1), Some(Outcome::Quit));
}

#[test]
fn options_cycle_difficulty_damage_and_opponents() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 2);
    assert_eq!(fe.menu_id(), OPTIONS);
    click(&mut fe, &menus, 0);
    assert_eq!(
        (fe.settings().difficulty, fe.settings().damage),
        (Difficulty::Hard, DamageMode::Local)
    );
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 2);
    assert_eq!(
        (fe.settings().difficulty, fe.settings().damage),
        (Difficulty::Easy, DamageMode::Global)
    );
    // `+` past 7 wraps to none.
    click(&mut fe, &menus, 8);
    assert_eq!(fe.settings().opponents, 0);
    click(&mut fe, &menus, 1);
    assert_eq!(fe.menu_id(), MAIN);
}

/// The options' sound: the volume's box and buttons show once the effects are chosen; they step and
/// take a typed 0–100.
#[test]
fn options_set_the_effects_volume() {
    const EFFECTS: usize = 4;
    const VOLUME: usize = 13;
    const LOUDER: usize = 19;
    const SOFTER: usize = 20;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    let volume = |fe: &FrontEnd| fe.settings().sound.effects_volume;
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, SOFTER);
    assert_eq!(volume(&fe), 100, "hidden until the effects are chosen");

    click(&mut fe, &menus, EFFECTS);
    click(&mut fe, &menus, LOUDER);
    assert_eq!(volume(&fe), 100);
    click(&mut fe, &menus, SOFTER);
    click(&mut fe, &menus, SOFTER);
    assert_eq!(volume(&fe), 98);
    assert!(texts(&mut fe).contains(&"98".to_owned()));

    let clear = [EditKey::Delete; 3];
    click(&mut fe, &menus, VOLUME);
    type_keys(&mut fe, &clear);
    type_keys(
        &mut fe,
        &[EditKey::Char('4'), EditKey::Char('2'), EditKey::Enter],
    );
    assert_eq!(volume(&fe), 42);
    // Above 100 is not taken.
    click(&mut fe, &menus, VOLUME);
    type_keys(&mut fe, &clear);
    type_keys(
        &mut fe,
        &[
            EditKey::Char('1'),
            EditKey::Char('5'),
            EditKey::Char('0'),
            EditKey::Enter,
        ],
    );
    assert_eq!(volume(&fe), 42);
    assert!(texts(&mut fe).contains(&"42".to_owned()));
}

/// With music: its button shows; it and the effects' each put their volume in the box for the steps
/// and typing *(port: the game's typing sets both)*.
#[test]
fn options_set_the_music_volume() {
    const MUSIC: usize = 3;
    const EFFECTS: usize = 4;
    const VOLUME: usize = 13;
    const SOFTER: usize = 20;
    let sound = SoundSettings {
        music: MusicPlayer::Present,
        ..SoundSettings::default()
    };
    let Some((mut fe, menus)) = front_end_with(sound) else {
        return;
    };
    let volumes = |fe: &FrontEnd| {
        let sound = fe.settings().sound;
        (sound.music_volume, sound.effects_volume)
    };
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, MUSIC);
    click(&mut fe, &menus, SOFTER);
    assert_eq!(volumes(&fe), (99, 100));
    assert!(texts(&mut fe).contains(&"99".to_owned()));

    click(&mut fe, &menus, EFFECTS);
    assert!(texts(&mut fe).contains(&"100".to_owned()));
    click(&mut fe, &menus, SOFTER);
    assert_eq!(volumes(&fe), (99, 99));

    click(&mut fe, &menus, VOLUME);
    type_keys(&mut fe, &[EditKey::Delete; 3]);
    type_keys(&mut fe, &[EditKey::Char('7'), EditKey::Enter]);
    assert_eq!(volumes(&fe), (99, 7));

    // Without music its button is hidden: a click there does nothing.
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, MUSIC);
    click(&mut fe, &menus, SOFTER);
    assert_eq!(volumes(&fe), (100, 100));
}

/// Stereo and the intro toggle by their images; Dolby's boxes check one or the other.
#[test]
fn options_toggle_stereo_dolby_and_intro() {
    const INTRO: usize = 6;
    const DOLBY_ON: usize = 14;
    const DOLBY_OFF: usize = 15;
    const STEREO: usize = 16;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, STEREO);
    assert_eq!(fe.settings().sound.stereo, Stereo::Normal);
    click(&mut fe, &menus, STEREO);
    assert_eq!(fe.settings().sound.stereo, Stereo::Reversed);

    click(&mut fe, &menus, DOLBY_ON);
    assert_eq!(fe.settings().sound.dolby, Dolby::On);
    click(&mut fe, &menus, DOLBY_OFF);
    assert_eq!(fe.settings().sound.dolby, Dolby::Off);

    click(&mut fe, &menus, INTRO);
    assert_eq!(fe.settings().intro, Intro::Skipped);
    click(&mut fe, &menus, INTRO);
    assert_eq!(fe.settings().intro, Intro::Shown);
}

/// The options' Credits button asks for the credits and stays on the menu.
#[test]
fn the_credits_button_asks_for_the_credits() {
    const CREDITS: usize = 7;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 2);
    assert_eq!(fe.take_showing(), None);
    click(&mut fe, &menus, CREDITS);
    assert_eq!(fe.take_showing(), Some(Showing::Credits));
    assert_eq!(fe.take_showing(), None);
    assert_eq!(fe.menu_id(), OPTIONS);
}

#[test]
fn keys_walk_the_links() {
    let Some((mut fe, _)) = front_end() else {
        return;
    };
    // From One Player down past Multi Player to Options.
    press(&mut fe, Action::Down);
    press(&mut fe, Action::Down);
    press(&mut fe, Action::Activate);
    assert_eq!(fe.menu_id(), OPTIONS);
}

#[test]
fn the_main_menu_shows_its_images() {
    let Some((mut fe, _)) = front_end() else {
        return;
    };
    let frame = fe.frame();
    let ids: Vec<i32> = frame.sprites.iter().map(|s| s.id).collect();
    // Background, One Player and Multi Player unpressed (focus alone does not press),
    // normal difficulty.
    assert_eq!(ids[0], 6);
    assert!(ids.contains(&281));
    assert!(ids.contains(&280));
    assert!(ids.contains(&361));
}

/// F1 shows the help screen, `61.IMG`'s one image, while a menu key stays down; let go, the menu
/// is back as it was.
#[test]
fn f1_shows_the_help_while_held() {
    let Some((mut fe, _)) = front_end() else {
        return;
    };
    let held = |actions: Vec<Action>| MenuInput {
        actions,
        menu_keys_held: true,
        ..MenuInput::default()
    };
    let focus = fe.frame().spans.clone();
    assert_eq!(fe.update(&held(vec![Action::Help])), None);
    let frame = fe.frame();
    assert_eq!(frame.menu, 61);
    let ids: Vec<i32> = frame.sprites.iter().map(|s| s.id).collect();
    assert_eq!(ids, [299]);
    assert!(frame.texts.is_empty() && frame.spans.is_empty());

    // Held, the keys do nothing.
    fe.update(&held(vec![Action::Down, Action::Escape]));
    assert_eq!(fe.frame().menu, 61);

    fe.update(&MenuInput::default());
    assert_eq!(fe.menu_id(), MAIN);
    assert_eq!(fe.frame().menu, MAIN.id());
    assert_eq!(fe.frame().spans.len(), focus.len());
}

/// The focused One Player button gets the running frame around its edges, and the glove shows once
/// the mouse has moved.
#[test]
fn focus_frame_and_glove() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    let frame = fe.frame();
    let button = menus.menu(0).unwrap().options[0].frame;
    let border: Vec<_> = frame
        .spans
        .iter()
        .filter(|s| s.y == button.top - 1)
        .collect();
    // The top edge's outer row: a pixel per column of the frame.
    assert_eq!(border.len(), (button.right - button.left + 1) as usize);
    assert!(border.iter().all(|s| s.color[0] == 0 && s.color[2] == 0));
    assert!(frame.cursor.is_none());

    fe.update(&MenuInput {
        pointer: Some((300, 300)),
        ..MenuInput::default()
    });
    let glove = fe.frame().cursor.unwrap();
    assert_eq!((glove.x, glove.y, glove.text.as_str()), (300, 340, "#"));
}

/// The pressed image shows only while the button is held, never on hover; the option runs when it
/// is let go.
#[test]
fn buttons_press_while_held_and_run_on_release() {
    let Some((mut fe, _)) = front_end() else {
        return;
    };
    let one_player = |fe: &mut FrontEnd| {
        let frame = fe.frame();
        frame
            .sprites
            .iter()
            .find(|s| (s.x, s.y) == (195, 153))
            .map(|s| s.id)
    };
    fe.update(&MenuInput {
        pointer: Some((250, 170)),
        ..MenuInput::default()
    });
    assert_eq!(one_player(&mut fe), Some(281));

    fe.update(&MenuInput {
        click: true,
        activate_held: true,
        ..MenuInput::default()
    });
    assert_eq!(one_player(&mut fe), Some(42));
    assert_eq!(fe.menu_id(), MAIN);

    fe.update(&MenuInput::default());
    assert_eq!(fe.menu_id(), RACE_MODE);
}

fn texts(fe: &mut FrontEnd) -> Vec<String> {
    fe.frame().texts.into_iter().map(|t| t.text).collect()
}

#[test]
fn options_show_the_player_names() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 2);
    let shown = texts(&mut fe);
    assert!(shown.contains(&"Player 1".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Player 2".to_owned()));
}

/// The car menu writes the car's name, its five setup values and the player's name.
#[test]
fn the_car_menu_shows_name_values_and_player() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 28);
    assert_eq!(fe.menu_id(), CARS);
    let car = &fe.catalog().cars[0];
    let defaults = car.defaults;
    let mut wanted = vec![car.name.clone(), "Player 1".to_owned()];
    wanted.extend(
        [
            defaults.accelerate,
            defaults.brakes,
            defaults.grip,
            defaults.handling,
            defaults.speed,
        ]
        .map(|v| v.to_string()),
    );
    let shown = texts(&mut fe);
    for text in wanted {
        assert!(shown.contains(&text), "{text} not in {shown:?}");
    }
}

/// A click at `at`, on the screen as drawn.
fn click_at(front_end: &mut FrontEnd, at: (i32, i32)) -> Option<Outcome> {
    front_end.update(&MenuInput {
        pointer: Some(at),
        click: true,
        ..MenuInput::default()
    })
}

fn type_keys(fe: &mut FrontEnd, keys: &[EditKey]) {
    fe.update(&MenuInput {
        keys: keys.to_vec(),
        ..MenuInput::default()
    });
}

/// A setup value can be typed (`AS_GERE_EDIT_BOX`), a name too (`OP_PLAYER_1`).
#[test]
fn values_and_names_can_be_typed() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 28);
    click(&mut fe, &menus, 1);
    assert_eq!(fe.menu_id(), SETUP);

    // Accelerate: clear its digits, type 10.
    click(&mut fe, &menus, 15);
    let clear = [EditKey::Delete; 3];
    type_keys(&mut fe, &clear);
    type_keys(
        &mut fe,
        &[EditKey::Char('1'), EditKey::Char('0'), EditKey::Enter],
    );
    assert!(texts(&mut fe).contains(&"10".to_owned()));
    // Escape drops what was typed.
    click(&mut fe, &menus, 15);
    type_keys(&mut fe, &clear);
    type_keys(&mut fe, &[EditKey::Char('7'), EditKey::Escape]);
    click(&mut fe, &menus, 3);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.settings.accelerate, 10);

    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, 17);
    let name = "Bob".chars().map(EditKey::Char).chain([EditKey::Enter]);
    type_keys(&mut fe, &name.collect::<Vec<_>>());
    assert_eq!(fe.settings().players[0], "Bob");
    assert!(texts(&mut fe).contains(&"Bob".to_owned()));
}

/// After a finished race: the ranking, OK to the all-time totals, OK to the main menu; a race left
/// early goes to the main menu.
#[test]
fn results_show_two_pages_then_the_main_menu() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    let seconds = open_pod_math::Fixed::from_int;
    let results = RaceResults {
        rows: vec![
            ResultRow {
                racer: 1,
                name: "Viper".into(),
                player: false,
                finish: Finish::Finished(seconds(150)),
                best_lap: Some(seconds(49)),
            },
            ResultRow {
                racer: 0,
                name: "Player 1".into(),
                player: true,
                finish: Finish::Finished(seconds(152)),
                best_lap: Some(seconds(50)),
            },
            ResultRow {
                racer: 2,
                name: "Slate".into(),
                player: false,
                finish: Finish::Running,
                best_lap: None,
            },
        ],
        best_lap: Some(BestLap {
            name: "Viper".into(),
            time: seconds(49),
            player: false,
        }),
        player_best: Some(seconds(50)),
        second: None,
        lap_record: Some(seconds(49)),
        records: vec![
            ("Viper".into(), seconds(150)),
            ("Player 1".into(), seconds(152)),
        ],
        player: "Player 1".into(),
        laps: 3,
        attack: None,
    };
    fe.after_race(Some(results));
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::Results);
    let frame = fe.frame();
    let shown: Vec<&str> = frame.texts.iter().map(|t| t.text.as_str()).collect();
    for text in [
        "RANKING",
        "TRACK : Beltane",
        "1) Viper",
        "02'30\"00",
        "2) Player 1",
        "+ 02\"00",
        "3) Slate",
        "BEST LAP : Viper",
        "YOUR BEST :",
    ] {
        assert!(shown.contains(&text), "{text} not in {shown:?}");
    }
    assert_eq!(frame.tints.len(), 1);

    click(&mut fe, &menus, 0);
    let shown = texts(&mut fe);
    assert!(
        shown.contains(&"- ALL TIME BEST 3 LAPS -".to_owned()),
        "{shown:?}"
    );
    assert!(
        // Two spaces between the fields (`"%2u)  %s  %s"`).
        shown.contains(&" 2)  02'32\"00  Player 1".to_owned()),
        "{shown:?}"
    );
    click(&mut fe, &menus, 0);
    assert_eq!(fe.menu_id(), MAIN);

    fe.after_race(None);
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MAIN);
}

const PAUSE: MenuId = MenuId::Pause;

/// The pause menu: Escape or Resume back to the race; the quits ask first, NO goes back to the
/// panel, YES ends the race or the game. Split screen: both players' rows banded; each player's
/// best by name, player 1's unless they drove the race's best, player 2's below it always.
#[test]
fn split_results_show_each_players_best() {
    let Some((mut fe, _)) = front_end() else {
        return;
    };
    let seconds = open_pod_math::Fixed::from_int;
    let row = |racer, name: &str, player, total| ResultRow {
        racer,
        name: name.into(),
        player,
        finish: Finish::Finished(seconds(total)),
        best_lap: Some(seconds(total / 3)),
    };
    let results = RaceResults {
        rows: vec![
            row(1, "Player 2", true, 147),
            row(2, "Viper", false, 150),
            row(0, "Player 1", true, 152),
        ],
        best_lap: Some(BestLap {
            name: "Player 2".into(),
            time: seconds(49),
            player: false,
        }),
        player_best: Some(seconds(50)),
        second: Some(SecondResult {
            name: "Player 2".into(),
            best_lap: Some(seconds(49)),
        }),
        lap_record: Some(seconds(49)),
        records: Vec::new(),
        player: "Player 1".into(),
        laps: 3,
        attack: None,
    };
    fe.after_race(Some(results));
    dropped_frame(&mut fe);
    let frame = fe.frame();
    let shown: Vec<&str> = frame.texts.iter().map(|t| t.text.as_str()).collect();
    for text in ["Player 1's BEST LAP :", "Player 2's BEST LAP :"] {
        assert!(shown.contains(&text), "{text} not in {shown:?}");
    }
    assert!(!shown.contains(&"YOUR BEST :"), "{shown:?}");
    assert_eq!(frame.tints.len(), 2);
}

#[test]
fn the_pause_resumes_or_quits_after_asking() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    fe.pause();
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), PAUSE);
    assert_eq!(press(&mut fe, Action::Escape), Some(Outcome::Resume));

    // The focus opens on the first selectable option, Resume, not on the panel.
    fe.pause();
    dropped_frame(&mut fe);
    assert_eq!(press(&mut fe, Action::Activate), Some(Outcome::Resume));

    fe.pause();
    dropped_frame(&mut fe);
    assert_eq!(click(&mut fe, &menus, 1), Some(Outcome::Resume));

    // Quit to the main menu: asked, NO, asked again, YES.
    fe.pause();
    dropped_frame(&mut fe);
    assert_eq!(click(&mut fe, &menus, 3), None);
    let shown: Vec<i32> = fe.frame().sprites.iter().map(|s| s.id).collect();
    assert!(shown.contains(&8) && shown.contains(&12), "{shown:?}");
    assert_eq!(click(&mut fe, &menus, 7), None);
    assert_eq!(fe.menu_id(), PAUSE);
    click(&mut fe, &menus, 3);
    assert_eq!(click(&mut fe, &menus, 6), Some(Outcome::EndRace));
    assert_eq!(fe.menu_id(), MAIN);

    // Quit the game.
    fe.pause();
    dropped_frame(&mut fe);
    click(&mut fe, &menus, 4);
    assert_eq!(click(&mut fe, &menus, 6), Some(Outcome::Quit));
}

/// Opens the setup screen of the first car.
fn setup_screen(fe: &mut FrontEnd, menus: &MenuFile) {
    click(fe, menus, 0);
    click(fe, menus, 0);
    click(fe, menus, 28);
    click(fe, menus, 1);
    assert_eq!(fe.menu_id(), SETUP);
}

/// The slots show the car's saved setups; Load puts one into the values (`AS_PARAM_LOAD`,
/// `AS_FILE_MANAGE`); Escape leaves the slots (`MENU_PREC`).
#[test]
fn saved_setups_list_and_load() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    setup_screen(&mut fe, &menus);
    let shown = texts(&mut fe);
    assert!(shown.contains(&"Fast".to_owned()), "{shown:?}");
    assert_eq!(shown.iter().filter(|t| *t == "...").count(), 4);

    click(&mut fe, &menus, 1);
    assert_eq!(fe.menu_id(), SETUP);
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), SETUP);

    click(&mut fe, &menus, 10); // accelerate −1
    click(&mut fe, &menus, 1);
    click(&mut fe, &menus, 23);
    click(&mut fe, &menus, 3); // OK
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.settings, FAST);
}

/// Save names a slot and stores the values in it; the file is to be written (`AS_PARAM_SAVE`,
/// `AS_FILE_MANAGE`).
#[test]
fn a_setup_is_saved_under_a_name() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    setup_screen(&mut fe, &menus);
    click(&mut fe, &menus, 10); // accelerate −1
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, 24);
    let mut keys = vec![EditKey::End];
    keys.extend([EditKey::Backspace; 3]);
    keys.extend("Mine".chars().map(EditKey::Char));
    keys.push(EditKey::Enter);
    type_keys(&mut fe, &keys);

    let saves = fe.take_saves();
    assert_eq!(saves.len(), 1);
    let (file, slots) = &saves[0];
    assert_eq!(file, &fe.catalog().cars[0].file);
    assert_eq!(slots.slots[1].name, "Mine");
    assert!(slots.slots[1].used);
    let defaults = fe.catalog().cars[0].defaults;
    assert_eq!(slots.slots[1].settings.accelerate, defaults.accelerate - 1);
    assert!(texts(&mut fe).contains(&"Mine".to_owned()));
    assert_eq!(fe.take_saves(), Vec::new());
}

/// An empty slot's placeholder goes once typing starts, and comes back on Escape.
#[test]
fn an_empty_slot_is_typed_without_the_placeholder() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    setup_screen(&mut fe, &menus);
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, 24);
    type_keys(&mut fe, &[EditKey::Escape]);
    assert_eq!(texts(&mut fe).iter().filter(|t| *t == "...").count(), 4);

    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, 24);
    let mut keys: Vec<EditKey> = "Mine".chars().map(EditKey::Char).collect();
    keys.push(EditKey::Enter);
    type_keys(&mut fe, &keys);
    assert_eq!(fe.take_saves()[0].1.slots[1].name, "Mine");
}

/// Test drives the car alone and undamaged, then comes back to the setup (`AS_TEST_TRACK`).
#[test]
fn the_test_drive_returns_to_the_setup() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    setup_screen(&mut fe, &menus);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 4) else {
        panic!("no test drive");
    };
    // Whatever the chosen track, the test drive is on `Test`.
    assert_eq!(choice.track, RaceTrack::Test);
    assert_eq!(choice.options.opponents, 0);
    assert_eq!(choice.options.damage, DamageMode::Off);
    fe.after_race(None);
    assert_eq!(fe.menu_id(), SETUP);
    // The Escape that ended the drive is still down in the menus' first frame: it is not
    // taken twice.
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), SETUP);
    // The race after it has the options back.
    click(&mut fe, &menus, 3);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.options.opponents, 7);
}

/// A chosen option plays its sound, the menu click `FIX.MEG` 26 ("Bruitage menu"), before its
/// function; moving the focus plays none.
#[test]
fn a_chosen_option_clicks() {
    const MENU_CLICK: u16 = 26;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    press(&mut fe, Action::Down);
    assert_eq!(fe.take_sounds(), Vec::<u16>::new());
    click(&mut fe, &menus, 0);
    assert_eq!(fe.take_sounds(), [MENU_CLICK]);
    assert_eq!(fe.take_sounds(), Vec::<u16>::new());
}

/// Race mode → Time Attack → a track → the Time Attack menu.
fn time_attack_menu(fe: &mut FrontEnd, menus: &MenuFile) {
    click(fe, menus, 0);
    click(fe, menus, 6);
    assert_eq!(fe.menu_id(), TRACKS);
    click(fe, menus, 28);
    assert_eq!(fe.menu_id(), TIME_ATTACK);
}

#[test]
fn time_attack_runs_three_laps_alone() {
    const THREE_LAPS: usize = 0;
    const GO: usize = 8;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    let frame = fe.frame();
    assert!(
        frame
            .texts
            .iter()
            .any(|t| t.text == fe.catalog().tracks[0].name)
    );
    // The ghost list's rows are hidden with it, their dark plates too.
    let list_plate = 214;
    assert!(!frame.sprites.iter().any(|s| s.id == list_plate));
    // No kind of run yet: no GO.
    click(&mut fe, &menus, GO);
    assert_eq!(fe.menu_id(), TIME_ATTACK);

    click(&mut fe, &menus, THREE_LAPS);
    click(&mut fe, &menus, GO);
    assert_eq!(fe.menu_id(), CARS);
    // Back from the cars is the Time Attack menu.
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), TIME_ATTACK);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.kind, RunKind::TimeAttack);
    assert_eq!(choice.laps, 3);
    assert_eq!(choice.options.opponents, 0);
    assert_eq!(choice.track, RaceTrack::Listed(0));
}

#[test]
fn free_practice_is_one_endless_lap() {
    const FREE: usize = 1;
    const GO: usize = 8;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, FREE);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.kind, RunKind::FreePractice);
    assert_eq!(choice.laps, 1);
    assert_eq!(choice.options.opponents, 0);
}

#[test]
fn a_single_race_stays_a_race() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    press(&mut fe, Action::Escape);
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), RACE_MODE);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 28);
    assert_eq!(fe.menu_id(), CARS);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.kind, RunKind::Race);
}

/// A Time Attack run's result: three laps of four 15 s sectors, the second lap's first sector
/// faster; its times entered in the records.
fn attack_results(kind: RunKind) -> RaceResults {
    let seconds = open_pod_math::Fixed::from_int;
    let splits = vec![
        vec![seconds(15); 4],
        vec![seconds(14), seconds(15), seconds(15), seconds(15)],
        vec![seconds(15); 4],
    ];
    let sum = |lap: &Vec<open_pod_math::Fixed>| lap.iter().fold(seconds(0), |a, &b| a + b);
    let lap_times: Vec<_> = splits.iter().map(sum).collect();
    let mut records = Records::default();
    for lap in &splits {
        for (sector, &split) in lap.iter().enumerate() {
            records.insert_sector(sector, "Player 1", split);
        }
        records.insert_lap("Player 1", sum(lap), lap);
    }
    records.insert_total("Player 1", seconds(179), &lap_times, &[]);
    RaceResults {
        rows: Vec::new(),
        best_lap: None,
        player_best: None,
        second: None,
        records: vec![("Player 1".into(), seconds(179))],
        lap_record: None,
        player: "Player 1".into(),
        laps: 3,
        attack: Some(AttackResult {
            kind,
            lap_times,
            splits,
            total: seconds(179),
            records,
            ghosts: Vec::new(),
        }),
    }
}

fn shown(fe: &mut FrontEnd) -> Vec<String> {
    fe.frame().texts.iter().map(|t| t.text.clone()).collect()
}

/// Three laps: page 0 on menu 7, its OK opens menu 3 for pages 10 and 100, then back to Time
/// Attack's menu; Continue races again.
#[test]
fn three_laps_show_their_pages_then_time_attack() {
    const OK: usize = 0;
    const CONTINUE: usize = 1;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 8);
    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::ThreeLapsResults);
    let texts = shown(&mut fe);
    // Minutes blanked, ranks after the times.
    for text in [
        "Player 1",
        "   14\"00",
        "   15\"00",
        "01'00\"00",
        "00'59\"00",
        "02'59\"00",
        "(1)",
    ] {
        assert!(texts.iter().any(|t| t == text), "{text} not in {texts:?}");
    }
    assert!(fe.frame().tints.len() >= 3);

    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), MenuId::ThreeLapsMore);
    let texts = shown(&mut fe);
    let hall = fe.result_texts().hall_of_fame.clone();
    assert!(texts.contains(&hall), "{texts:?}");
    assert!(
        texts.iter().any(|t| t.starts_with("P1 14\"00")),
        "{texts:?}"
    );

    click(&mut fe, &menus, OK);
    let texts = shown(&mut fe);
    assert!(texts.iter().any(|t| t.contains("02'59\"00")), "{texts:?}");
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), TIME_ATTACK);

    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, CONTINUE) else {
        panic!("no race");
    };
    assert_eq!(choice.kind, RunKind::TimeAttack);
}

/// Free practice: page 0 with the session's best splits and sectors, then 10 and 100 on menu 6,
/// then the main menu (`FC_TAFREE_OK`).
#[test]
fn free_practice_shows_its_pages_then_the_main_menu() {
    const OK: usize = 0;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, 1);
    click(&mut fe, &menus, 8);
    fe.after_race(Some(attack_results(RunKind::FreePractice)));
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::FreeResults);
    let texts = shown(&mut fe);
    // The best lap's split of sector 1, the best sector 1 and its lap.
    for text in ["14\"00", "L2", "00'59\"00"] {
        assert!(texts.iter().any(|t| t == text), "{text} not in {texts:?}");
    }
    // Page 0 on the grid, image 0; pages 10 and 100 on the statistics, image 3.
    let background = |fe: &mut FrontEnd| fe.frame().sprites[0].id;
    assert_eq!(background(&mut fe), 0);
    click(&mut fe, &menus, OK);
    assert_eq!(background(&mut fe), 3);
    click(&mut fe, &menus, OK);
    assert_eq!(background(&mut fe), 3);
    let texts = shown(&mut fe);
    let laps = fe.result_texts().all_time_laps.clone();
    assert!(texts.contains(&laps), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("00'59\"00")), "{texts:?}");
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), MAIN);
}

/// Three laps' pause: option 2 quits to Time Attack's menu, images 14/15; asked with its warning
/// (option 10, image 13); YES ends the race there, without results (loop mode 7).
#[test]
fn three_laps_pause_quits_to_time_attack() {
    const QUIT_MODE: usize = 2;
    const YES: usize = 6;
    const NO: usize = 7;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 8);
    fe.pause();
    dropped_frame(&mut fe);
    let shown: Vec<i32> = fe.frame().sprites.iter().map(|s| s.id).collect();
    assert!(shown.contains(&14), "{shown:?}");

    assert_eq!(click(&mut fe, &menus, QUIT_MODE), None);
    let shown: Vec<i32> = fe.frame().sprites.iter().map(|s| s.id).collect();
    assert!(shown.contains(&8) && shown.contains(&13), "{shown:?}");
    assert!(!shown.contains(&12), "{shown:?}");
    click(&mut fe, &menus, NO);
    let shown: Vec<i32> = fe.frame().sprites.iter().map(|s| s.id).collect();
    assert!(shown.contains(&14) || shown.contains(&15), "{shown:?}");

    click(&mut fe, &menus, QUIT_MODE);
    assert_eq!(click(&mut fe, &menus, YES), Some(Outcome::EndRace));
    assert_eq!(fe.menu_id(), TIME_ATTACK);
    // Back from the race given up, the menus stay where the quit led.
    fe.after_race(None);
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), TIME_ATTACK);
}

/// Menu 18's ghost options.
mod ghost_options {
    pub(super) const GHOSTS: usize = 2;
    pub(super) const VIEW: usize = 5;
    pub(super) const IMPORT: usize = 6;
    pub(super) const EXPORT: usize = 7;
    pub(super) const GO: usize = 8;
    pub(super) const RANKS: [usize; 5] = [11, 13, 15, 17, 19];
}

/// Ghosts: the own view first, the run against the session's own ghost, a new one at first; once
/// kept, the next run races it.
#[test]
fn a_ghost_run_races_the_own_ghost() {
    use ghost_options::*;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    assert_eq!(fe.ghost_list_wanted(), None);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.kind, RunKind::TimeAttack);
    assert_eq!(choice.laps, 3);
    assert_eq!(choice.ghosts, GhostChoice::Own(OwnGhost::First));

    fe.own_ghost_kept();
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.ghosts, GhostChoice::Own(OwnGhost::Kept));
}

/// The Top 5 view lists the track's ghosts: its total as `mm"ss'cc`, the driver, its best lap; the
/// chosen ranks are raced.
#[test]
fn a_ghost_run_races_the_chosen_ranks() {
    use ghost_options::*;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    click(&mut fe, &menus, VIEW);
    let track = fe.catalog().tracks[0].file.clone();
    assert_eq!(fe.ghost_list_wanted(), Some(track));
    let seconds = open_pod_math::Fixed::from_int;
    let line = |total, lap, name: &str| GhostLine {
        total: seconds(total),
        best_lap: seconds(lap),
        name: name.into(),
    };
    fe.show_ghost_list([
        Some(line(130, 41, "Viper")),
        None,
        Some(line(140, 44, "Player 1")),
        None,
        None,
    ]);
    let texts: Vec<String> = fe.frame().texts.iter().map(|t| t.text.clone()).collect();
    for text in ["02\"10'00  Viper", "00\"41'00", "02\"20'00  Player 1"] {
        assert!(texts.iter().any(|t| t == text), "{text} not in {texts:?}");
    }

    // A rank without a ghost stays unchosen.
    click(&mut fe, &menus, RANKS[0]);
    click(&mut fe, &menus, RANKS[1]);
    click(&mut fe, &menus, RANKS[2]);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.ghosts, GhostChoice::Ranks(vec![1, 3]));
}

/// Import asks for the track's pack, with the chosen ranks to replace, and the list anew; export
/// for the chosen ranks with a ghost.
#[test]
fn the_ghost_list_imports_and_exports() {
    use ghost_options::*;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    click(&mut fe, &menus, VIEW);
    let track = fe.catalog().tracks[0].file.clone();
    fe.ghost_list_wanted();
    let line = GhostLine {
        total: open_pod_math::Fixed::from_int(130),
        best_lap: open_pod_math::Fixed::from_int(41),
        name: "Viper".into(),
    };
    fe.show_ghost_list([Some(line.clone()), Some(line), None, None, None]);

    click(&mut fe, &menus, IMPORT);
    assert_eq!(
        fe.ghost_transfer_wanted(),
        Some(GhostTransfer::Import {
            track: track.clone(),
            direction: TrackDirection::Forward,
            replace: Vec::new(),
        })
    );
    assert_eq!(fe.ghost_list_wanted(), Some(track.clone()));

    // The chosen ranks are the ones an import may replace.
    click(&mut fe, &menus, RANKS[1]);
    click(&mut fe, &menus, IMPORT);
    assert_eq!(
        fe.ghost_transfer_wanted(),
        Some(GhostTransfer::Import {
            track: track.clone(),
            direction: TrackDirection::Forward,
            replace: vec![2],
        })
    );
    click(&mut fe, &menus, EXPORT);
    assert_eq!(
        fe.ghost_transfer_wanted(),
        Some(GhostTransfer::Export {
            track,
            direction: TrackDirection::Forward,
            track_index: 0,
            ranks: vec![2],
        })
    );
}

/// Back to three laps, no ghosts.
#[test]
fn three_laps_race_no_ghosts() {
    use ghost_options::*;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.ghosts, GhostChoice::None);
}

/// A ghost run's results, menu 5: page 0 the laps beside the ghost's and their differences, then
/// pages 10 and 100 on the statistics image (10), then Time Attack's menu; Continue races again.
#[test]
fn a_ghost_run_shows_its_pages_then_time_attack() {
    use ghost_options::*;
    const OK: usize = 0;
    const LAP_2: usize = 2;
    const CONTINUE: usize = 4;
    const FIRST_ROW: i32 = 92;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    click(&mut fe, &menus, GO);
    let mut results = attack_results(RunKind::TimeAttack);
    let seconds = open_pod_math::Fixed::from_int;
    if let Some(run) = &mut results.attack {
        run.ghosts = vec![GhostTimes {
            lap_times: vec![seconds(61), seconds(62), seconds(63)],
            splits: vec![vec![seconds(15); 4]; 3],
        }];
    }
    fe.after_race(Some(results.clone()));
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::GhostResults);
    let frame = fe.frame();
    assert_eq!(frame.sprites[0].id, 0);
    let texts: Vec<String> = frame.texts.iter().map(|t| t.text.clone()).collect();
    for text in ["Player 1", "01'00\"00", "01'01\"00", "03'06\"00"] {
        assert!(texts.iter().any(|t| t == text), "{text} not in {texts:?}");
    }
    assert!(texts.iter().any(|t| t.starts_with('-')), "{texts:?}");

    // LAP 2 heads the page: its time on the first row, the digits 2, 3, 1.
    let row_of = |fe: &mut FrontEnd, text: &str| {
        fe.frame()
            .texts
            .iter()
            .find(|t| t.text == text)
            .map(|t| t.y)
    };
    assert_eq!(row_of(&mut fe, "01'00\"00"), Some(FIRST_ROW));
    click(&mut fe, &menus, LAP_2);
    assert_eq!(row_of(&mut fe, "00'59\"00"), Some(FIRST_ROW));
    let digits: Vec<i32> = fe
        .frame()
        .sprites
        .iter()
        .map(|s| s.id)
        .filter(|id| (3..=5).contains(id))
        .collect();
    assert_eq!(digits, [4, 5, 3]);
    // The difference in the second font: 59 against 62.
    assert!(fe.frame().texts.iter().any(|t| t.text == "- 03'00"));

    click(&mut fe, &menus, OK);
    assert_eq!(fe.frame().sprites[0].id, 10);
    click(&mut fe, &menus, OK);
    assert_eq!(fe.frame().sprites[0].id, 10);
    click(&mut fe, &menus, OK);
    assert_eq!(fe.menu_id(), TIME_ATTACK);

    fe.after_race(Some(results));
    dropped_frame(&mut fe);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, CONTINUE) else {
        panic!("no race");
    };
    assert_eq!(choice.kind, RunKind::TimeAttack);
}

/// The ghost page's fastest lap of the run, not a record, stands on a green band
/// (keep RGB 238, 255, 238; add 0, 119, 0); a record's band would be red.
#[test]
fn the_ghost_page_marks_the_fastest_lap_green() {
    use ghost_options::*;
    const GREEN: [u8; 3] = [0, 119, 0];
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    click(&mut fe, &menus, GO);
    let mut results = attack_results(RunKind::TimeAttack);
    let seconds = open_pod_math::Fixed::from_int;
    if let Some(run) = &mut results.attack {
        run.ghosts = vec![GhostTimes {
            lap_times: vec![seconds(61), seconds(62), seconds(63)],
            splits: vec![vec![seconds(15); 4]; 3],
        }];
        run.records
            .insert_lap("Record", seconds(50), &[seconds(12); 4]);
    }
    fe.after_race(Some(results));
    dropped_frame(&mut fe);
    let frame = fe.frame();
    let green = frame.tints.iter().filter(|t| t.add == GREEN).count();
    assert_eq!(green, 1);
}

/// After a ghost run kept as the own ghost, the next run races it: through the results and GO, or
/// Continue.
#[test]
fn the_next_run_races_the_kept_own_ghost() {
    use ghost_options::*;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(_)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    fe.own_ghost_kept();
    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::GhostResults);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 4) else {
        panic!("no race");
    };
    assert_eq!(choice.ghosts, GhostChoice::Own(OwnGhost::Kept));

    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    for _ in 0..3 {
        click(&mut fe, &menus, 0);
    }
    assert_eq!(fe.menu_id(), TIME_ATTACK);
    click(&mut fe, &menus, GO);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.ghosts, GhostChoice::Own(OwnGhost::Kept));
}

/// The records screen, menu 35: six tracks a page; from the main menu a race's best, Time Attack's
/// total and lap; Next pages on, after the last the first; Quit goes back where it came from.
#[test]
fn the_records_screen_pages_through_the_tracks() {
    use open_pod_menu::{RecordCell, RecordsOrigin, TRACKS_PER_PAGE};
    const MAIN_RECORDS: usize = 5;
    const QUIT: usize = 0;
    const NEXT: usize = 1;
    const RECORDS_SCREEN: MenuId = MenuId::Records;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    // Every track as built, then every track mirrored.
    let catalog = fe.catalog().tracks.clone();
    let tracks: Vec<(String, TrackDirection)> = [TrackDirection::Forward, TrackDirection::Mirrored]
        .into_iter()
        .flat_map(|d| catalog.iter().map(move |t| (t.file.clone(), d)))
        .collect();
    click(&mut fe, &menus, MAIN_RECORDS);
    assert_eq!(fe.menu_id(), RECORDS_SCREEN);
    let request = fe.records_wanted().expect("a page");
    assert_eq!(request.origin, RecordsOrigin::Main);
    assert_eq!(request.tracks, tracks[..TRACKS_PER_PAGE]);

    let cell = |name: &str, time| RecordCell {
        name: name.into(),
        time: open_pod_math::Fixed::from_int(time),
    };
    fe.show_records(vec![[
        cell("Luigi", 158),
        cell("Jos", 240),
        RecordCell::default(),
    ]]);
    let texts = fe.frame().texts;
    let at = |text: &str| texts.iter().find(|t| t.text == text).map(|t| (t.x, t.y));
    assert_eq!(at(&catalog[0].name), Some((45, 115)));
    // Right-aligned at 269, 7 pixels a character; the time below.
    assert_eq!(at("Luigi"), Some((269 - 5 * 7, 106)));
    assert_eq!(at("02'38\"00"), Some((269 - 8 * 7, 124)));
    assert_eq!(at("Jos"), Some((269 + 148 - 3 * 7, 106)));

    let pages = tracks.len().div_ceil(TRACKS_PER_PAGE);
    for page in 1..=pages {
        click(&mut fe, &menus, NEXT);
        let first = (page % pages) * TRACKS_PER_PAGE;
        assert_eq!(
            fe.records_wanted().expect("a page").tracks[0],
            tracks[first]
        );
    }
    click(&mut fe, &menus, QUIT);
    assert_eq!(fe.menu_id(), MenuId::Main);

    // From Time Attack: its three best laps, and back to its menu.
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, 3);
    assert_eq!(
        fe.records_wanted().expect("a page").origin,
        RecordsOrigin::TimeAttack
    );
    click(&mut fe, &menus, QUIT);
    assert_eq!(fe.menu_id(), TIME_ATTACK);
}

/// The track menu's mirror button (option 59, `MIRROR_TRACK` 66): on a track with a mirrored
/// version it turns the direction; the preview flips, the title reverses, the race is mirrored. A
/// track without one is driven as built.
#[test]
fn the_mirror_button_mirrors_the_track() {
    use open_pod_menu::SpriteMirror;
    const MIRROR: usize = 59;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 0);
    assert_eq!(fe.menu_id(), TRACKS);
    let catalog = fe.catalog().tracks.clone();
    let Some(track) = catalog.iter().position(|t| t.mirrored) else {
        return;
    };
    // The page's boxes: 0–11, then 51–54.
    let boxes = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 51, 52, 53, 54];
    click(&mut fe, &menus, boxes[track % 16]);
    let name = catalog[track].name.clone();
    let titled = |fe: &mut FrontEnd, text: &str| fe.frame().texts.iter().any(|t| t.text == text);
    assert!(titled(&mut fe, &name), "{name} as the title");

    click(&mut fe, &menus, MIRROR);
    assert_eq!(fe.track_direction(), TrackDirection::Mirrored);
    let reversed: String = name.chars().rev().collect();
    assert!(titled(&mut fe, &reversed), "{reversed} as the title");
    // The preview squeezes out and grows back flipped: 35 frames.
    let frames = |fe: &mut FrontEnd, count: usize| {
        for _ in 0..count {
            fe.update(&MenuInput {
                elapsed_ms: 1000 / 60,
                ..MenuInput::default()
            });
        }
    };
    frames(&mut fe, 3);
    assert!(
        fe.frame()
            .sprites
            .iter()
            .any(|s| s.size == Some((288, 122)))
    );
    frames(&mut fe, 40);
    let flipped = fe
        .frame()
        .sprites
        .iter()
        .filter(|s| s.mirror == SpriteMirror::Horizontal)
        .count();
    assert_eq!(flipped, 1, "the preview alone flipped");

    // Again: as built; and back.
    click(&mut fe, &menus, MIRROR);
    assert_eq!(fe.track_direction(), TrackDirection::Forward);
    click(&mut fe, &menus, MIRROR);

    click(&mut fe, &menus, 28);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.direction, TrackDirection::Mirrored);
}

/// The track menu's info lines: the length; in a single race the laps and the race's best total;
/// the best lap, which in Time Attack stands alone. Records are asked for once per track and run.
#[test]
fn the_track_menu_tells_length_laps_and_records() {
    let Some((fe, menus)) = front_end() else {
        return;
    };
    let mut fe = fe.with_track_texts(TrackInfoTexts {
        distance: "Miles".into(),
        metres_per_unit: 1600,
        laps: "Laps".into(),
    });
    let seconds = open_pod_math::Fixed::from_int;
    let mut records = Records::default();
    records.insert_total("A", seconds(161), &[seconds(54); 3], &[]);
    records.insert_lap("B", seconds(52), &[seconds(13); 4]);
    let shown = |fe: &mut FrontEnd| -> Vec<String> {
        fe.frame().texts.iter().map(|t| t.text.clone()).collect()
    };

    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 0);
    assert_eq!(fe.menu_id(), TRACKS);
    let track = fe.catalog().tracks[0].clone();
    let request = fe.track_records_wanted().expect("records asked");
    assert_eq!(
        (request.track.as_str(), request.kind),
        (track.file.as_str(), RunKind::Race)
    );
    assert_eq!(fe.track_records_wanted(), None);
    fe.show_track_records(&records);
    let texts = shown(&mut fe);
    let hundredths = track.length * 100 / 1600;
    let length = format!("Miles: {}.{:02}", hundredths / 100, hundredths % 100);
    for text in [
        length,
        format!("Laps: {}", track.laps),
        "02'41\"00".into(),
        "00'52\"00".into(),
    ] {
        assert!(texts.contains(&text), "{text} not in {texts:?}");
    }

    // Time Attack: the length and the best lap of its table.
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, 6);
    let request = fe.track_records_wanted().expect("records asked");
    assert_eq!(request.kind, RunKind::TimeAttack);
    fe.show_track_records(&records);
    let texts = shown(&mut fe);
    assert!(texts.contains(&"00'52\"00".into()), "{texts:?}");
    assert!(!texts.contains(&"02'41\"00".into()), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Laps")), "{texts:?}");
}

/// Two players taking turns: the kind's box ticked, the car menu asks player 1, then player 2;
/// three laps start with player 1 and Continue passes the turn; ghost runs pass it every run and
/// start again with player 1 back from the results.
#[test]
fn two_players_take_turns() {
    use open_pod_hud::Players;
    const THREE_LAPS: usize = 0;
    const GHOSTS: usize = 2;
    const GO: usize = 8;
    const BOXES: [usize; 2] = [30, 31];
    const CAR_GO: usize = 0;
    const NEXT_CAR: usize = 4;
    const THREE_LAPS_CONTINUE: usize = 1;
    const GHOST_OK: usize = 0;
    const GHOST_CONTINUE: usize = 4;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    let players = fe.settings().players.clone();
    let named = |fe: &mut FrontEnd, name: &str| fe.frame().texts.iter().any(|t| t.text == name);
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, THREE_LAPS);
    // A box shows when its image is drawn at its place.
    let shown = |fe: &mut FrontEnd, option: usize| {
        let menu = menus
            .menus
            .iter()
            .find(|m| i32::from(m.id) == TIME_ATTACK.id());
        let frame = &menu.expect("menu 18").options[option].frame;
        let at = (frame.left, frame.top);
        fe.frame().sprites.iter().any(|s| (s.x, s.y) == at)
    };
    assert_eq!(
        (shown(&mut fe, BOXES[0]), shown(&mut fe, BOXES[1])),
        (true, false)
    );
    click(&mut fe, &menus, BOXES[0]);

    // Player 1 keeps the first car; player 2 takes the next.
    click(&mut fe, &menus, GO);
    assert_eq!(fe.menu_id(), CARS);
    assert!(named(&mut fe, &players[0]));
    assert_eq!(click(&mut fe, &menus, CAR_GO), None);
    assert_eq!(fe.menu_id(), CARS);
    assert!(named(&mut fe, &players[1]), "player 2 chooses");
    click(&mut fe, &menus, NEXT_CAR);
    let Some(Outcome::Race(first)) = click(&mut fe, &menus, CAR_GO) else {
        panic!("no race");
    };
    assert_eq!(
        (first.players, first.driver),
        (Players::TakingTurns, Player::One)
    );

    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    let Some(Outcome::Race(second)) = click(&mut fe, &menus, THREE_LAPS_CONTINUE) else {
        panic!("no race");
    };
    assert_eq!(second.driver, Player::Two);
    assert_ne!(second.car, first.car, "player 2's car");
    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    let Some(Outcome::Race(third)) = click(&mut fe, &menus, THREE_LAPS_CONTINUE) else {
        panic!("no race");
    };
    assert_eq!((third.driver, third.car), (Player::One, first.car));

    // Ghosts: every run passes the turn; back from the results, player 1 again.
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    time_attack_menu(&mut fe, &menus);
    click(&mut fe, &menus, GHOSTS);
    assert_eq!(
        (shown(&mut fe, BOXES[0]), shown(&mut fe, BOXES[1])),
        (false, true)
    );
    click(&mut fe, &menus, BOXES[1]);
    let race = |fe: &mut FrontEnd, menus: &MenuFile| {
        click(fe, menus, GO);
        click(fe, menus, CAR_GO);
        match click(fe, menus, CAR_GO) {
            Some(Outcome::Race(choice)) => choice,
            other => panic!("no race: {other:?}"),
        }
    };
    assert_eq!(race(&mut fe, &menus).driver, Player::One);
    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    let Some(Outcome::Race(next)) = click(&mut fe, &menus, GHOST_CONTINUE) else {
        panic!("no race");
    };
    assert_eq!(next.driver, Player::Two);
    fe.after_race(Some(attack_results(RunKind::TimeAttack)));
    dropped_frame(&mut fe);
    for _ in 0..3 {
        click(&mut fe, &menus, GHOST_OK);
    }
    assert_eq!(fe.menu_id(), TIME_ATTACK);
    assert_eq!(race(&mut fe, &menus).driver, Player::One);
}

/// A race of three: the player second behind racer 2, racer 1 still driving.
fn championship_results() -> RaceResults {
    let seconds = open_pod_math::Fixed::from_int;
    let row = |racer: usize, name: &str, finish: Finish| ResultRow {
        racer,
        name: name.into(),
        player: racer == 0,
        finish,
        best_lap: Some(seconds(50)),
    };
    RaceResults {
        rows: vec![
            row(2, "Viper", Finish::Finished(seconds(150))),
            row(0, "Player 1", Finish::Finished(seconds(155))),
            row(1, "Slate", Finish::Running),
        ],
        best_lap: None,
        player_best: None,
        second: None,
        records: Vec::new(),
        lap_record: Some(seconds(48)),
        player: "Player 1".into(),
        laps: 3,
        attack: None,
    }
}

/// The simple championship: New, the car, the first track's menu, the race; menu 60's pages,
/// Restart and Continue; every listed track in turn; after the last, the main menu. Restart and the
/// next race carry the damage and set the grid.
#[test]
// The championship reads best in one piece.
#[allow(clippy::too_many_lines)]
fn a_championship_runs_every_track_in_turn() {
    use open_pod_menu::{Carry, ChampionshipRace, Grid};
    const CHAMPIONSHIP: usize = 1;
    const NEW: usize = 16;
    const CAR_GO: usize = 0;
    const TRACK_OK: usize = 0;
    const RESTART: usize = 1;
    const THIS_RACE: usize = 2;
    const OVERALL: usize = 3;
    const CONTINUE: usize = 7;
    const QUIT: usize = 10;
    const OK: usize = 11;
    const NO: usize = 14;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    let tracks = fe.catalog().tracks.clone();
    let shown = |fe: &mut FrontEnd| -> Vec<String> {
        fe.frame().texts.iter().map(|t| t.text.clone()).collect()
    };
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, CHAMPIONSHIP);
    assert_eq!(fe.menu_id(), MenuId::ChampionshipStart);
    click(&mut fe, &menus, NEW);
    assert_eq!(fe.menu_id(), CARS);
    assert_eq!(click(&mut fe, &menus, CAR_GO), None);
    assert_eq!(fe.menu_id(), MenuId::FirstTrack);
    assert!(shown(&mut fe).contains(&tracks[0].name));

    let race = |fe: &mut FrontEnd, option: usize| match click(fe, &menus, option) {
        Some(Outcome::Race(choice)) => choice,
        other => panic!("no race: {other:?}"),
    };
    let first = race(&mut fe, TRACK_OK);
    assert_eq!(
        first.championship,
        Some(ChampionshipRace {
            race: 0,
            carry: Carry::Fresh,
            grid: Grid::Standard,
        })
    );
    assert_eq!(
        (first.track, first.laps),
        (RaceTrack::Listed(0), tracks[0].laps)
    );

    fe.after_race(Some(championship_results()));
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::Standings);
    click(&mut fe, &menus, THIS_RACE);
    let texts = shown(&mut fe);
    for text in [
        "RACE RESULTS",
        "Viper",
        "3",
        "2",
        "0",
        "03'35\"00",
        "Penalty time :",
    ] {
        assert!(texts.iter().any(|t| t == text), "{text} not in {texts:?}");
    }
    click(&mut fe, &menus, OK);
    click(&mut fe, &menus, OVERALL);
    let texts = shown(&mut fe);
    assert!(
        texts.iter().any(|t| t == "Ranking after 1 track"),
        "{texts:?}"
    );
    click(&mut fe, &menus, OK);

    // Restart: the race again, from its start's damage and on its grid, its points taken back.
    let again = race(&mut fe, RESTART);
    assert_eq!(
        again.championship.map(|c| (c.carry, c.grid)),
        Some((Carry::RaceStart, Grid::Again))
    );
    fe.after_race(Some(championship_results()));
    dropped_frame(&mut fe);

    // Quit asks; No goes back to the buttons.
    click(&mut fe, &menus, QUIT);
    click(&mut fe, &menus, NO);
    assert_eq!(fe.menu_id(), MenuId::Standings);

    // Every listed track, 16 at most.
    let races = tracks.len().min(16);
    for (k, track) in tracks.iter().enumerate().take(races).skip(1) {
        click(&mut fe, &menus, CONTINUE);
        assert_eq!(fe.menu_id(), MenuId::NextTrack);
        // Its edit box, "100" top left, is not seen in the original.
        assert!(!shown(&mut fe).contains(&"100".to_owned()));
        let next = race(&mut fe, TRACK_OK);
        // The track's laps (`POD0.NS`: 5 on BANK); the last race's result reversed.
        assert_eq!(
            (
                next.track,
                next.laps,
                next.championship.map(|c| (c.carry, c.grid))
            ),
            (
                RaceTrack::Listed(k),
                track.laps,
                Some((Carry::LastRace, Grid::Reversed))
            )
        );
        fe.after_race(Some(championship_results()));
        dropped_frame(&mut fe);
    }
    click(&mut fe, &menus, OVERALL);
    assert!(
        shown(&mut fe).contains(&format!("Ranking after {races} tracks")),
        "{:?}",
        shown(&mut fe)
    );
    // The leader's points: 3 a race, the restart not counted twice.
    assert!(shown(&mut fe).contains(&(3 * races).to_string()));
    click(&mut fe, &menus, OK);
    click(&mut fe, &menus, CONTINUE);
    assert_eq!(fe.menu_id(), MenuId::Main);
}

/// Back from the next track (menu 20) undoes Continue's count (`MENU_PREC`): the standings still
/// rank after the races run, and Continue goes on to the same next track.
#[test]
fn back_from_the_next_track_keeps_the_race_count() {
    const CHAMPIONSHIP: usize = 1;
    const NEW: usize = 16;
    const CAR_GO: usize = 0;
    const TRACK_OK: usize = 0;
    const OVERALL: usize = 3;
    const PAGE_OK: usize = 11;
    const CONTINUE: usize = 7;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    if fe.catalog().tracks.len() < 3 {
        return;
    }
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, CHAMPIONSHIP);
    click(&mut fe, &menus, NEW);
    click(&mut fe, &menus, CAR_GO);
    assert!(matches!(
        click(&mut fe, &menus, TRACK_OK),
        Some(Outcome::Race(_))
    ));
    fe.after_race(Some(championship_results()));
    dropped_frame(&mut fe);

    click(&mut fe, &menus, CONTINUE);
    assert_eq!(fe.menu_id(), MenuId::NextTrack);
    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), MenuId::Standings);
    click(&mut fe, &menus, OVERALL);
    let ranking = |t: &String| t.starts_with("Ranking after");
    let shown: Vec<String> = texts(&mut fe).into_iter().filter(ranking).collect();
    assert_eq!(shown, ["Ranking after 1 track"]);

    click(&mut fe, &menus, PAGE_OK);
    click(&mut fe, &menus, CONTINUE);
    let Some(Outcome::Race(next)) = click(&mut fe, &menus, TRACK_OK) else {
        panic!("no race");
    };
    assert_eq!(next.track, RaceTrack::Listed(1));
}

/// A championship race quit from the pause goes back to its track (menu 20); back from there,
/// the standings rank after the races finished, and Continue offers the quit race again.
#[test]
fn back_from_a_quit_race_keeps_the_race_count() {
    const CHAMPIONSHIP: usize = 1;
    const NEW: usize = 16;
    const CAR_GO: usize = 0;
    const TRACK_OK: usize = 0;
    const OVERALL: usize = 3;
    const PAGE_OK: usize = 11;
    const CONTINUE: usize = 7;
    const QUIT_MODE: usize = 2;
    const YES: usize = 6;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    if fe.catalog().tracks.len() < 3 {
        return;
    }
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, CHAMPIONSHIP);
    click(&mut fe, &menus, NEW);
    click(&mut fe, &menus, CAR_GO);
    click(&mut fe, &menus, TRACK_OK);
    fe.after_race(Some(championship_results()));
    dropped_frame(&mut fe);
    click(&mut fe, &menus, CONTINUE);
    assert!(matches!(
        click(&mut fe, &menus, TRACK_OK),
        Some(Outcome::Race(_))
    ));

    // Race 2 given up.
    fe.pause();
    dropped_frame(&mut fe);
    click(&mut fe, &menus, QUIT_MODE);
    assert_eq!(click(&mut fe, &menus, YES), Some(Outcome::EndRace));
    fe.after_race(None);
    dropped_frame(&mut fe);
    assert_eq!(fe.menu_id(), MenuId::NextTrack);

    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), MenuId::Standings);
    click(&mut fe, &menus, OVERALL);
    let ranking = |t: &String| t.starts_with("Ranking after");
    let shown: Vec<String> = texts(&mut fe).into_iter().filter(ranking).collect();
    assert_eq!(shown, ["Ranking after 1 track"]);

    click(&mut fe, &menus, PAGE_OK);
    click(&mut fe, &menus, CONTINUE);
    let Some(Outcome::Race(again)) = click(&mut fe, &menus, TRACK_OK) else {
        panic!("no race");
    };
    assert_eq!(again.track, RaceTrack::Listed(1));
}

/// A championship saved after its fourth race (menu 60's Save, menu 45), then loaded from menu 40:
/// its standings and next track again.
#[test]
fn a_championship_saves_after_four_races_and_loads_back() {
    use open_pod_menu::ChampionshipRequest;
    const CHAMPIONSHIP: usize = 1;
    const NEW: usize = 16;
    const CAR_GO: usize = 0;
    const TRACK_OK: usize = 0;
    const CONTINUE: usize = 7;
    const SAVE: usize = 9;
    const SLOT: usize = 2;
    const LOAD: usize = 17;
    const SAVE_MENU: MenuId = MenuId::ChampionshipSave;
    const STANDINGS: MenuId = MenuId::Standings;
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    if fe.catalog().tracks.len() < 5 {
        return;
    }
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, CHAMPIONSHIP);
    click(&mut fe, &menus, NEW);
    click(&mut fe, &menus, CAR_GO);
    for race in 0..4 {
        if race > 0 {
            click(&mut fe, &menus, CONTINUE);
        }
        assert!(matches!(
            click(&mut fe, &menus, TRACK_OK),
            Some(Outcome::Race(_))
        ));
        fe.after_race(Some(championship_results()));
        dropped_frame(&mut fe);
        assert_eq!(fe.menu_id(), STANDINGS);
        // Saving after races 4, 8 and 12: before, Save does nothing.
        if race < 3 {
            click(&mut fe, &menus, SAVE);
            assert_eq!(fe.menu_id(), STANDINGS);
        }
    }

    click(&mut fe, &menus, SAVE);
    assert_eq!(fe.menu_id(), SAVE_MENU);
    let Some(ChampionshipRequest::Slots(files)) = fe.take_championship_request() else {
        panic!("no slots asked for");
    };
    assert_eq!((files.len(), files[SLOT].as_str()), (16, "POD2.NS"));
    fe.show_championship_slots(vec![None; 16]);
    click(&mut fe, &menus, SLOT);
    let mut keys: Vec<EditKey> = "part1".chars().map(EditKey::Char).collect();
    keys.push(EditKey::Enter);
    type_keys(&mut fe, &keys);
    let Some(ChampionshipRequest::Save { file, save }) = fe.take_championship_request() else {
        panic!("not saved");
    };
    assert_eq!((file.as_str(), save.name.as_str()), ("POD2.NS", "part1"));
    assert_eq!((save.state.done, save.racers.len()), (3, 3));
    assert_eq!(save.racers[2].points, 4 * 3);

    // Another session: main menu, championship, the slot, Load.
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    click(&mut fe, &menus, 0);
    click(&mut fe, &menus, CHAMPIONSHIP);
    assert_eq!(fe.menu_id(), MenuId::ChampionshipStart);
    assert!(matches!(
        fe.take_championship_request(),
        Some(ChampionshipRequest::Slots(_))
    ));
    let mut slots = vec![None; 16];
    slots[SLOT] = Some(save.clone());
    fe.show_championship_slots(slots);
    // Load waits for a slot that loads.
    click(&mut fe, &menus, LOAD);
    assert_eq!(fe.take_championship_request(), None);
    click(&mut fe, &menus, SLOT);
    click(&mut fe, &menus, LOAD);
    let Some(ChampionshipRequest::Load(loaded)) = fe.take_championship_request() else {
        panic!("not loaded");
    };
    assert_eq!(loaded, save);
    fe.championship_loaded(championship_results());
    assert_eq!(fe.menu_id(), STANDINGS);
    click(&mut fe, &menus, CONTINUE);
    let Some(Outcome::Race(next)) = click(&mut fe, &menus, TRACK_OK) else {
        panic!("no race");
    };
    assert_eq!(next.track, RaceTrack::Listed(4));
}

const CONTROLS: MenuId = MenuId::Controls;

/// Menu 13's rows of the six actions' sources, and its device images: pad, keyboard.
mod controls {
    pub(super) const OPTIONS_BUTTON: usize = 5;
    pub(super) const ACCELERATE: usize = 0;
    pub(super) const BACK: usize = 6;
    pub(super) const OK: usize = 7;
    pub(super) const PAD_IMAGE: i32 = 51;
    pub(super) const KEYBOARD_IMAGE: i32 = 53;
}

/// The options' Controls button, on the controls screen.
fn controls_screen() -> Option<(FrontEnd, MenuFile)> {
    let (mut fe, menus) = front_end()?;
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, controls::OPTIONS_BUTTON);
    Some((fe, menus))
}

fn shows_image(fe: &mut FrontEnd, id: i32) -> bool {
    fe.frame().sprites.iter().any(|s| s.id == id)
}

/// Options → Controls opens the controls screen at once (menu 11's device choice is left
/// out): player 1's six sources, the keyboard's image.
#[test]
fn the_controls_screen_shows_player_1() {
    let Some((mut fe, _)) = controls_screen() else {
        return;
    };
    assert_eq!(fe.menu_id(), CONTROLS);
    let shown = texts(&mut fe);
    for name in ["Up", "Down", "A", "Z", "Left", "Right"] {
        assert!(shown.iter().any(|t| t == name), "{name} in {shown:?}");
    }
    assert!(shows_image(&mut fe, controls::KEYBOARD_IMAGE));
    assert!(!shows_image(&mut fe, controls::PAD_IMAGE));
}

/// An action waits for its source, `?` in its row; the game hands it in. OK keeps the
/// bindings for the game to save, BACK drops them.
#[test]
fn an_action_takes_the_next_source() {
    let Some((mut fe, menus)) = controls_screen() else {
        return;
    };
    let w = Source::Key(Key::from_name("W").unwrap());
    click(&mut fe, &menus, controls::ACCELERATE);
    assert!(fe.capturing());
    assert!(texts(&mut fe).iter().any(|t| t == "?"));
    // Keys do nothing else meanwhile.
    press(&mut fe, Action::Down);
    fe.capture(w);
    assert!(!fe.capturing());
    let shown = texts(&mut fe);
    assert!(shown.iter().any(|t| t == "W"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Up"), "{shown:?}");

    click(&mut fe, &menus, controls::BACK);
    assert_eq!(fe.menu_id(), OPTIONS);
    assert_eq!(fe.take_bindings(), None);
    click(&mut fe, &menus, controls::OPTIONS_BUTTON);
    assert!(texts(&mut fe).iter().any(|t| t == "Up"));

    click(&mut fe, &menus, controls::ACCELERATE);
    fe.capture(w);
    click(&mut fe, &menus, controls::OK);
    assert_eq!(fe.menu_id(), OPTIONS);
    let bindings = fe.take_bindings().expect("saved");
    assert_eq!(
        bindings.source(Player::One, InputAction::Accelerate),
        Some(w)
    );
    assert_eq!(fe.take_bindings(), None);
}

/// Escape gives up waiting; the screen stays.
#[test]
fn escape_cancels_a_capture() {
    let Some((mut fe, menus)) = controls_screen() else {
        return;
    };
    click(&mut fe, &menus, controls::ACCELERATE);
    press(&mut fe, Action::Escape);
    assert!(!fe.capturing());
    assert_eq!(fe.menu_id(), CONTROLS);
    assert!(texts(&mut fe).iter().any(|t| t == "Up"));
}

/// The race's own keys and a pad's Back and Start are refused: the action waits on.
#[test]
fn reserved_keys_are_refused() {
    let Some((mut fe, menus)) = controls_screen() else {
        return;
    };
    click(&mut fe, &menus, controls::ACCELERATE);
    for name in ["F2", "Backspace", "F5", "Page down"] {
        fe.capture(Source::Key(Key::from_name(name).unwrap()));
        assert!(fe.capturing(), "{name}");
    }
    for button in [PadButton::Back, PadButton::Start] {
        fe.capture(Source::PadButton {
            pad: Pad {
                uuid: [1; 16],
                number: 1,
            },
            button,
        });
        assert!(fe.capturing(), "{button:?}");
    }
    fe.capture(Source::Key(Key::from_name("F10").unwrap()));
    assert!(!fe.capturing());
}

/// The player button, above Accelerate, shows player 2's sources; a pad's image for a pad.
#[test]
fn the_player_button_switches_players() {
    let Some((mut fe, menus)) = controls_screen() else {
        return;
    };
    press(&mut fe, Action::Up);
    press(&mut fe, Action::Activate);
    let shown = texts(&mut fe);
    for name in ["I", "K", "U", "O", "J", "L"] {
        assert!(shown.iter().any(|t| t == name), "{name} in {shown:?}");
    }

    click(&mut fe, &menus, controls::ACCELERATE);
    fe.capture(Source::PadButton {
        pad: Pad {
            uuid: [1; 16],
            number: 1,
        },
        button: PadButton::RightTrigger,
    });
    assert!(texts(&mut fe).iter().any(|t| t == "Pad RT"));
    assert!(shows_image(&mut fe, controls::PAD_IMAGE));
}

/// The screen names sources in the game's language: the original's key names, directions
/// and unbound text (`KIBOARD`, `CONTRLS`), the port's word for a pad.
#[test]
fn names_follow_the_language() {
    let Some((fe, menus)) = front_end() else {
        return;
    };
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let dictionary = GameData::new(DirSource::new(root))
        .load_dictionary(Language::French, "DIC_MNU")
        .unwrap();
    let mut fe = fe.with_control_texts(ControlTexts::from_dictionary(&dictionary, "Manette"));
    click(&mut fe, &menus, 2);
    click(&mut fe, &menus, controls::OPTIONS_BUTTON);
    let shown = texts(&mut fe);
    for name in ["Haut", "Bas", "A", "Z", "Gauche", "Droite"] {
        assert!(shown.iter().any(|t| t == name), "{name} in {shown:?}");
    }

    click(&mut fe, &menus, controls::ACCELERATE);
    fe.capture(Source::PadAxis {
        pad: Pad {
            uuid: [1; 16],
            number: 1,
        },
        axis: PadAxis::RightStickX,
        direction: Direction::Negative,
    });
    click(&mut fe, &menus, controls::ACCELERATE + 1);
    fe.capture(Source::Key(Key::LEFT));
    let shown = texts(&mut fe);
    assert!(shown.iter().any(|t| t == "Manette RS Gauche"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "NON CHOISI"), "{shown:?}");
}

/// Menu 25's options.
mod swap {
    pub(crate) const NEXT: usize = 1;
    pub(crate) const REPLACE: usize = 2;
    pub(crate) const RESET: usize = 3;
    pub(crate) const QUIT: usize = 4;
    pub(crate) const FIRST_SLOT: usize = 5;
    /// The car menu's button to it.
    pub(crate) const OPEN: usize = 7;
}

/// The car menu of a single race, then the car swap.
fn car_swap(fe: &mut FrontEnd, menus: &MenuFile) {
    click(fe, menus, 0);
    click(fe, menus, 0);
    click(fe, menus, 28);
    assert_eq!(fe.menu_id(), CARS);
    click(fe, menus, swap::OPEN);
    assert_eq!(fe.menu_id(), CAR_SWAP);
}

fn files(cars: &[CarChoice]) -> Vec<String> {
    cars.iter().map(|car| car.file.clone()).collect()
}

/// A bonus car takes the chosen slot; leaving hands the lists out, and the slot's setup is the new
/// car's.
#[test]
fn the_car_swap_replaces_a_slot() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    car_swap(&mut fe, &menus);
    let (race, bonus) = (fe.catalog().cars.clone(), fe.catalog().bonus_cars.clone());
    let bonus_image = |fe: &mut FrontEnd| {
        fe.frame()
            .sprites
            .iter()
            .find(|sprite| (sprite.x, sprite.y) == (260, 330))
            .map(|sprite| sprite.id)
    };
    assert_eq!(bonus_image(&mut fe), Some(bonus[0].preview + 2));

    click(&mut fe, &menus, swap::FIRST_SLOT + 2);
    click(&mut fe, &menus, swap::NEXT);
    assert_eq!(bonus_image(&mut fe), Some(bonus[1].preview + 2));
    click(&mut fe, &menus, swap::REPLACE);
    assert_eq!(fe.catalog().cars[2], bonus[1]);
    assert_eq!(fe.catalog().bonus_cars[1], race[2]);
    assert_eq!(bonus_image(&mut fe), Some(race[2].preview + 2));

    click(&mut fe, &menus, swap::QUIT);
    assert_eq!(fe.menu_id(), CARS);
    let lists = fe.take_car_lists().expect("the lists");
    assert_eq!(lists.race, files(&fe.catalog().cars));
    assert_eq!(lists.bonus[1], race[2].file);
    assert_eq!(fe.take_car_lists(), None);

    // The third car races with its own defaults.
    click(&mut fe, &menus, 4);
    click(&mut fe, &menus, 4);
    let Some(Outcome::Race(choice)) = click(&mut fe, &menus, 0) else {
        panic!("no race");
    };
    assert_eq!(choice.car, 2);
    assert_eq!(choice.settings, bonus[1].defaults);
}

/// Reset brings the shipped cars back and keeps every car; Escape leaves as Quit does.
#[test]
fn the_car_swap_resets_to_the_shipped_cars() {
    let Some((mut fe, menus)) = front_end() else {
        return;
    };
    car_swap(&mut fe, &menus);
    let mut all = files(&fe.catalog().cars);
    all.extend(files(&fe.catalog().bonus_cars));
    all.sort();

    click(&mut fe, &menus, swap::FIRST_SLOT);
    click(&mut fe, &menus, swap::REPLACE);
    assert_ne!(files(&fe.catalog().cars), fe.catalog().factory_cars);
    click(&mut fe, &menus, swap::RESET);
    assert_eq!(files(&fe.catalog().cars), fe.catalog().factory_cars);
    let mut after = files(&fe.catalog().cars);
    after.extend(files(&fe.catalog().bonus_cars));
    after.sort();
    assert_eq!(after, all);

    press(&mut fe, Action::Escape);
    assert_eq!(fe.menu_id(), CARS);
    let lists: CarLists = fe.take_car_lists().expect("the lists");
    assert_eq!(lists.race, fe.catalog().factory_cars);
}
