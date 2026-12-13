// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests against the OEM edition's data (POD 1.0).
//!
//! The data is not part of the repository. These tests read it from `$OPEN_POD_OEM_DATA_DIR`,
//! and pass with a notice when it is unset.

use open_pod_data::{
    DirSource, FOCUS_PLAYER_NAME, GameData, Language, Offer, OptionState, RecordTable, ResultsExit,
    Seats, StatePatch,
};
use open_pod_formats::menu::{NO_IMAGE, OptionKind};
use open_pod_formats::{AssetVariant, Edition};

const OEM_DATA_ENV: &str = "OPEN_POD_OEM_DATA_DIR";

fn oem_data() -> Option<GameData<DirSource>> {
    let Some(dir) = std::env::var_os(OEM_DATA_ENV) else {
        eprintln!("{OEM_DATA_ENV} unset; skipping OEM data test");
        return None;
    };
    Some(GameData::new(DirSource::new(dir)))
}

#[test]
fn the_data_is_oem() {
    let Some(data) = oem_data() else { return };
    assert_eq!(data.edition(), Edition::Oem);
    let tracks = data.track_list().unwrap();
    let files: Vec<_> = tracks.iter().map(|t| t.file.as_str()).collect();
    assert_eq!(files.len(), 12);
    assert_eq!(files[..3], ["POMPEII", "CANYON", "DOWNTOWN"]);
    assert!(tracks.iter().all(|t| t.shown && !t.mirrored));
}

#[test]
fn every_car_loads() {
    let Some(data) = oem_data() else { return };
    let cars = data.cars(AssetVariant::Software).unwrap();
    assert_eq!(cars.len(), 8);
    for entry in &cars {
        let car = data.load_car(entry).unwrap();
        assert_eq!(car.motor_curve.len(), 64, "{}", entry.id);
        assert!(!car.models.shadows[0].faces.is_empty(), "{}", entry.id);
    }
}

#[test]
fn every_menu_finds_its_pictures() {
    let Some(data) = oem_data() else { return };
    let menus = data.load_menus().unwrap();
    for menu in &menus.menus {
        let menu_id = i32::from(menu.id);
        let pictures = data
            .load_menu_screen(Language::English, menu_id)
            .unwrap()
            .unwrap();
        let has = |id: i32| pictures.iter().any(|p| i32::from(p.id) == id);
        assert!(
            menu.background < 0 || has(menu.background),
            "menu {menu_id}: background {}",
            menu.background
        );
    }
    let loading = data.load_preview("62").unwrap().unwrap();
    assert_eq!((loading[0].width, loading[0].height), (640, 480));
}

/// The menus take the later option numbers: the later options stand hidden, and OEM's
/// CHANGE PLAYER NAME leaves the later opponents button's place, still naming player 1.
#[test]
fn the_menus_take_the_later_numbering() {
    let Some(data) = oem_data() else { return };
    let menus = data.load_menus().unwrap();
    let count = |id: i32| menus.menu(id).unwrap().options.len();
    let later = [
        (0, 8),
        (7, 2),
        (10, 28),
        (16, 9),
        (17, 60),
        (18, 32),
        (24, 10),
        (51, 89),
    ];
    for (id, options) in later {
        assert_eq!(count(id), options, "menu {id}");
    }
    assert_eq!(count(53), 45);

    let options = &menus.menu(10).unwrap().options;
    let (placeholder, rename) = (&options[8], &options[27]);
    assert_eq!((placeholder.state, placeholder.activate), (-1, 0));
    assert_eq!(
        (rename.activate, rename.frame.left),
        (FOCUS_PLAYER_NAME, 53)
    );
    assert_eq!(options[7].links.down, 27);
}

/// OEM has no unlit pictures: where its inits leave a button to the background (state 2), the
/// later unlit slot is empty. Its Dolby ON/OFF become check boxes, the picture when checked.
#[test]
fn oem_buttons_have_no_unlit_pictures() {
    let Some(data) = oem_data() else { return };
    let menus = data.load_menus().unwrap();
    let kind = |menu: i32, option: usize| menus.menu(menu).unwrap().options[option].kind.clone();
    assert_eq!(
        kind(1, 0),
        OptionKind::Image {
            images: [262, NO_IMAGE, 262]
        }
    );
    assert_eq!(
        kind(0, 4),
        OptionKind::SubMenuImage {
            images: [NO_IMAGE, 44],
            menu: 1
        }
    );
    assert_eq!(
        kind(32, 3),
        OptionKind::Image {
            images: [5, NO_IMAGE, 5]
        }
    );
    assert_eq!(
        kind(10, 14),
        OptionKind::CheckBox {
            checked: false,
            images: [NO_IMAGE, 15]
        }
    );
    // The pause's quit question: YES.
    assert_eq!(
        kind(32, 6),
        OptionKind::Image {
            images: [9, NO_IMAGE, 9]
        }
    );
    assert_eq!(
        kind(26, 4),
        OptionKind::Image {
            images: [79, NO_IMAGE, 74]
        }
    );
    // A real unlit picture stays: the controls' Turn left.
    assert_eq!(
        kind(13, 11),
        OptionKind::Image {
            images: [54, 54, 47]
        }
    );
}

