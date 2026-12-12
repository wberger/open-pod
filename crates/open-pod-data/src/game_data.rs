// SPDX-License-Identifier: GPL-3.0-or-later
use std::io;
use std::path::PathBuf;

use open_pod_formats::car::Car;
use open_pod_formats::car_list::CarListEntry;
use open_pod_formats::championship_save::ChampionshipSave;
use open_pod_formats::common::TextureChapter;
use open_pod_formats::dictionary::Dictionary;
use open_pod_formats::hud::{FontFile, Layout};
use open_pod_formats::menu::MenuFile;
use open_pod_formats::picture::Picture;
use open_pod_formats::records::Records;
use open_pod_formats::setup_slots::SetupSlots;
use open_pod_formats::sound::SoundBank;
use open_pod_formats::still::{CreditPage, Still};
use open_pod_formats::track::Track;
use open_pod_formats::track_list::TrackListEntry;
use open_pod_formats::{AssetVariant, Edition, ParseContext};

use crate::{AssetSource, DataError, DirSource, Features, oem};

const CAR_DIR: &str = "BINARY/VOITURES";
const TRACK_DIR: &str = "BINARY/CIRCUITS";
const SOUND_DIR: &str = "BINARY/RESSON";
/// The bank of the game's own sounds, the menus' among them.
pub const FIXED_SOUNDS: &str = "FIX";
/// The game's dictionary: the race and wait texts.
pub const GAME_TEXTS: &str = "DIC_GAM";
/// A car file's extension before its variant digit: `.BV3`, `.BV4`.
const CAR_EXTENSION: &str = "BV";
/// A track file's extension before its variant digit: `.BL3`, `.BL4`.
const TRACK_EXTENSION: &str = "BL";
const SOUND_EXTENSION: &str = "MEG";
const PICTURE_EXTENSION: &str = "IMG";
const HUD_LAYOUT: &str = "BINARY/SCRIPTS/HABI.BIN";
/// The eight cars of the menus and the race, in slot order. The car-swap screen rewrites it and
/// [`BONUS_CARS`], here in the save folder.
const RACE_CARS: &str = "BINARY/SCRIPTS/VOITURES.BIN";
/// The cars the car-swap screen offers in their place.
const BONUS_CARS: &str = "BINARY/SCRIPTS/VOITURE2.BIN";
/// The race cars as shipped: what the car-swap screen's Reset restores.
const FACTORY_CARS: &str = "BINARY/SCRIPTS/VOIRESET.BIN";
const HUD_FONTS: &str = "BINARY/POLICES/HABILAGE.BP3";
const MENUS: &str = "BINARY/SCRIPTS/BETAMNU.BIN";
const MENU_FONTS: &str = "BINARY/POLICES/FNT_MENU.BP3";
/// The tracks of the menus.
const TRACK_LIST: &str = "BINARY/SCRIPTS/CIRCUITS.BIN";
/// Menu screens per language, previews of tracks and cars.
const PICTURE_DIR: &str = "BINARY/MIMG";
const DICTIONARY_DIR: &str = "BINARY/DICOS";
const RECORDS_DIR: &str = "RECORDS";
/// A car's saved setups, `<car>.prb` (category 10).
const PARAMS_DIR: &str = "Params";
const SETUPS_EXTENSION: &str = "prb";
/// The players' controls, in the save folder.
const CONTROLS: &str = "controls.toml";
/// The options, in the save folder: the original's `Ubi.ini` keys.
/// The options file in the save folder.
pub const SETTINGS_FILE: &str = "settings.toml";
/// The saved championships, `POD<slot>.<type>`.
const CHAMPIONSHIP_DIR: &str = "ChShip";
/// The films and their stills.
const VIDEO_DIR: &str = "BINARY/VIDEO";
const CREDIT_PAGES: &str = "CREDITS.BVB";
/// The race music in the game folder, as GOG's `glide2x.dll` plays it for the CD's track 2: a
/// wave file first, then an MP3 (`0x10008230`).
const MUSIC_FILES: [&str; 2] = ["Track02.wav", "Track02.mp3"];

/// A language with texts on the CD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    /// English.
    #[default]
    English,
    /// French.
    French,
    /// German.
    German,
    /// Spanish.
    Spanish,
    /// Italian.
    Italian,
}

impl Language {
    /// All, English first: the fallback order when a language is missing.
    pub const ALL: [Self; 5] = [
        Self::English,
        Self::French,
        Self::German,
        Self::Spanish,
        Self::Italian,
    ];

    /// Its place in the game's language table, which picks per-language tokens.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Its language in a locale, such as `fr-FR`, `de_AT.UTF-8` or `it`; `None` for others.
    #[must_use]
    pub fn from_locale(locale: &str) -> Option<Self> {
        let code = locale.split(['-', '_', '.']).next()?;
        Self::ALL
            .into_iter()
            .find(|language| language.code().eq_ignore_ascii_case(code))
    }

    /// Its ISO 639-1 code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
            Self::German => "de",
            Self::Spanish => "es",
            Self::Italian => "it",
        }
    }

    /// Its folder under `Dicos`.
    #[must_use]
    pub const fn folder(self) -> &'static str {
        match self {
            Self::English => "ENGLISH",
            Self::French => "FRENCH",
            Self::German => "GERMAN",
            Self::Spanish => "SPANISH",
            Self::Italian => "ITALIAN",
        }
    }
}

/// Which record table a race uses: its file extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecordTable {
    /// Time Attack: `.BRT`, the only kind shipped.
    TimeAttack,
    /// A race at easy difficulty: `.BRE`.
    Easy,
    /// A race at normal difficulty: `.BRM`.
    Normal,
    /// A race at hard difficulty: `.BRH`.
    Hard,
}

