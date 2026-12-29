// SPDX-License-Identifier: GPL-3.0-or-later
//! The options as a TOML file, `settings.toml` in the save folder: what the original writes to
//! `Ubi.ini`'s `[POD2_0]`, which sits beside the program.
//!
//! ```toml
//! data = "/games/POD/DATA"  # chosen when it wasn't found
//! language = "english"
//! track = "BELTANE"
//! camera = "chase_far"
//! split = "horizontal"
//! camera_split1 = "split_near"
//! camera_split2 = "split_near"
//! difficulty = "normal"
//! damage = "local"
//! opponents = 7
//! intro = "shown"
//! rumble = "on"            # gamepads in the race; or "off"
//! player1_name = "Player 1"
//! player2_name = "Player 2"
//! mirrors = ["easy"]       # the difficulties whose mirrored tracks are open
//! lan_port = 1616          # LAN sessions; a host takes the next
//! championship_saves = "every_fourth_race"  # or "every_race"
//!
//! [sound]
//! music_volume = 100
//! effects_volume = 100
//! stereo = "reversed"
//! dolby = "off"
//!
//! [graphics]
//! window = "windowed"
//! resolution = "1280x800"
//! vsync = "on"
//! frame_rate = 60          # 120, 240; 0 for no limit
//! style = "optimized"
//! cars = "portrait"
//! antialiasing = "msaa4"   # or "off"; from the next start
//! ```
//!
//! A value left out keeps the one the file is read over.

use std::path::PathBuf;

use open_pod_data::Language;
use open_pod_options::{CameraMode, DamageMode, Difficulty};
use serde::{Deserialize, Serialize};

use crate::choice::{
    ChampionshipSaves, Dolby, Intro, MAX_VOLUME, MirrorUnlocks, Rumble, Settings, SoundSettings,
    Stereo,
};
use crate::graphics_settings::{
    Antialiasing, CarView, FrameRate, GraphicsSettings, Resolution, Style, VSync, WindowMode,
};

use crate::multi_player::LAN_PORTS;
use open_pod_frame::Split;

/// The most computer drivers (`NbConc`).
const MAX_OPPONENTS: u8 = 7;

