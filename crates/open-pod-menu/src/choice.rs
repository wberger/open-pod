// SPDX-License-Identifier: GPL-3.0-or-later
//! What the front end offers and what it hands to the race.

use std::path::PathBuf;

use open_pod_data::Language;
use open_pod_formats::car::CarSettings;
use open_pod_formats::setup_slots::SetupSlots;
use open_pod_formats::track::TrackDirection;
use open_pod_frame::Split;
use open_pod_hud::Players;
use open_pod_input::Player;
use open_pod_math::Fixed;
use open_pod_options::{CameraMode, DamageMode, Difficulty, Gearbox, RunKind};

/// A track of the menus (`CIRCUITS.BIN`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackChoice {
    /// The name shown.
    pub name: String,
    /// Its file stem: `BELTANE`.
    pub file: String,
    /// Laps of a single race.
    pub laps: u8,
    /// Its length in metres.
    pub length: u32,
    /// It has a mirrored version (`CIRCUITS.BIN` flag 2).
    pub mirrored: bool,
}

/// A car of the menus (`VOITURES.BIN`, `VOITURE2.BIN`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarChoice {
    /// The name shown.
    pub name: String,
    /// Its file stem: `AV1`.
    pub file: String,
    /// The sprite id its preview's images count from: the big image, then the small dim
    /// and bright ones (`MIMG\<car>.IMG`). It goes where the car goes.
    pub preview: i32,
    /// The settings of its file: what Default restores (`AS_MODELE_DEFAUT`).
    pub defaults: CarSettings,
    /// Its saved setups (`Params\<car>.prb`).
    pub slots: SetupSlots,
}

/// The tracks and cars to choose from, in the menus' order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    /// The shown tracks.
    pub tracks: Vec<TrackChoice>,
    /// The eight cars.
    pub cars: Vec<CarChoice>,
    /// The cars the car-swap screen offers in their place (`VOITURE2.BIN`).
    pub bonus_cars: Vec<CarChoice>,
    /// The eight cars as shipped, by file stem (`VOIRESET.BIN`).
    pub factory_cars: Vec<String>,
}

/// The car lists the car-swap screen left, by file stem, for the game to save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarLists {
    /// The eight cars, in slot order.
    pub race: Vec<String>,
    /// The bonus cars.
    pub bonus: Vec<String>,
}

/// The options screen's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// How fast the cars are.
    pub difficulty: Difficulty,
    /// How hits damage.
    pub damage: DamageMode,
    /// Computer drivers, 0 to 7 (`NbConc`).
    pub opponents: u8,
    /// The players' names (`Player1Name`, `Player2Name`).
    pub players: [String; 2],
    /// The sound options.
    pub sound: SoundSettings,
    /// The intro at start (`PlayIntroAtStart`).
    pub intro: Intro,
    /// Gamepad rumble; only in the file.
    pub rumble: Rumble,
    /// The texts', images' and films' language (`Language`, set by the installer).
    pub language: Language,
    /// The track last taken by the track menu's OK, by file stem (`Player1DefaultCircuit`).
    pub track: Option<String>,
    /// The car last started alone in a single race or Time Attack, by file name
    /// (`Player1DefaultCar`).
    pub car: Option<String>,
    /// The race camera last chosen (`ModeCameraSingle`).
    pub camera: CameraMode,
    /// How two players' views share the screen.
    pub split: Split,
    /// The split screen's cameras last chosen, by view (`ModeCameraSplit1`, `ModeCameraSplit2`).
    pub split_cameras: [CameraMode; 2],
    /// The port's display and look.
    pub graphics: crate::GraphicsSettings,
    /// The difficulties whose mirrored tracks a won championship opened (`Tonneau`).
    pub mirrors: MirrorUnlocks,
    /// Where LAN sessions are found; a host takes the next port (menu 53's socket box).
    pub lan_port: u16,
    /// After which championship races Save is offered; only in the file.
    pub championship_saves: ChampionshipSaves,
    /// The game's `DATA` folder, chosen when it wasn't found.
    pub data: Option<PathBuf>,
}

/// The difficulties whose mirrored tracks are open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MirrorUnlocks(u32);

impl MirrorUnlocks {
    /// None open.
    pub const NONE: Self = Self(0);

    /// Those of `difficulty` are open.
    #[must_use]
    pub const fn contains(self, difficulty: Difficulty) -> bool {
        self.0 & difficulty.flag() != 0
    }

    /// These and those of `difficulty`.
    #[must_use]
    pub const fn with(self, difficulty: Difficulty) -> Self {
        Self(self.0 | difficulty.flag())
    }

    /// These and `other`'s.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The open difficulties, easiest first.
    pub fn difficulties(self) -> impl Iterator<Item = Difficulty> {
        Difficulty::ALL
            .into_iter()
            .filter(move |&difficulty| self.contains(difficulty))
    }
}

/// The highest volume, as the options menu counts.
pub const MAX_VOLUME: u8 = 100;

/// The options menu's sound settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundSettings {
    /// Whether there is music: the options show its button and volume.
    pub music: MusicPlayer,
    /// The music's volume, 0 to [`MAX_VOLUME`] (`MusicVolume`).
    pub music_volume: u8,
    /// The effects' volume, 0 to [`MAX_VOLUME`] (`SoundFxVolume`).
    pub effects_volume: u8,
    /// The sides.
    pub stereo: Stereo,
    /// Surround.
    pub dolby: Dolby,
}

impl Default for SoundSettings {
    /// The original's without `Ubi.ini`: the device's volumes *(port: the highest)*, stereo
    /// reversed, no Dolby; no music until the game finds some.
    fn default() -> Self {
        Self {
            music: MusicPlayer::Absent,
            music_volume: MAX_VOLUME,
            effects_volume: MAX_VOLUME,
            stereo: Stereo::Reversed,
            dolby: Dolby::Off,
        }
    }
}