impl RecordTable {
    /// OEM keeps one race table for every difficulty.
    const fn extension(self, edition: Edition) -> &'static str {
        match (edition, self) {
            (Edition::Retail, Self::TimeAttack) => "BRT",
            (Edition::Retail, Self::Easy) => "BRE",
            (Edition::Retail, Self::Normal) => "BRM",
            (Edition::Retail, Self::Hard) => "BRH",
            (Edition::Oem, Self::TimeAttack) => "BR1",
            (Edition::Oem, Self::Easy | Self::Normal | Self::Hard) => "BR2",
        }
    }
}

/// A car file available in the data directory.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CarEntry {
    /// Upper-case file stem, e.g. `ALIEN`. It also names the car's sound bank and preview image.
    pub id: String,
    /// Asset generation of the file.
    pub variant: AssetVariant,
}

/// A file suffix with its variant's digit: `.BV4`.
fn suffix(extension: &str, variant: AssetVariant) -> String {
    format!(".{extension}{}", variant.digit())
}

impl CarEntry {
    /// Path of the file relative to `DATA`.
    pub fn path(&self) -> String {
        format!(
            "{CAR_DIR}/{}{}",
            self.id,
            suffix(CAR_EXTENSION, self.variant)
        )
    }
}

/// A track file available in the data directory.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackEntry {
    /// Upper-case file stem, e.g. `ALDERON`.
    pub id: String,
    /// Asset generation of the file.
    pub variant: AssetVariant,
}

impl TrackEntry {
    /// Path of the file relative to `DATA`.
    pub fn path(&self) -> String {
        format!(
            "{TRACK_DIR}/{}{}",
            self.id,
            suffix(TRACK_EXTENSION, self.variant)
        )
    }
}

/// Facade over an [`AssetSource`] that knows the layout of the `DATA` directory, and of the
/// folder the game saves to.
///
/// ```text
/// DATA (read only)          saves
/// ├ BINARY/…                ├ FANTOME/BELTANE1.seq, FaJoueur.seq
/// └ RECORDS/…               └ Params/av1.prb
/// ```
#[derive(Clone, Debug)]
pub struct GameData<S> {
    source: S,
    saves: Option<DirSource>,
    edition: Edition,
}

/// Without a save folder nothing was saved, and nothing can be.
struct NoSaves;

impl AssetSource for NoSaves {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("`{path}`: no save folder"),
        ))
    }

    fn list(&self, _dir: &str) -> io::Result<Vec<String>> {
        Ok(Vec::new())
    }
}

impl<S: AssetSource> GameData<S> {
    /// Wraps an asset source; without a save folder.
    pub fn new(source: S) -> Self {
        // The track list's layout tells the edition; without one, the later formats.
        let edition = source.read(TRACK_LIST).map_or(Edition::Retail, |bytes| {
            open_pod_formats::track_list::edition(&bytes)
        });
        Self {
            source,
            saves: None,
            edition,
        }
    }

    /// How to parse a file of a variant: in the data's edition.
    fn context(&self, variant: AssetVariant) -> ParseContext {
        ParseContext::new(variant).with_edition(self.edition)
    }

    /// The release the data comes from.
    pub fn edition(&self) -> Edition {
        self.edition
    }

    /// The folder the game saves to.
    #[must_use]
    pub fn with_saves(mut self, saves: DirSource) -> Self {
        self.saves = Some(saves);
        self
    }

    /// The underlying source.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// What the game saved, and saves to.
    pub(crate) fn saves(&self) -> &dyn AssetSource {
        match &self.saves {
            Some(saves) => saves,
            None => &NoSaves,
        }
    }

    /// All car files of a variant, sorted by id.
    pub fn cars(&self, variant: AssetVariant) -> Result<Vec<CarEntry>, DataError> {
        let ids = self.stems(CAR_DIR, &suffix(CAR_EXTENSION, variant))?;
        Ok(ids.into_iter().map(|id| CarEntry { id, variant }).collect())
    }

    /// The cars of the menus and the race, `VOITURES.BIN`: a car's place is its slot, the
    /// number a competitor's entry names.
    pub fn race_cars(&self, variant: AssetVariant) -> Result<Vec<CarEntry>, DataError> {
        Ok(self
            .race_car_list()?
            .into_iter()
            .map(|car| CarEntry {
                id: car.file,
                variant,
            })
            .collect())
    }

    /// All track files of a variant, sorted by id.
    pub fn tracks(&self, variant: AssetVariant) -> Result<Vec<TrackEntry>, DataError> {
        let ids = self.stems(TRACK_DIR, &suffix(TRACK_EXTENSION, variant))?;
        Ok(ids
            .into_iter()
            .map(|id| TrackEntry { id, variant })
            .collect())
    }

    /// A digest of what a network race reads, for the machines to compare: every track's
    /// `.BL4` and every car's `.BV4`, names and bytes, in name order. A network race runs on
    /// the 3dfx files whatever each player's style, so a track or car with only its software
    /// file fails, as not found.
    pub fn network_digest(&self) -> Result<u64, DataError> {
        let mut paths = Vec::new();
        let variants = [AssetVariant::Software, AssetVariant::Voodoo];
        for (dir, extension) in [(TRACK_DIR, TRACK_EXTENSION), (CAR_DIR, CAR_EXTENSION)] {
            let mut ids = std::collections::BTreeSet::new();
            for variant in variants {
                ids.extend(self.stems(dir, &suffix(extension, variant))?);
            }
            let read = suffix(extension, AssetVariant::Voodoo);
            paths.extend(ids.into_iter().map(|id| format!("{dir}/{id}{read}")));
        }
        let mut digest = Fnv::new();
        for path in paths {
            let bytes = self.source.read(&path).map_err(|source| DataError::Io {
                path: path.clone(),
                source,
            })?;
            digest.feed(path.as_bytes());
            digest.feed(&(bytes.len() as u64).to_le_bytes());
            digest.feed(&bytes);
        }
        Ok(digest.0)
    }