/// The file could not be read as settings.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct SettingsError(#[from] toml::de::Error);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    data: Option<String>,
    language: Option<LanguageFile>,
    track: Option<String>,
    car: Option<String>,
    camera: Option<CameraFile>,
    split: Option<SplitFile>,
    camera_split1: Option<CameraFile>,
    camera_split2: Option<CameraFile>,
    difficulty: Option<DifficultyFile>,
    damage: Option<DamageFile>,
    opponents: Option<u8>,
    intro: Option<IntroFile>,
    rumble: Option<RumbleFile>,
    player1_name: Option<String>,
    player2_name: Option<String>,
    mirrors: Option<Vec<DifficultyFile>>,
    lan_port: Option<u16>,
    championship_saves: Option<ChampionshipSavesFile>,
    sound: Option<SoundFile>,
    graphics: Option<GraphicsFile>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphicsFile {
    window: Option<WindowFile>,
    /// `<width>x<height>`.
    resolution: Option<String>,
    vsync: Option<VSyncFile>,
    frame_rate: Option<u32>,
    style: Option<StyleFile>,
    cars: Option<CarViewFile>,
    antialiasing: Option<AntialiasingFile>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WindowFile {
    Windowed,
    Borderless,
    Exclusive,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum VSyncFile {
    On,
    Off,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StyleFile {
    Software,
    Voodoo,
    Optimized,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CarViewFile {
    Portrait,
    Model,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AntialiasingFile {
    Off,
    Msaa4,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SoundFile {
    music_volume: Option<u8>,
    effects_volume: Option<u8>,
    stereo: Option<StereoFile>,
    dolby: Option<DolbyFile>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LanguageFile {
    English,
    French,
    German,
    Spanish,
    Italian,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CameraFile {
    ChaseFar,
    Bonnet,
    ChaseNear,
    SplitNear,
    SplitFar,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SplitFile {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DifficultyFile {
    Easy,
    Normal,
    Hard,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DamageFile {
    Off,
    Global,
    Local,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IntroFile {
    Shown,
    Skipped,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RumbleFile {
    On,
    Off,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StereoFile {
    Normal,
    Reversed,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DolbyFile {
    Off,
    On,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChampionshipSavesFile {
    EveryFourthRace,
    EveryRace,
}

/// Only the data folder, read before the game data is: the rest may not parse yet.
#[derive(Deserialize)]
struct DataOnly {
    data: Option<String>,
}

/// Only the antialiasing, read before the window opens.
#[derive(Deserialize)]
struct AntialiasingOnly {
    graphics: Option<AntialiasingGraphics>,
}

#[derive(Deserialize)]
struct AntialiasingGraphics {
    antialiasing: Option<AntialiasingFile>,
}

/// The `DATA` folder a settings file keeps; `None` without one, or if the file is broken.
pub fn data_dir_in_settings(text: &str) -> Option<PathBuf> {
    toml::from_str::<DataOnly>(text)
        .ok()?
        .data
        .map(PathBuf::from)
}

/// The antialiasing a settings file keeps; the default without one, or if the file is broken.
#[must_use]
pub fn antialiasing_in_settings(text: &str) -> Antialiasing {
    toml::from_str::<AntialiasingOnly>(text)
        .ok()
        .and_then(|file| file.graphics?.antialiasing)
        .map(Antialiasing::from)
        .unwrap_or_default()
}

impl Settings {
    /// The settings with the file's values over them; out-of-range numbers are clamped and the
    /// damage fitted to the difficulty, as the options menu would leave them.
    pub fn with_toml(mut self, text: &str) -> Result<Self, SettingsError> {
        let file: File = toml::from_str(text)?;

        if let Some(data) = file.data {
            self.data = Some(data.into());
        }

        if let Some(language) = file.language {
            self.language = language.into();
        }
        if file.track.is_some() {
            self.track = file.track;
        }
        if file.car.is_some() {
            self.car = file.car;
        }
        if let Some(camera) = file.camera {
            self.camera = camera.into();
        }
        if let Some(split) = file.split {
            self.split = split.into();
        }
        let [split1, split2] = &mut self.split_cameras;
        if let Some(camera) = file.camera_split1 {
            *split1 = camera.into();
        }
        if let Some(camera) = file.camera_split2 {
            *split2 = camera.into();
        }
        if let Some(difficulty) = file.difficulty {
            self.difficulty = difficulty.into();
        }
        if let Some(damage) = file.damage {
            self.damage = damage.into();
        }
        self.damage = self.damage.for_difficulty(self.difficulty);
        if let Some(opponents) = file.opponents {
            self.opponents = opponents.min(MAX_OPPONENTS);
        }
        if let Some(intro) = file.intro {
            self.intro = intro.into();
        }
        if let Some(rumble) = file.rumble {
            self.rumble = rumble.into();
        }
        let [player1, player2] = &mut self.players;
        if let Some(name) = file.player1_name {
            *player1 = name;
        }
        if let Some(name) = file.player2_name {
            *player2 = name;
        }
        if let Some(mirrors) = file.mirrors {
            self.mirrors = mirrors
                .into_iter()
                .fold(MirrorUnlocks::NONE, |open, d| open.with(d.into()));
        }
        if let Some(port) = file.lan_port.filter(|port| LAN_PORTS.contains(port)) {
            self.lan_port = port;
        }
        if let Some(saves) = file.championship_saves {
            self.championship_saves = saves.into();
        }
        if let Some(sound) = file.sound {
            self.sound = self.sound.with_file(sound);
        }
        if let Some(graphics) = file.graphics {
            self.graphics = self.graphics.with_file(&graphics);
        }
        Ok(self)
    }

    /// The file: every value; a data folder whose path is not UTF-8 is left out.
    #[must_use]
    pub fn to_toml(&self) -> String {
        let [player1, player2] = &self.players;
        let file = File {
            data: self
                .data
                .as_deref()
                .and_then(|path| path.to_str())
                .map(str::to_owned),
            language: Some(self.language.into()),
            track: self.track.clone(),
            car: self.car.clone(),
            camera: Some(self.camera.into()),
            split: Some(self.split.into()),
            camera_split1: Some(self.split_cameras[0].into()),
            camera_split2: Some(self.split_cameras[1].into()),
            difficulty: Some(self.difficulty.into()),
            damage: Some(self.damage.into()),
            opponents: Some(self.opponents),
            intro: Some(self.intro.into()),
            rumble: Some(self.rumble.into()),
            player1_name: Some(player1.clone()),
            player2_name: Some(player2.clone()),
            mirrors: Some(self.mirrors.difficulties().map(Into::into).collect()),
            lan_port: Some(self.lan_port),
            championship_saves: Some(self.championship_saves.into()),
            sound: Some(SoundFile {
                music_volume: Some(self.sound.music_volume),
                effects_volume: Some(self.sound.effects_volume),
                stereo: Some(self.sound.stereo.into()),
                dolby: Some(self.sound.dolby.into()),
            }),
            graphics: Some(self.graphics.to_file()),
        };
        toml::to_string(&file).expect("settings serialise")
    }
}

impl SoundSettings {
    fn with_file(mut self, file: SoundFile) -> Self {
        if let Some(volume) = file.music_volume {
            self.music_volume = volume.min(MAX_VOLUME);
        }
        if let Some(volume) = file.effects_volume {
            self.effects_volume = volume.min(MAX_VOLUME);
        }
        if let Some(stereo) = file.stereo {
            self.stereo = stereo.into();
        }
        if let Some(dolby) = file.dolby {
            self.dolby = dolby.into();
        }
        self
    }
}

impl GraphicsSettings {
    fn with_file(mut self, file: &GraphicsFile) -> Self {
        if let Some(window) = file.window {
            self.window = window.into();
        }
        if let Some(resolution) = file.resolution.as_deref().and_then(parse_resolution) {
            self.resolution = resolution;
        }
        if let Some(vsync) = file.vsync {
            self.vsync = vsync.into();
        }
        if let Some(rate) = file.frame_rate.and_then(FrameRate::from_hz) {
            self.frame_rate = rate;
        }
        if let Some(style) = file.style {
            self.style = style.into();
        }
        if let Some(cars) = file.cars {
            self.cars = cars.into();
        }
        if let Some(antialiasing) = file.antialiasing {
            self.antialiasing = antialiasing.into();
        }
        self
    }

    fn to_file(self) -> GraphicsFile {
        let Resolution { width, height } = self.resolution;
        GraphicsFile {
            window: Some(self.window.into()),
            resolution: Some(format!("{width}x{height}")),
            vsync: Some(self.vsync.into()),
            frame_rate: Some(self.frame_rate.hz()),
            style: Some(self.style.into()),
            cars: Some(self.cars.into()),
            antialiasing: Some(self.antialiasing.into()),
        }
    }
}

/// `1280x800`.
fn parse_resolution(text: &str) -> Option<Resolution> {
    let (width, height) = text.split_once('x')?;
    Some(Resolution::new(width.parse().ok()?, height.parse().ok()?))
}

/// Both ways between a file enum and the game's.
macro_rules! file_enum {
    ($file:ident, $game:ty, $($variant:ident),+) => {
        impl From<$file> for $game {
            fn from(value: $file) -> Self {
                match value {
                    $($file::$variant => Self::$variant,)+
                }
            }
        }

        impl From<$game> for $file {
            fn from(value: $game) -> Self {
                match value {
                    $(<$game>::$variant => Self::$variant,)+
                }
            }
        }
    };
}

file_enum!(
    LanguageFile,
    Language,
    English,
    French,
    German,
    Spanish,
    Italian
);
file_enum!(
    CameraFile, CameraMode, ChaseFar, Bonnet, ChaseNear, SplitNear, SplitFar
);
file_enum!(SplitFile, Split, Horizontal, Vertical);
file_enum!(DifficultyFile, Difficulty, Easy, Normal, Hard);
file_enum!(DamageFile, DamageMode, Off, Global, Local);
file_enum!(IntroFile, Intro, Shown, Skipped);
file_enum!(RumbleFile, Rumble, On, Off);
file_enum!(
    ChampionshipSavesFile,
    ChampionshipSaves,
    EveryFourthRace,
    EveryRace
);
file_enum!(StereoFile, Stereo, Normal, Reversed);
file_enum!(DolbyFile, Dolby, Off, On);
file_enum!(WindowFile, WindowMode, Windowed, Borderless, Exclusive);
file_enum!(VSyncFile, VSync, On, Off);
file_enum!(StyleFile, Style, Software, Voodoo, Optimized);
file_enum!(CarViewFile, CarView, Portrait, Model);
file_enum!(AntialiasingFile, Antialiasing, Off, Msaa4);

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Settings {
        Settings {
            difficulty: Difficulty::Normal,
            damage: DamageMode::Local,
            opponents: 7,
            players: ["Player 1".to_owned(), "Player 2".to_owned()],
            sound: SoundSettings::default(),
            intro: Intro::Shown,
            rumble: Rumble::On,
            language: Language::English,
            track: None,
            car: None,
            camera: CameraMode::ChaseFar,
            split: Split::Horizontal,
            split_cameras: [CameraMode::SplitNear; 2],
            graphics: GraphicsSettings::default(),
            mirrors: MirrorUnlocks::NONE,
            lan_port: 1616,
            championship_saves: ChampionshipSaves::EveryFourthRace,
            data: None,
        }
    }

    #[test]
    fn round_trip() {
        let settings = Settings {
            difficulty: Difficulty::Easy,
            damage: DamageMode::Off,
            opponents: 3,
            players: ["Ana".to_owned(), "Bo".to_owned()],
            sound: SoundSettings {
                music_volume: 40,
                effects_volume: 60,
                stereo: Stereo::Normal,
                dolby: Dolby::On,
                ..SoundSettings::default()
            },
            intro: Intro::Skipped,
            rumble: Rumble::Off,
            language: Language::Spanish,
            track: Some("ZED".to_owned()),
            car: Some("ARC".to_owned()),
            camera: CameraMode::Bonnet,
            split: Split::Vertical,
            split_cameras: [CameraMode::Bonnet, CameraMode::SplitFar],
            graphics: GraphicsSettings {
                window: WindowMode::Exclusive,
                resolution: Resolution::new(1920, 1080),
                vsync: VSync::Off,
                frame_rate: FrameRate::Unlimited,
                style: Style::Software,
                cars: CarView::Model,
                antialiasing: Antialiasing::Off,
            },
            mirrors: MirrorUnlocks::NONE
                .with(Difficulty::Easy)
                .with(Difficulty::Hard),
            lan_port: 2000,
            championship_saves: ChampionshipSaves::EveryRace,
            data: Some(PathBuf::from("/games/POD/DATA")),
        };

        let read = defaults().with_toml(&settings.to_toml()).unwrap();

        assert_eq!(read, settings);
    }

    /// The data folder is read on its own, before the rest can be; a broken file keeps none.
    #[test]
    fn the_data_folder_is_read_alone() {
        let mut settings = defaults();
        settings.data = Some(PathBuf::from("/games/POD/DATA"));
        assert_eq!(data_dir_in_settings(&settings.to_toml()), settings.data);

        assert_eq!(data_dir_in_settings(&defaults().to_toml()), None);
        assert_eq!(data_dir_in_settings("data = 3"), None);
    }

    /// MSAA 4× unless the file says otherwise, as for files from before the option.
    #[test]
    fn antialiasing_is_msaa_by_default() {
        assert_eq!(defaults().graphics.antialiasing, Antialiasing::Msaa4);
        let read = defaults()
            .with_toml("[graphics]\nantialiasing = \"off\"\n")
            .unwrap();
        assert_eq!(read.graphics.antialiasing, Antialiasing::Off);
    }

    /// The window's antialiasing is read before the window opens: the default where the file
    /// has none or is broken.
    #[test]
    fn the_antialiasing_is_read_alone() {
        let mut settings = defaults();
        settings.graphics.antialiasing = Antialiasing::Off;
        assert_eq!(
            antialiasing_in_settings(&settings.to_toml()),
            Antialiasing::Off
        );

        assert_eq!(
            antialiasing_in_settings(&defaults().to_toml()),
            Antialiasing::Msaa4
        );
        assert_eq!(antialiasing_in_settings(""), Antialiasing::Msaa4);
        assert_eq!(antialiasing_in_settings("[graphics"), Antialiasing::Msaa4);
    }

    #[test]
    fn missing_values_keep_theirs() {
        let read = defaults()
            .with_toml("opponents = 2\n[sound]\ndolby = \"on\"\n")
            .unwrap();

        let mut expected = defaults();
        expected.opponents = 2;
        expected.sound.dolby = Dolby::On;
        assert_eq!(read, expected);
    }

    #[test]
    fn out_of_range_values_are_fitted() {
        let read = defaults()
            .with_toml(
                "difficulty = \"hard\"\ndamage = \"global\"\nopponents = 9\n\
                 [sound]\nmusic_volume = 250\n",
            )
            .unwrap();

        assert_eq!(read.opponents, MAX_OPPONENTS);
        assert_eq!(read.sound.music_volume, MAX_VOLUME);
        assert_eq!(read.damage, DamageMode::Local);
    }

    /// A size not written `<width>x<height>` and a rate not offered keep theirs.
    #[test]
    fn bad_graphics_values_keep_theirs() {
        let read = defaults()
            .with_toml("[graphics]\nresolution = \"big\"\nframe_rate = 90\nvsync = \"off\"\n")
            .unwrap();

        let mut expected = defaults();
        expected.graphics.vsync = VSync::Off;
        assert_eq!(read, expected);
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(defaults().with_toml("volume = 3\n").is_err());
    }
}
