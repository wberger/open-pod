// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests against the original game data.
//!
//! The data is not part of the repository. These tests look for it as the game does
//! (`$OPEN_POD_DATA_DIR`), and pass with a notice when it is absent.

use std::fs;
use std::path::{Path, PathBuf};

use open_pod_data::{DirSource, GameData, Language, RecordTable, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::car::CarPart;
use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey};

fn data_dir() -> Option<PathBuf> {
    let dir = locate_data_dir(None);
    if dir.is_none() {
        eprintln!("POD data not found; skipping real-data test");
    }
    dir
}

/// Keys and block sizes per extension.
fn pbdf_params(ext: &str) -> Option<(u32, usize)> {
    Some(match ext {
        "BL3" | "BL4" | "BI2" => (0x0F7E, 0x4000),
        "BV3" | "BV4" => (0x0F2E, 0x4000),
        "CH3" | "CH4" => (0x0DD6, 0x4000),
        "BP3" => (0x0FAE, 0x4000),
        "BMD" => (0xEA1E, 0x200),
        "BRT" => (0xEAFA, 0x1000),
        "BBM" | "BVB" => (0x0F3A, 0x2000),
        _ => return None,
    })
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

#[test]
fn every_pbdf_file_decrypts_and_round_trips() {
    let Some(root) = data_dir() else { return };
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut checked = 0;
    for path in files {
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_uppercase();
        let Some((key, bs)) = pbdf_params(&ext) else {
            continue;
        };
        let bytes = fs::read(&path).unwrap();
        let file = PbdfFile::decrypt_with(&bytes, PbdfKey(key), BlockSize::new(bs).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            file.encrypt(),
            bytes,
            "{} does not round-trip",
            path.display()
        );
        // Auto-detection must agree with the game's fixed parameters.
        let detected = PbdfFile::decrypt(&bytes).unwrap();
        assert_eq!(detected.key(), PbdfKey(key), "{}", path.display());
        checked += 1;
    }
    // 33 BL3 + 33 BL4 + 32 BV + 2 CH + 4 BP3 + 2 BI2 + 15 BMD + 16 BRT + 6 BBM/BVB.
    assert_eq!(checked, 143, "unexpected number of PBDF files");
}

#[test]
fn every_car_parses_in_both_variants() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));
    for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
        let cars = data.cars(variant).unwrap();
        assert_eq!(cars.len(), 16, "{variant:?}");
        for entry in &cars {
            let car = data.load_car(entry).unwrap_or_else(|e| panic!("{e}"));
            assert!(car.settings.is_valid(), "{}: {:?}", entry.id, car.settings);
            assert_eq!(car.params.gear_count, 6, "{}", entry.id);
            assert_eq!(car.motor_curve.len(), 64, "{}", entry.id);
            assert!(car.models.textures.is_some(), "{}", entry.id);
            let page = variant.object_page_size();
            assert_eq!(car.models.textures.as_ref().unwrap().page_size, page);
            for wheel in &car.models.wheels {
                assert!(!wheel.mesh.is_empty(), "{}", entry.id);
            }
        }
    }
}

/// The car slots competitors name are the places in `VOITURES.BIN`, not the files sorted.
#[test]
fn the_race_cars_are_the_shipped_list() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));
    let ids: Vec<String> = data
        .race_cars(AssetVariant::Voodoo)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(
        ids,
        [
            "GAMMA", "SABER", "SCORP", "SHIVAN", "AV1", "DOPPLE", "BAKAR", "ARC"
        ]
    );
}

#[test]
fn alien_matches_the_documented_values() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));
    let entry = data
        .cars(AssetVariant::Software)
        .unwrap()
        .into_iter()
        .find(|c| c.id == "ALIEN")
        .unwrap();
    let car = data.load_car(&entry).unwrap();
    assert_eq!(car.name, "alien");
    let s = car.settings;
    assert_eq!(
        [s.accelerate, s.brakes, s.grip, s.handling, s.speed],
        [97, 36, 62, 65, 40]
    );
    assert_eq!(car.params.chassis_mass.to_f32(), 1500.0);
    assert!((car.params.ratios[1].to_f32() - 52.0481).abs() < 1e-3);
    let fr = car.params.part(CarPart::FrontRight);
    assert!((fr.radius.to_f32() - 0.64).abs() < 1e-4);
    assert!((fr.grip.x.to_f32() - 3.006).abs() < 1e-3);
    assert_eq!(car.models.textures.as_ref().unwrap().page_count(), 2);
}