    /// Loads and parses a track.
    pub fn load_track(&self, entry: &TrackEntry) -> Result<Track, DataError> {
        let path = entry.path();
        let bytes = self.read(&path)?;
        log::debug!("parsing {path} ({} bytes)", bytes.len());
        Track::from_file_bytes(&bytes, self.context(entry.variant))
            .map_err(|source| DataError::Format { path, source })
    }

    /// The Optimized style's track: its BL4 and BL3 files composed, each part from the richer
    /// (`open_pod_formats::compose`); BL4's alone when it has no BL3.
    pub fn load_track_optimized(&self, id: &str) -> Result<Track, DataError> {
        let entry = |variant| TrackEntry {
            id: id.to_owned(),
            variant,
        };
        let voodoo = self.load_track(&entry(AssetVariant::Voodoo))?;
        Ok(match self.load_track(&entry(AssetVariant::Software)) {
            Ok(software) => open_pod_formats::compose::track(voodoo, software),
            Err(_) => voodoo,
        })
    }

    /// The Optimized style's car: its BV4 and BV3 files composed, as
    /// [`Self::load_track_optimized`].
    pub fn load_car_optimized(&self, id: &str) -> Result<Car, DataError> {
        let entry = |variant| CarEntry {
            id: id.to_owned(),
            variant,
        };
        let voodoo = self.load_car(&entry(AssetVariant::Voodoo))?;
        Ok(match self.load_car(&entry(AssetVariant::Software)) {
            Ok(software) => open_pod_formats::compose::car(voodoo, software),
            Err(_) => voodoo,
        })
    }