/// OEM's three laps results are one menu, 7, paging over the statistics; the later ones keep
/// page 0 on 7 and its OK opens menu 3, the statistics picture behind. OEM's results end on the
/// main menu.
#[test]
fn oem_three_laps_results_take_the_later_menus() {
    let Some(data) = oem_data() else { return };
    let menus = data.load_menus().unwrap();
    let results = menus.menu(7).unwrap();
    assert_eq!(
        (&results.options[0].kind, results.options[0].activate),
        (
            &OptionKind::SubMenuImage {
                images: [1, 2],
                menu: 3
            },
            153
        )
    );
    let more = menus.menu(3).unwrap();
    assert_eq!(
        (more.init, more.background, more.previous),
        (Some(149), 3, 7)
    );
    assert!(matches!(&more.options[0].kind, OptionKind::Poly(poly) if poly.variable == 38));
    let pictures = data
        .load_menu_screen(Language::English, 3)
        .unwrap()
        .unwrap();
    assert!(pictures.iter().any(|p| p.id == 3 && p.width == 640));
    assert_eq!(data.features().unwrap().results_exit, ResultsExit::MainMenu);
}

/// OEM: one seat, no mirrors or film frame; its plates over the later inits, the later options
/// hidden, CHANGE PLAYER NAME renumbered.
#[test]
fn oem_offers_fewer_features() {
    let Some(data) = oem_data() else { return };
    let features = data.features().unwrap();
    assert_eq!(
        (features.seats, features.mirrors, features.film_frame),
        (Seats::One, Offer::Absent, Offer::Absent)
    );
    let patch = |menu, option, state| StatePatch {
        menu,
        option,
        state,
    };
    for expected in [
        patch(0, 1, OptionState::Hidden),
        patch(0, 6, OptionState::Disabled),
        patch(10, 8, OptionState::Hidden),
        patch(10, 18, OptionState::Hidden),
        patch(10, 21, OptionState::Disabled),
        patch(10, 22, OptionState::Hidden),
        patch(10, 27, OptionState::Selectable),
        patch(17, 59, OptionState::Hidden),
        patch(18, 31, OptionState::Hidden),
    ] {
        assert!(features.patches.contains(&expected), "{expected:?}");
    }
    assert_eq!(features.moved(10, 8), 27);
}

#[test]
fn records_load() {
    let Some(data) = oem_data() else { return };
    for table in [RecordTable::TimeAttack, RecordTable::Normal] {
        assert!(data.load_records("CANYON", table).unwrap().is_some());
    }
}

#[test]
fn every_track_loads() {
    let Some(data) = oem_data() else { return };
    let tracks = data.tracks(AssetVariant::Software).unwrap();
    assert_eq!(tracks.len(), 13);
    for entry in &tracks {
        let track = data.load_track(entry).unwrap();
        let id = &entry.id;
        assert!(track.reverse.is_none(), "{id}");
        assert_eq!(track.forward.difficulties.len(), 3, "{id}");
        if id == "TEST" {
            continue;
        }
        assert_eq!(track.competitors.len(), 3, "{id}");
        assert!(!track.competitors[0].is_empty(), "{id}");
        assert!(!track.forward.grid.is_empty(), "{id}");
        let beacons = track.forward.beacons.as_ref().unwrap();
        assert!(beacons.sector_starts.len() >= 2, "{id}");
        assert_eq!(
            beacons.sector_lines.len(),
            beacons.sector_starts.len(),
            "{id}"
        );
    }
}

/// The checkpoints derived from the beacons' events are the ones the later editions list,
/// for the tracks whose beacons are the same.
#[test]
fn checkpoints_match_the_later_lists() {
    let Some(oem) = oem_data() else { return };
    let Some(later) = open_pod_data::locate_data_dir(None) else {
        eprintln!("POD data not found; skipping");
        return;
    };
    let later = GameData::new(DirSource::new(later));
    let later_tracks = later.tracks(AssetVariant::Software).unwrap();
    let mut compared = 0;
    for entry in oem.tracks(AssetVariant::Software).unwrap() {
        let Some(other) = later_tracks.iter().find(|t| t.id == entry.id) else {
            continue;
        };
        let (a, b) = (
            oem.load_track(&entry).unwrap(),
            later.load_track(other).unwrap(),
        );
        let (Some(a), Some(b)) = (&a.forward.beacons, &b.forward.beacons) else {
            continue;
        };
        if a.beacons != b.beacons {
            continue;
        }
        assert_eq!(a.sector_starts, b.sector_starts, "{}", entry.id);
        compared += 1;
    }
    eprintln!("{compared} tracks compared");
}