/// Whether the race music can be played: the CD's, or GOG's file for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicPlayer {
    /// There is music.
    Present,
    /// None.
    Absent,
}

/// The sides of the game's sounds (`Stereo`). Reversed, the default, is right: the pan follows the
/// car's Y, which points left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stereo {
    /// Left and right swapped.
    Normal,
    /// As the pan says.
    Reversed,
}

/// Dolby surround (`Dolby`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dolby {
    /// Plain stereo.
    Off,
    /// Surround.
    On,
}

/// After which championship races Save is offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChampionshipSaves {
    /// After races 4, 8 and 12, as the original.
    #[default]
    EveryFourthRace,
    /// After every race.
    EveryRace,
}

impl ChampionshipSaves {
    /// The races between two saves.
    pub(crate) fn interval(self) -> usize {
        match self {
            Self::EveryFourthRace => 4,
            Self::EveryRace => 1,
        }
    }
}

/// Whether the start plays the intro.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intro {
    /// After the logo.
    Shown,
    /// Left out.
    Skipped,
}

/// Whether gamepads rumble in the race.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rumble {
    /// On hits, landings, bumps and repairs.
    #[default]
    On,
    /// Never.
    Off,
}

/// Where the front end starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    /// The track chosen last, by its place in the catalog (`Player1DefaultCircuit`).
    pub track: usize,
    /// The car, by its slot.
    pub car: usize,
}

/// The test drive's track file, whatever track is chosen.
pub const TEST_TRACK: &str = "Test";

/// The track raced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceTrack {
    /// By its place in the catalog.
    Listed(usize),
    /// [`TEST_TRACK`], for the setup screen's test drive.
    Test,
}

/// The session's own ghost: none yet, so the run makes one, or kept from a run
/// before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnGhost {
    /// The first run of the own view: the ghost of before goes.
    First,
    /// A ghost of this session is raced.
    Kept,
}

/// The ghosts a run races.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GhostChoice {
    /// No ghost run.
    None,
    /// The session's own ghost (`FaJoueur`).
    Own(OwnGhost),
    /// The track's ghosts of these ranks, from 1.
    Ranks(Vec<usize>),
}

/// A Top 5 rank's ghost as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GhostLine {
    /// Its run's total.
    pub total: Fixed,
    /// Its run's best lap.
    pub best_lap: Fixed,
    /// The driver.
    pub name: String,
}

/// A single race as chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaceChoice {
    /// A race, or a Time Attack run.
    pub kind: RunKind,
    /// The ghosts it races.
    pub ghosts: GhostChoice,
    /// The track.
    pub track: RaceTrack,
    /// The car, by its slot.
    pub car: usize,
    /// Its settings.
    pub settings: CarSettings,
    /// Its gearbox.
    pub gearbox: Gearbox,
    /// Split screen: player 2's car.
    pub second: Option<SecondCar>,
    /// One player, or two taking turns.
    pub players: Players,
    /// Whose run it is.
    pub driver: Player,
    /// The options.
    pub options: Settings,
    /// Laps: the track's, or the run's.
    pub laps: u8,
    /// The track's direction: as built, or mirrored.
    pub direction: TrackDirection,
    /// A championship race: which, and the damage it starts with.
    pub championship: Option<ChampionshipRace>,
    /// The car's look: chromed by `DURAL`.
    pub finish: CarFinish,
}

/// A car's look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarFinish {
    /// As its file paints it.
    #[default]
    Plain,
    /// `DURAL`'s chrome: its textured faces mirror the chrome page.
    Chrome,
}

/// Player 2's car in split screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecondCar {
    /// The car, by its slot.
    pub car: usize,
    /// Its settings.
    pub settings: CarSettings,
    /// Its gearbox.
    pub gearbox: Gearbox,
}

/// A championship's race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChampionshipRace {
    /// Its place in the championship, from 0.
    pub race: usize,
    /// The damage the cars start with.
    pub carry: Carry,
    /// How the racers line up.
    pub grid: Grid,
}

/// A championship race's grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grid {
    /// The computer drivers ahead, the humans behind: the first race.
    #[default]
    Standard,
    /// The last race's result reversed: its winner last.
    Reversed,
    /// The race again (`FCCHAMP_RESTART`): its own grid.
    Again,
}

/// The damage a championship race starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Carry {
    /// None: the first race.
    #[default]
    Fresh,
    /// The cars' damage at the end of the race before.
    LastRace,
    /// The race again (`FCCHAMP_RESTART`): the damage it started with.
    RaceStart,
}

/// A film the front end wants shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    /// The credits (`VIEW_CREDITS`).
    Credits,
    /// A championship won: its outro, then the credits.
    ChampionshipWon,
    /// A championship lost: its outro.
    ChampionshipLost,
}

/// What leaves the front end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Start a race (`LANCEMENT_COURSE`).
    Race(Box<RaceChoice>),
    /// Quit the game (`SORTIE`).
    Quit,
    /// Back to the race from the pause (`REPRISE_DU_JEU`, or Escape).
    Resume,
    /// The race given up from the pause: the front end is on the main menu
    /// (`BACK_TO_MAIN_MENU`).
    EndRace,
    /// The attract cycle's demo race.
    Demo(DemoChoice),
}

/// The attract cycle's demo race: computer drivers only, the menus' settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemoChoice {
    /// The track, by its place in the catalog.
    pub track: usize,
    /// One view, or split screen's two.
    pub views: open_pod_options::Views,
}