    /// Upper-case stems of the files in `dir` that end with `suffix`, sorted.
    fn stems(&self, dir: &str, suffix: &str) -> Result<Vec<String>, DataError> {
        let names = self.source.list(dir).map_err(|source| DataError::Io {
            path: dir.to_owned(),
            source,
        })?;
        let mut ids: Vec<String> = names
            .iter()
            .filter_map(|name| {
                name.to_ascii_uppercase()
                    .strip_suffix(suffix)
                    .map(str::to_owned)
            })
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// Loads and parses a car.
    pub fn load_car(&self, entry: &CarEntry) -> Result<Car, DataError> {
        let path = entry.path();
        let bytes = self.read(&path)?;
        log::debug!("parsing {path} ({} bytes)", bytes.len());
        Car::from_file_bytes(&bytes, self.context(entry.variant))
            .map_err(|source| DataError::Format { path, source })
    }

    /// The chrome page, `CHROME.CH3` or `.CH4` as the variant.
    pub fn load_chrome(&self, variant: AssetVariant) -> Result<TextureChapter, DataError> {
        let extension = match variant {
            AssetVariant::Software => "CH3",
            AssetVariant::Voodoo => "CH4",
        };
        let path = format!("{CAR_DIR}/CHROME.{extension}");
        let bytes = self.read(&path)?;
        open_pod_formats::chrome::from_file_bytes(&bytes, variant)
            .map_err(|source| DataError::Format { path, source })
    }

    /// Loads a sound bank by its name, such as `FIX` or a track's.
    pub fn load_sound_bank(&self, name: &str) -> Result<SoundBank, DataError> {
        let path = format!("{SOUND_DIR}/{name}.{SOUND_EXTENSION}");
        let data = self.read(&path)?;
        SoundBank::parse(&data).map_err(|source| DataError::Format { path, source })
    }

    /// Loads the HUD layout, `HABI.BIN`.
    pub fn load_hud_layout(&self) -> Result<Layout, DataError> {
        let data = self.read(HUD_LAYOUT)?;
        Layout::parse(&data).map_err(|source| DataError::Format {
            path: HUD_LAYOUT.to_owned(),
            source,
        })
    }

    /// Loads the HUD fonts, `HABILAGE.BP3`.
    pub fn load_hud_fonts(&self) -> Result<FontFile, DataError> {
        let data = self.read(HUD_FONTS)?;
        FontFile::from_file_bytes(&data).map_err(|source| DataError::Format {
            path: HUD_FONTS.to_owned(),
            source,
        })
    }

    /// What the release offers.
    pub fn features(&self) -> Result<Features, DataError> {
        Ok(match self.edition {
            Edition::Retail => Features::default(),
            Edition::Oem => oem::features(&self.parse(MENUS, open_pod_formats::menu::parse)?),
        })
    }

    /// Loads the menu definitions, `BETAMNU.BIN`.
    pub fn load_menus(&self) -> Result<MenuFile, DataError> {
        let mut menus = self.parse(MENUS, open_pod_formats::menu::parse)?;
        if self.edition == Edition::Oem {
            oem::number_as_later(&mut menus);
        }
        Ok(menus)
    }

    /// Loads the menu fonts, `FNT_MENU.BP3`, their glyphs' stray stripes cleared
    /// (`glyph_stripes`).
    pub fn load_menu_fonts(&self) -> Result<FontFile, DataError> {
        let mut fonts = self.parse(MENU_FONTS, FontFile::from_menu_file_bytes)?;
        crate::glyph_stripes::clear(&mut fonts);
        Ok(fonts)
    }

    /// The tracks of the menus, `CIRCUITS.BIN`, in their order.
    pub fn track_list(&self) -> Result<Vec<TrackListEntry>, DataError> {
        self.parse(TRACK_LIST, |bytes| {
            open_pod_formats::track_list::parse(bytes, self.edition)
        })
    }

    /// The eight cars of the menus, `VOITURES.BIN`, in slot order: as saved, else as shipped.
    pub fn race_car_list(&self) -> Result<Vec<CarListEntry>, DataError> {
        self.car_list(RACE_CARS)
    }

    /// The cars the car-swap screen offers, `VOITURE2.BIN`: as saved, else as shipped.
    pub fn bonus_car_list(&self) -> Result<Vec<CarListEntry>, DataError> {
        self.car_list(BONUS_CARS)
    }

    /// The race cars as shipped, `VOIRESET.BIN`.
    pub fn factory_car_list(&self) -> Result<Vec<CarListEntry>, DataError> {
        self.parse(FACTORY_CARS, open_pod_formats::car_list::parse)
    }

    /// Saves the race and bonus cars, which then take over from the shipped.
    pub fn save_car_lists(
        &self,
        race: &[CarListEntry],
        bonus: &[CarListEntry],
    ) -> Result<(), DataError> {
        for (path, list) in [(RACE_CARS, race), (BONUS_CARS, bonus)] {
            self.saves()
                .write(path, &open_pod_formats::car_list::to_bytes(list))
                .map_err(|source| DataError::Io {
                    path: path.to_owned(),
                    source,
                })?;
        }
        Ok(())
    }

    /// A car list of the save folder, else of `DATA`. A saved list naming a car `DATA` lacks, as
    /// one saved with another edition, gives way to the shipped.
    fn car_list(&self, path: &str) -> Result<Vec<CarListEntry>, DataError> {
        match self.saves().read(path) {
            Ok(data) => {
                let saved = open_pod_formats::car_list::parse(&data).map_err(|source| {
                    DataError::Format {
                        path: path.to_owned(),
                        source,
                    }
                })?;
                let installed = self.installed_cars()?;
                match saved.iter().find(|car| !installed.contains(&car.file)) {
                    None => Ok(saved),
                    Some(missing) => {
                        log::warn!(
                            "saved {path}: car {} not installed; as shipped",
                            missing.file
                        );
                        self.parse(path, open_pod_formats::car_list::parse)
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.parse(path, open_pod_formats::car_list::parse)
            }
            Err(source) => Err(DataError::Io {
                path: path.to_owned(),
                source,
            }),
        }
    }

    /// The cars with a file in either variant, by upper-case stem.
    fn installed_cars(&self) -> Result<Vec<String>, DataError> {
        let mut cars = Vec::new();
        for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
            cars.extend(self.stems(CAR_DIR, &suffix(CAR_EXTENSION, variant))?);
        }
        Ok(cars)
    }

    /// A car's saved setups, by the car's file name; five empty slots without a file.
    pub fn load_setup_slots(&self, car: &str) -> Result<SetupSlots, DataError> {
        let path = setups_path(car);
        match self.saves().read(&path) {
            Ok(data) => Ok(SetupSlots::parse(&data)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(SetupSlots::default()),
            Err(source) => Err(DataError::Io { path, source }),
        }
    }

    /// The players' controls file, `controls.toml`, as text; `None` without it.
    pub fn load_controls(&self) -> Result<Option<String>, DataError> {
        self.load_text(CONTROLS)
    }

    /// Saves the players' controls file.
    pub fn save_controls(&self, text: &str) -> Result<(), DataError> {
        self.save_text(CONTROLS, text)
    }

    /// The options file, `settings.toml`, as text; `None` without it.
    pub fn load_settings(&self) -> Result<Option<String>, DataError> {
        self.load_text(SETTINGS_FILE)
    }

    /// Saves the options file.
    pub fn save_settings(&self, text: &str) -> Result<(), DataError> {
        self.save_text(SETTINGS_FILE, text)
    }

    /// A file's place in the save folder; `None` without one.
    #[must_use]
    pub fn save_path(&self, file: &str) -> Option<std::path::PathBuf> {
        self.saves.as_ref().map(|saves| saves.root().join(file))
    }

    /// A text file of the save folder; `None` without it.
    fn load_text(&self, file: &str) -> Result<Option<String>, DataError> {
        match self.saves().read(file) {
            Ok(data) => Ok(Some(String::from_utf8_lossy(&data).into_owned())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(DataError::Io {
                path: file.to_owned(),
                source,
            }),
        }
    }

    fn save_text(&self, file: &str, text: &str) -> Result<(), DataError> {
        self.saves()
            .write(file, text.as_bytes())
            .map_err(|source| DataError::Io {
                path: file.to_owned(),
                source,
            })
    }

    /// A saved championship by its file name, `POD0.NS`; `None` without the file.
    pub fn load_championship(&self, file: &str) -> Result<Option<ChampionshipSave>, DataError> {
        let path = format!("{CHAMPIONSHIP_DIR}/{file}");
        let data = match self.saves().read(&path) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(DataError::Io { path, source }),
        };
        ChampionshipSave::parse(&data)
            .map(Some)
            .map_err(|source| DataError::Format { path, source })
    }

    /// Saves a championship.
    pub fn save_championship(&self, file: &str, save: &ChampionshipSave) -> Result<(), DataError> {
        let path = format!("{CHAMPIONSHIP_DIR}/{file}");
        self.saves()
            .write(&path, &save.to_bytes())
            .map_err(|source| DataError::Io { path, source })
    }

    /// Saves a car's setups.
    pub fn save_setup_slots(&self, car: &str, slots: &SetupSlots) -> Result<(), DataError> {
        let path = setups_path(car);
        self.saves()
            .write(&path, &slots.to_bytes())
            .map_err(|source| DataError::Io { path, source })
    }

    /// The pictures of a menu screen, by menu id; `None` if the menu has none.
    pub fn load_menu_screen(
        &self,
        language: Language,
        menu: i32,
    ) -> Result<Option<Vec<Picture>>, DataError> {
        let language = self.available_language(language);
        let screen = |file: &str| {
            self.pictures(&format!(
                "{PICTURE_DIR}/{}/{file}.{PICTURE_EXTENSION}",
                language.folder()
            ))
        };
        match self.edition {
            Edition::Retail => screen(&menu.to_string()),
            Edition::Oem => {
                let mut screens = Vec::new();
                for file in oem::screen_files(menu) {
                    screens.extend(screen(file)?);
                }
                Ok(merge(screens))
            }
        }
    }

    /// The preview pictures of a track or car, by file stem; `None` if it has none.
    pub fn load_preview(&self, name: &str) -> Result<Option<Vec<Picture>>, DataError> {
        let name = match self.edition {
            Edition::Retail => name,
            Edition::Oem => oem::preview_file(name),
        };
        self.pictures(&format!("{PICTURE_DIR}/{name}.{PICTURE_EXTENSION}"))
    }

    fn pictures(&self, path: &str) -> Result<Option<Vec<Picture>>, DataError> {
        let data = match self.source.read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(DataError::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        open_pod_formats::picture::parse(&data, self.edition)
            .map(Some)
            .map_err(|source| DataError::Format {
                path: path.to_owned(),
                source,
            })
    }

    fn parse<T>(
        &self,
        path: &str,
        parse: impl FnOnce(&[u8]) -> open_pod_formats::Result<T>,
    ) -> Result<T, DataError> {
        let data = self.read(path)?;
        parse(&data).map_err(|source| DataError::Format {
            path: path.to_owned(),
            source,
        })
    }

    /// Loads a still, such as `PLAK3DFX.BBM`.
    pub fn load_still(&self, name: &str) -> Result<Still, DataError> {
        self.parse(
            &format!("{VIDEO_DIR}/{name}"),
            open_pod_formats::still::parse_still,
        )
    }

    /// Loads the credits' pages.
    pub fn load_credit_pages(&self) -> Result<Vec<CreditPage>, DataError> {
        self.parse(
            &format!("{VIDEO_DIR}/{CREDIT_PAGES}"),
            open_pod_formats::still::parse_credit_pages,
        )
    }

    /// `wanted` if its texts are in the data, else English, else any present (a GOG edition
    /// has only its own). The per-language loads and the settings take it.
    #[must_use]
    pub fn available_language(&self, wanted: Language) -> Language {
        let present = |language: &Language| {
            self.source
                .list(&format!("{DICTIONARY_DIR}/{}", language.folder()))
                .is_ok()
        };
        std::iter::once(wanted)
            .chain(Language::ALL)
            .find(present)
            .unwrap_or(wanted)
    }

    /// Loads a dictionary of a language, such as `DIC_GAM`.
    pub fn load_dictionary(&self, language: Language, name: &str) -> Result<Dictionary, DataError> {
        let language = self.available_language(language);
        let path = format!("{DICTIONARY_DIR}/{}/{name}.BMD", language.folder());
        let data = self.read(&path)?;
        Dictionary::from_file_bytes(&data).map_err(|source| DataError::Format { path, source })
    }

    /// Loads a track's records: as saved, else as shipped; `None` if there are neither.
    pub fn load_records(
        &self,
        track: &str,
        table: RecordTable,
    ) -> Result<Option<Records>, DataError> {
        let path = records_path(track, table, self.edition);
        let data = match self.saves().read(&path) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match self.source.read(&path) {
                    Ok(data) => data,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                    Err(source) => return Err(DataError::Io { path, source }),
                }
            }
            Err(source) => return Err(DataError::Io { path, source }),
        };
        Records::from_file_bytes(&data)
            .map(Some)
            .map_err(|source| DataError::Format { path, source })
    }

    /// Saves a track's records to the save folder.
    pub fn save_records(
        &self,
        track: &str,
        table: RecordTable,
        records: &Records,
    ) -> Result<(), DataError> {
        let path = records_path(track, table, self.edition);
        self.saves()
            .write(&path, &records.to_file_bytes())
            .map_err(|source| DataError::Io { path, source })
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, DataError> {
        self.source.read(path).map_err(|source| DataError::Io {
            path: path.to_owned(),
            source,
        })
    }
}

/// Picture files laid over each other: a later picture replaces an earlier one of its id.
/// `None` if there are no files.
fn merge(screens: Vec<Vec<Picture>>) -> Option<Vec<Picture>> {
    let mut screens = screens.into_iter();
    let mut merged = screens.next()?;
    for screen in screens {
        merged.retain(|picture| screen.iter().all(|over| over.id != picture.id));
        merged.extend(screen);
    }
    Some(merged)
}

impl GameData<DirSource> {
    /// A film's file, such as `INTROPOD.AVI`: the decoder reads it itself.
    pub fn film_path(&self, name: &str) -> Result<PathBuf, DataError> {
        let path = format!("{VIDEO_DIR}/{name}");
        self.source
            .resolve(&path)
            .map_err(|source| DataError::Io { path, source })
    }

    /// The race music, if the game folder (the one holding `DATA`) has it, in any case.
    #[must_use]
    pub fn music_path(&self) -> Option<PathBuf> {
        let folder = DirSource::new(self.source.root().parent()?);
        MUSIC_FILES
            .iter()
            .find_map(|name| folder.resolve(name).ok())
    }
}

/// A track's records: `RECORDS/BELTANE.BRT`, in `DATA` as shipped and in the save folder.
fn records_path(track: &str, table: RecordTable, edition: Edition) -> String {
    format!("{RECORDS_DIR}/{track}.{}", table.extension(edition))
}

/// The setups' file: the car's file name in lower case, as the car list stores it.
fn setups_path(car: &str) -> String {
    format!(
        "{PARAMS_DIR}/{}.{SETUPS_EXTENSION}",
        car.to_ascii_lowercase()
    )
}

/// FNV-1a, 64 bits: the same on every platform and build, unlike `std`'s hashers.
struct Fnv(u64);

impl Fnv {
    const OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;

    const fn new() -> Self {
        Self(Self::OFFSET)
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(Self::PRIME);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_names_its_language() {
        assert_eq!(Language::from_locale("fr-FR"), Some(Language::French));
        assert_eq!(Language::from_locale("de_AT.UTF-8"), Some(Language::German));
        assert_eq!(Language::from_locale("IT"), Some(Language::Italian));
        assert_eq!(Language::from_locale("ja-JP"), None);
        assert_eq!(Language::from_locale("C"), None);
    }

    /// An OEM track list: CANYON, 4 laps, then zero records up to 32.
    fn oem_track_list() -> Vec<u8> {
        const XOR: u8 = 0x50;
        const RECORD: usize = 0x80;
        let mut plain = [0; RECORD];
        plain[0x14..0x1A].copy_from_slice(b"Canyon");
        plain[0x70] = 1;
        plain[0x78] = 4;
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend(plain.map(|b| b ^ XOR));
        bytes.extend([XOR; RECORD * 31]);
        bytes
    }

    /// An OEM picture file: 1×1 pictures of the given ids and colours.
    fn oem_pictures(pictures: &[(u16, u16)]) -> Vec<u8> {
        let count = i32::try_from(pictures.len()).unwrap();
        let mut w = open_pod_pbdf::Writer::new();
        w.i32(count).i32(count * 2);
        for (k, &(id, _)) in (0..).zip(pictures) {
            w.u16(1).u16(1).u16(id).u16(0).i32(k * 2);
        }
        for &(_, color) in pictures {
            w.u16(color);
        }
        w.into_bytes()
    }

    #[test]
    fn an_oem_screen_lays_its_bloc_and_background_over_the_menus() {
        const RED: u16 = 0x7C00;
        const GREEN: u16 = 0x03E0;
        const BLUE: u16 = 0x001F;
        let mut source = crate::MemorySource::new();
        source.insert(TRACK_LIST, oem_track_list());
        let screen = |name: &str| format!("{PICTURE_DIR}/ENGLISH/{name}.{PICTURE_EXTENSION}");
        source.insert(&screen("MENUS"), oem_pictures(&[(0, RED), (5, RED)]));
        source.insert(&screen("OPTIO"), oem_pictures(&[(5, GREEN)]));
        source.insert(&screen("FMTMCK"), oem_pictures(&[(7, BLUE)]));
        source.insert(
            &format!("{PICTURE_DIR}/PRGS.{PICTURE_EXTENSION}"),
            oem_pictures(&[(0, BLUE)]),
        );
        let data = GameData::new(source);

        let colors = |menu| {
            let pictures = data
                .load_menu_screen(Language::English, menu)
                .unwrap()
                .unwrap();
            let mut colors: Vec<_> = pictures.iter().map(|p| (p.id, p.pixels[0])).collect();
            colors.sort_unstable();
            colors
        };
        let [red, green, blue] = [[255, 0, 0], [0, 255, 0], [0, 0, 255]];
        // The options screen: its own picture 5 wins.
        assert_eq!(colors(10), [(0, red), (5, green)]);
        // Time Attack's choice: the menus with its background.
        assert_eq!(colors(18), [(0, red), (5, red), (7, blue)]);

        let loading = data.load_preview("62").unwrap().unwrap();
        assert_eq!(loading[0].pixels[0], blue);
    }

    #[test]
    fn the_track_list_tells_the_edition() {
        let mut source = crate::MemorySource::new();
        source.insert(TRACK_LIST, oem_track_list());
        let data = GameData::new(source);

        assert_eq!(data.edition(), Edition::Oem);
        let tracks = data.track_list().unwrap();
        assert_eq!((tracks[0].file.as_str(), tracks[0].laps), ("CANYON", 4));

        let retail = GameData::new(crate::MemorySource::new());
        assert_eq!(retail.edition(), Edition::Retail);
    }

    fn network_data() -> crate::MemorySource {
        let mut source = crate::MemorySource::new();
        for (path, byte) in [
            ("BINARY/CIRCUITS/BELTANE.BL3", 1),
            ("BINARY/CIRCUITS/BELTANE.BL4", 2),
            ("BINARY/VOITURES/ALIEN.BV4", 3),
        ] {
            source.insert(path, vec![byte; 4]);
        }
        source
    }

    /// The digest covers the 3dfx files' bytes; the software files' do not count.
    #[test]
    fn the_network_digest_reads_the_3dfx_files() {
        let digest = |source| GameData::new(source).network_digest().unwrap();
        let first = digest(network_data());
        assert_eq!(first, digest(network_data()));

        let mut software = network_data();
        software.insert("BINARY/CIRCUITS/BELTANE.BL3", vec![9; 4]);
        assert_eq!(first, digest(software));

        let mut changed = network_data();
        changed.insert("BINARY/VOITURES/ALIEN.BV4", vec![3, 3, 3, 4]);
        assert_ne!(first, digest(changed));
    }

    /// A car with only its software file: no network digest.
    #[test]
    fn the_network_digest_needs_every_3dfx_file() {
        let mut source = network_data();
        source.insert("BINARY/VOITURES/BOLT.BV3", vec![5; 4]);
        let error = GameData::new(source).network_digest().unwrap_err();
        assert!(
            matches!(&error, DataError::Io { path, source }
                if path.ends_with("BOLT.BV4") && source.kind() == io::ErrorKind::NotFound),
            "{error}"
        );
    }

    /// The wave file before the MP3, whatever their case; nothing without either.
    #[test]
    fn the_music_is_found_beside_data() {
        let folder = std::env::temp_dir().join(format!("pod-music-{}", std::process::id()));
        let data_dir = folder.join("DATA");
        std::fs::create_dir_all(&data_dir).unwrap();
        let data = GameData::new(DirSource::new(&data_dir));
        assert_eq!(data.music_path(), None);

        // Windows gives the name as asked, other systems as stored: compare without case.
        let found = || {
            data.music_path()
                .map(|path| path.to_string_lossy().to_lowercase())
        };
        let expected = |name: &str| Some(folder.join(name).to_string_lossy().to_lowercase());
        std::fs::write(folder.join("track02.MP3"), []).unwrap();
        assert_eq!(found(), expected("track02.MP3"));
        std::fs::write(folder.join("Track02.wav"), []).unwrap();
        assert_eq!(found(), expected("Track02.wav"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The controls file is the save folder's; nothing without it; saved there.
    #[test]
    fn controls_come_from_the_save_folder() {
        let root = std::env::temp_dir().join(format!("pod-controls-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let data = GameData::new(crate::MemorySource::new()).with_saves(DirSource::new(&root));
        assert_eq!(data.load_controls().unwrap(), None);
        std::fs::write(root.join(CONTROLS), "[player1]\n").unwrap();
        assert_eq!(
            data.load_controls().unwrap().as_deref(),
            Some("[player1]\n")
        );
        data.save_controls("[player2]\n").unwrap();
        assert_eq!(
            data.load_controls().unwrap().as_deref(),
            Some("[player2]\n")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The options file is the save folder's, as the controls'.
    #[test]
    fn settings_come_from_the_save_folder() {
        let root = std::env::temp_dir().join(format!("pod-settings-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let data = GameData::new(crate::MemorySource::new()).with_saves(DirSource::new(&root));
        assert_eq!(data.load_settings().unwrap(), None);
        data.save_settings("opponents = 3\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(SETTINGS_FILE)).unwrap(),
            "opponents = 3\n"
        );
        assert_eq!(
            data.load_settings().unwrap().as_deref(),
            Some("opponents = 3\n")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The car lists are read as shipped until the car-swap screen saves them.
    #[test]
    fn saved_car_lists_take_over_from_the_shipped() {
        let root = std::env::temp_dir().join(format!("pod-car-lists-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let gamma = CarListEntry::new("GAMMA", "gamma");
        let jaero = CarListEntry::new("Jaero", "jaero");
        let list = |cars: &[&CarListEntry]| {
            let cars: Vec<CarListEntry> = cars.iter().map(|&car| car.clone()).collect();
            open_pod_formats::car_list::to_bytes(&cars)
        };
        let mut source = crate::MemorySource::new();
        source.insert(RACE_CARS, list(&[&gamma]));
        source.insert(BONUS_CARS, list(&[&jaero]));
        source.insert(FACTORY_CARS, list(&[&gamma]));
        source.insert("BINARY/VOITURES/GAMMA.BV4", Vec::new());
        source.insert("BINARY/VOITURES/JAERO.BV3", Vec::new());
        let data = GameData::new(source).with_saves(DirSource::new(&root));
        assert_eq!(data.race_car_list().unwrap(), std::slice::from_ref(&gamma));

        data.save_car_lists(std::slice::from_ref(&jaero), std::slice::from_ref(&gamma))
            .unwrap();

        assert_eq!(data.race_car_list().unwrap(), [jaero]);
        assert_eq!(data.bonus_car_list().unwrap(), std::slice::from_ref(&gamma));
        assert_eq!(data.factory_car_list().unwrap(), [gamma]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A save from another edition, naming cars this data lacks (Gold's bonus cars in the first
    /// release): the shipped lists apply.
    #[test]
    fn saved_car_lists_with_missing_cars_give_way_to_the_shipped() {
        let root = std::env::temp_dir().join(format!("pod-car-lists-gold-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let gamma = CarListEntry::new("GAMMA", "gamma");
        let shane = CarListEntry::new("Shane", "Shane");
        let mut source = crate::MemorySource::new();
        source.insert(
            RACE_CARS,
            open_pod_formats::car_list::to_bytes(std::slice::from_ref(&gamma)),
        );
        source.insert(BONUS_CARS, open_pod_formats::car_list::to_bytes(&[]));
        source.insert("BINARY/VOITURES/GAMMA.BV4", Vec::new());
        let data = GameData::new(source).with_saves(DirSource::new(&root));
        data.save_car_lists(std::slice::from_ref(&shane), std::slice::from_ref(&shane))
            .unwrap();

        assert_eq!(data.race_car_list().unwrap(), [gamma]);
        assert_eq!(data.bonus_car_list().unwrap(), []);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// OEM keeps Time Attack's records in `.BR1` and one race table for every difficulty in
    /// `.BR2`.
    #[test]
    fn oem_records_have_two_tables() {
        let second = open_pod_math::Fixed::from_int;
        let table = |name: &str| {
            let mut records = Records::default();
            records.insert_lap(name, second(60), &[second(30), second(30)]);
            records
        };
        let mut source = crate::MemorySource::new();
        source.insert(TRACK_LIST, oem_track_list());
        source.insert("RECORDS/CANYON.BR1", table("Attack").to_file_bytes());
        source.insert("RECORDS/CANYON.BR2", table("Race").to_file_bytes());
        let data = GameData::new(source);

        let holder = |table| {
            let records = data.load_records("CANYON", table).unwrap().unwrap();
            records.laps[0].name.clone()
        };
        assert_eq!(holder(RecordTable::TimeAttack), "Attack");
        for table in [RecordTable::Easy, RecordTable::Normal, RecordTable::Hard] {
            assert_eq!(holder(table), "Race");
        }
    }

    /// Records are read as shipped until the game saves them; then as saved.
    #[test]
    fn saved_records_take_over_from_the_shipped() {
        let root = std::env::temp_dir().join(format!("pod-records-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let second = open_pod_math::Fixed::from_int;
        let mut shipped = Records::default();
        shipped.insert_lap("Jos", second(60), &[second(30), second(30)]);
        let mut source = crate::MemorySource::new();
        source.insert("RECORDS/BELTANE.BRT", shipped.to_file_bytes());
        let data = GameData::new(source).with_saves(DirSource::new(&root));

        let mut records = data
            .load_records("BELTANE", RecordTable::TimeAttack)
            .unwrap()
            .unwrap();
        assert_eq!(records, shipped);
        records.insert_lap("Player 1", second(59), &[second(29), second(30)]);
        data.save_records("BELTANE", RecordTable::TimeAttack, &records)
            .unwrap();
        let saved = data
            .load_records("BELTANE", RecordTable::TimeAttack)
            .unwrap()
            .unwrap();
        assert_eq!(saved, records);
        assert_eq!(saved.laps[0].name, "Player 1");
        assert!(
            data.load_records("BELTANE", RecordTable::Hard)
                .unwrap()
                .is_none()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    use crate::MemorySource;

    fn data() -> GameData<MemorySource> {
        let mut src = MemorySource::new();
        src.insert("BINARY/VOITURES/ZED.BV3", vec![]);
        src.insert("BINARY/VOITURES/ALIEN.BV3", vec![1, 2, 3]);
        src.insert("BINARY/VOITURES/ALIEN.BV4", vec![]);
        src.insert("BINARY/VOITURES/CHROME.CH3", vec![]);
        src.insert("BINARY/CIRCUITS/MINE.BL3", vec![]);
        src.insert("BINARY/CIRCUITS/BANK.BL3", vec![]);
        src.insert("BINARY/CIRCUITS/BANK.BL4", vec![]);
        GameData::new(src)
    }

    #[test]
    fn lists_cars_of_one_variant_sorted() {
        let cars = data().cars(AssetVariant::Software).unwrap();
        let ids: Vec<_> = cars.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["ALIEN", "ZED"]);
        assert_eq!(cars[0].path(), "BINARY/VOITURES/ALIEN.BV3");
        assert_eq!(data().cars(AssetVariant::Voodoo).unwrap().len(), 1);
    }

    #[test]
    fn lists_tracks_of_one_variant_sorted() {
        let tracks = data().tracks(AssetVariant::Software).unwrap();
        let ids: Vec<_> = tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["BANK", "MINE"]);
        assert_eq!(tracks[0].path(), "BINARY/CIRCUITS/BANK.BL3");
        let err = data().load_track(&tracks[0]).unwrap_err();
        assert!(matches!(err, DataError::Format { ref path, .. } if path.ends_with("BANK.BL3")));
    }

    #[test]
    fn a_missing_language_falls_back_to_one_present() {
        let mut src = MemorySource::new();
        src.insert("BINARY/DICOS/FRENCH/DIC_MNU.BMD", vec![]);
        let only_french = GameData::new(src.clone());
        assert_eq!(
            only_french.available_language(Language::German),
            Language::French
        );

        src.insert("BINARY/DICOS/ENGLISH/DIC_MNU.BMD", vec![]);
        let gd = GameData::new(src);
        assert_eq!(gd.available_language(Language::German), Language::English);
        assert_eq!(gd.available_language(Language::French), Language::French);
    }

    #[test]
    fn a_missing_language_loads_the_fallback() {
        let mut src = MemorySource::new();
        src.insert("BINARY/DICOS/ENGLISH/DIC_MNU.BMD", vec![]);
        let err = GameData::new(src)
            .load_dictionary(Language::German, "DIC_MNU")
            .unwrap_err();
        assert!(matches!(err, DataError::Format { ref path, .. } if path.contains("ENGLISH")));
    }

    #[test]
    fn missing_records_are_none() {
        let records = data().load_records("BELTANE", RecordTable::Normal).unwrap();
        assert!(records.is_none());
    }

    #[test]
    fn load_errors_carry_the_path() {
        let gd = data();
        let entry = CarEntry {
            id: "ALIEN".into(),
            variant: AssetVariant::Software,
        };
        let err = gd.load_car(&entry).unwrap_err();
        assert!(matches!(err, DataError::Format { ref path, .. } if path.ends_with("ALIEN.BV3")));
        let missing = CarEntry {
            id: "NOPE".into(),
            variant: AssetVariant::Software,
        };
        assert!(matches!(gd.load_car(&missing), Err(DataError::Io { .. })));
    }
}