#[test]
fn bv3_and_bv4_share_physics_parameters() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));
    let soft = data.cars(AssetVariant::Software).unwrap();
    let voodoo = data.cars(AssetVariant::Voodoo).unwrap();
    for (a, b) in soft.iter().zip(&voodoo) {
        let (a, b) = (data.load_car(a).unwrap(), data.load_car(b).unwrap());
        assert_eq!(a.params, b.params);
        assert_eq!(a.motor_curve, b.motor_curve);
    }
}

#[test]
fn every_track_parses_in_both_variants() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));
    for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
        let tracks = data.tracks(variant).unwrap();
        assert_eq!(tracks.len(), 33, "{variant:?}");
        for entry in &tracks {
            // Parsing checks every offset-table boundary on the way.
            let track = data.load_track(entry).unwrap_or_else(|e| panic!("{e}"));
            let id = &entry.id;
            assert_eq!(track.route.textures.page_size, 256, "{id}");
            assert!(!track.route.sectors.is_empty(), "{id}");
            for sector in &track.route.sectors {
                assert_eq!(
                    sector.vertex_light.len(),
                    sector.mesh.vertices.len(),
                    "{id}"
                );
            }
            let reverse = track
                .reverse
                .as_ref()
                .expect("all shipped tracks have both");
            for direction in [&track.forward, reverse] {
                assert_eq!(direction.difficulties.len(), 3, "{id}");
                // The TEST track is an incomplete stub (no beacons, a shorter grid).
                if id != "TEST" {
                    assert_eq!(direction.grid.len(), 8, "{id}");
                    assert!(direction.beacons.is_some(), "{id}");
                }
            }
            if let Some(env) = &track.environment {
                assert_eq!(env.placements.len(), track.route.sectors.len() + 1, "{id}");
            }
            // Drivers' levels and attack chances as the game reads them.
            assert_eq!(track.competitors.len(), 3, "{id}");
            for driver in track.competitors.iter().flatten() {
                assert!((0..=20).contains(&driver.level), "{id} {driver:?}");
                assert!(driver.car.is_some(), "{id} {driver:?}");
                for attack in &driver.attacks {
                    assert!((0..=100).contains(&attack.percent), "{id} {attack:?}");
                }
            }
        }
    }
}

/// The HUD's files: layout, fonts, the race texts in every language and BELTANE's records.
#[test]
fn the_hud_files_parse() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));

    let layout = data.load_hud_layout().unwrap();
    assert_eq!(layout.records.len(), 219);
    let fonts = data.load_hud_fonts().unwrap();
    for record in &layout.records {
        if let Some(font) = &record.font {
            assert!(fonts.font(font).is_some(), "{font}");
        }
    }
    let dial = fonts.font("typo024").unwrap();
    assert!(fonts.chapter(&dial.chapter).is_some());

    for language in [
        Language::English,
        Language::French,
        Language::German,
        Language::Spanish,
        Language::Italian,
    ] {
        let texts = data.load_dictionary(language, "DIC_GAM").unwrap();
        assert!(!texts.text("CHRONO", "LAP").is_empty(), "{language:?}");
    }
    let records = data
        .load_records("BELTANE", RecordTable::TimeAttack)
        .unwrap();
    let best = records.expect("shipped").laps.first().map(|r| r.lap);
    assert!(best.is_some_and(|lap| lap.raw() > 0));
}

/// The films' stills: the 3dfx frame around the intro (512×384, its hole where a 320×208 film
/// sits centred) and the credits' six pages, a full screen then 250-wide columns.
#[test]
fn the_film_stills_parse() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));

    let frame = data.load_still("PLAK3DFX.BBM").unwrap();
    assert_eq!((frame.bitmap.width, frame.bitmap.height), (512, 384));
    let centre = frame.bitmap.pixels[192 * 512 + 256];
    assert!(centre.iter().all(|&c| c < 0x20), "{centre:?}");

    let pages = data.load_credit_pages().unwrap();
    let sizes: Vec<_> = pages
        .iter()
        .map(|p| p.bitmap.as_ref().map(|b| (b.width, b.height)))
        .collect();
    assert_eq!(sizes[0], Some((640, 480)));
    assert_eq!(sizes[1..], [Some((250, 480)); 5]);
    assert!(data.film_path("intropod.avi").unwrap().is_file());
}

#[test]
fn alderon_matches_the_python_reference() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));
    let entry = data
        .tracks(AssetVariant::Software)
        .unwrap()
        .into_iter()
        .find(|t| t.id == "ALDERON")
        .unwrap();
    let track = data.load_track(&entry).unwrap();
    assert_eq!(track.route.textures.page_count(), 7);
    assert_eq!(track.route.sectors.len(), 43);
    let vertices: usize = track
        .route
        .sectors
        .iter()
        .map(|s| s.mesh.vertices.len())
        .sum();
    assert_eq!(vertices, 5384);
    let env = track.environment.as_ref().unwrap();
    assert_eq!(env.descriptors.len(), 3);
    assert_eq!(env.all_placements().count(), 25);
    assert_eq!(track.lighting.unwrap().object_ambient, 6000);
    assert_eq!(track.repair_zones.len(), 1);
    let forward = &track.forward;
    assert_eq!(forward.beacons.as_ref().unwrap().beacons.len(), 11);
    assert_eq!(forward.beacons.as_ref().unwrap().sector_starts.len(), 3);
    assert_eq!(forward.lap_times.lap_min.unwrap().to_f32(), 30.0);
    assert_eq!(forward.difficulties[0].name, "EASY");
    let lines = forward.difficulties[0].driving_lines.as_ref().unwrap();
    assert_eq!(lines.positions.len(), 856);
    assert_eq!(lines.sections.len(), 8);
}

/// The front end's files: 37 menus with 806 options, three fonts, every listed track and car with a
/// file and a preview, every menu's pictures.
#[test]
fn menu_files_load() {
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(root));

    let menus = data.load_menus().unwrap();
    assert_eq!((menus.pause_menu, menus.exit_menu), (32, 1));
    assert_eq!(menus.menus.len(), 37);
    let options: usize = menus.menus.iter().map(|m| m.options.len()).sum();
    assert_eq!(options, 806);

    let fonts = data.load_menu_fonts().unwrap();
    let names: Vec<&str> = fonts.fonts.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Typo042.fnt", "Typo041.fnt", "Typo043.fnt"]);

    let tracks = data.track_list().unwrap();
    assert_eq!(tracks.len(), 32);
    // The track menu shows the level names: ZED in capitals, Plant 21 spaced.
    let level = |file: &str| {
        tracks
            .iter()
            .find(|t| t.file == file)
            .unwrap()
            .level
            .clone()
    };
    assert_eq!(
        (level("ZED"), level("PLANT21")),
        ("ZED".into(), "Plant 21".into())
    );
    // Beltane: 7717 m, the track menu's length.
    let beltane = tracks.iter().find(|t| t.file == "BELTANE").unwrap();
    assert_eq!((beltane.length, beltane.laps), (7717, 3));
    let files = data.tracks(AssetVariant::Voodoo).unwrap();
    for track in &tracks {
        assert!(files.iter().any(|t| t.id == track.file), "{}", track.file);
        let preview = data.load_preview(&track.file).unwrap().unwrap();
        assert_eq!(preview[0].width, 288);
    }
    for car in data.race_car_list().unwrap() {
        let preview = data.load_preview(&car.file).unwrap().unwrap();
        assert_eq!((preview[0].width, preview[0].height), (333, 257));
    }

    for menu in [0, 1, 10, 16, 17, 24, 26] {
        let screen = data.load_menu_screen(Language::English, menu).unwrap();
        let background = menus.menu(menu).unwrap().background;
        assert!(
            screen
                .unwrap()
                .iter()
                .any(|p| i32::from(p.id) == background),
            "menu {menu}"
        );
    }
}

/// Every shipped record file writes back byte for byte.
#[test]
fn records_write_back_as_shipped() {
    let Some(root) = data_dir() else { return };
    let mut files = Vec::new();
    walk(&root.join("RECORDS"), &mut files);
    assert_ne!(files.len(), 0);
    for path in files {
        let bytes = fs::read(&path).unwrap();
        let records = open_pod_formats::records::Records::from_file_bytes(&bytes).unwrap();
        assert!(records.to_file_bytes() == bytes, "{}", path.display());
    }
}

/// The shipped `.BRT` files are the tables the game makes for a track without one: every time and
/// part, from the track's reference times; only the names are random.
#[test]
fn shipped_records_are_generated_tables() {
    use open_pod_formats::records::{DEFAULT_NAMES, Records};
    let Some(root) = data_dir() else { return };
    let data = GameData::new(DirSource::new(&root));
    let tracks = data.tracks(AssetVariant::Voodoo).unwrap();
    let mut checked = 0;
    for entry in &tracks {
        let Some(shipped) = data
            .load_records(&entry.id, RecordTable::TimeAttack)
            .unwrap()
        else {
            continue;
        };
        let track = data.load_track(entry).unwrap();
        let times = track.forward.lap_times;
        let (Some(lap), Some(parts)) = (times.lap_avg, times.part_avg) else {
            panic!("{}: no reference times", entry.id);
        };
        let sectors = usize::from(shipped.lap_parts);
        let mut made = Records::generated(lap, &parts[..sectors], || 0);
        for name in shipped
            .totals
            .iter()
            .map(|e| &e.name)
            .chain(shipped.laps.iter().map(|e| &e.name))
        {
            assert!(DEFAULT_NAMES.contains(&name.as_str()), "{name}");
        }
        // Names aside, the same tables.
        for (m, s) in made.totals.iter_mut().zip(&shipped.totals) {
            m.name.clone_from(&s.name);
        }
        for (m, s) in made.laps.iter_mut().zip(&shipped.laps) {
            m.name.clone_from(&s.name);
        }
        for (table, s) in made.sectors.iter_mut().zip(&shipped.sectors) {
            for (m, s) in table.iter_mut().zip(s) {
                m.name.clone_from(&s.name);
            }
        }
        assert_eq!(made, shipped, "{}", entry.id);
        checked += 1;
    }
    assert_eq!(checked, 16);
}

/// The Optimized track: BL4's sectors and flare page, BL3's 256² decor, its sky and its
/// panorama (DOWNTOWN's BL4 panorama has other colours).
#[test]
fn an_optimized_track_takes_the_richer_parts() {
    let Some(dir) = data_dir() else { return };
    let data = GameData::new(DirSource::new(dir));
    let track = data.load_track_optimized("DOWNTOWN").unwrap();
    let entry = |variant| open_pod_data::TrackEntry {
        id: "DOWNTOWN".to_owned(),
        variant,
    };
    let voodoo = data.load_track(&entry(AssetVariant::Voodoo)).unwrap();
    let software = data.load_track(&entry(AssetVariant::Software)).unwrap();
    assert_eq!(track.route.sectors, voodoo.route.sectors);
    assert_eq!(track.sky.textures, software.sky.textures);
    assert_eq!(track.background, software.background);
    assert!(track.sky.flare.is_some());
    assert_eq!(track.sky.textures.page_size, 256);
    assert_eq!(track.background.textures.page_size, 256);
    let decor = &track.environment.as_ref().unwrap().descriptors;
    assert!(decor.iter().all(|d| d.textures.page_size == 256));
}

/// The Optimized car: BV4's models, BV3's 256² textures.
#[test]
fn an_optimized_car_takes_the_richer_parts() {
    let Some(dir) = data_dir() else { return };
    let data = GameData::new(DirSource::new(dir));
    let car = data.load_car_optimized("DOPPLE").unwrap();
    let voodoo = data
        .load_car(&open_pod_data::CarEntry {
            id: "DOPPLE".to_owned(),
            variant: AssetVariant::Voodoo,
        })
        .unwrap();
    assert_eq!(car.lods, voodoo.lods);
    assert_eq!(car.models.chassis, voodoo.models.chassis);
    assert_eq!(car.models.textures.unwrap().page_size, 256);
}

/// The chrome pages: 256 texels palettised in the `.CH3`, 128 in RGB565 in the `.CH4`.
#[test]
fn the_chrome_pages_load() {
    use open_pod_formats::AssetVariant;
    let Some(dir) = data_dir() else {
        return;
    };
    let data = open_pod_data::GameData::new(open_pod_data::DirSource::new(dir));
    for (variant, size) in [(AssetVariant::Software, 256), (AssetVariant::Voodoo, 128)] {
        let chrome = data.load_chrome(variant).expect("chrome");
        assert_eq!((chrome.page_count(), chrome.page_size), (1, size));
    }
}

/// No menu glyph carries a stripe down its last column, apart from the letter: Typo042's 'h'
/// and 'x' do in the file (drawn by the original too), cleared when loaded. ']' keeps its
/// stroke.
#[test]
fn menu_glyphs_have_no_stripe() {
    /// The palette index drawn as transparent.
    const TRANSPARENT: u8 = 0;
    let Some(root) = data_dir() else { return };
    let fonts = GameData::new(DirSource::new(root))
        .load_menu_fonts()
        .unwrap();
    let mut striped = Vec::new();
    for font in &fonts.fonts {
        let chapter = &fonts
            .chapters
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(&font.chapter))
            .unwrap()
            .chapter;
        let size = chapter.page_size;
        for glyph in &font.glyphs {
            let page = &chapter.pages[glyph.page];
            let opaque = |x: i32| {
                (glyph.top..=glyph.bottom)
                    .filter(|&y| {
                        page[usize::try_from(y).unwrap() * size + usize::try_from(x).unwrap()]
                            != TRANSPARENT
                    })
                    .count()
            };
            let stripe = opaque(glyph.right);
            if stripe * 2 > usize::try_from(glyph.height()).unwrap() && opaque(glyph.right - 1) == 0
            {
                striped.push((font.name.clone(), glyph.character as char, stripe));
            }
        }
    }
    assert!(striped.is_empty(), "{striped:?}");
}
