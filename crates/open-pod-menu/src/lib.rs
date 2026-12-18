// SPDX-License-Identifier: GPL-3.0-or-later
//! The front end of POD, without a renderer.
//!
//! The menus are `BETAMNU.BIN`'s: [`FrontEnd`] keeps the current menu and focus, takes the player's
//! input, runs the functions behind the options and says what a frame shows, as sprite ids, texts
//! and rows on the 640×480 screen. A renderer draws them with the menu's `.IMG` images and
//! `FNT_MENU.BP3`.
//!
//! ```text
//! main ─ One Player ─ race mode ─ Single Race ─ tracks ─ OK ─ cars ─ Go ──▶ race
//!   │                                                          └ Settings ─ setup
//!   ├ Options
//!   └ Quit ─ exit question
//! ```

mod attack_results;
mod attract;
mod car_swap;
mod championship;
mod championship_files;
mod championship_pages;
mod choice;
pub mod codes;
mod control_texts;
mod controls;
mod dissolve;
mod draw;
mod edit;
mod focus;
mod front_end;
mod function;
mod ghost_menu;
mod graph;
mod graphics;
mod graphics_settings;
mod graphics_texts;
mod handlers;
mod help;
mod loading;
mod lobby;
mod menu_codes;
mod menu_id;
mod multi_player;
mod navigation;
mod net_lobby;
mod net_timer;
mod records_screen;
mod results;
mod sessions;
mod settings_file;
mod setups;
mod sound_options;
mod squeeze;
mod teams;
mod testing;
mod time_attack;
mod track_info;
mod track_list;
mod turns;

pub use championship_files::ChampionshipRequest;
pub use choice::{
    CarChoice, CarFinish, CarLists, Carry, Catalog, ChampionshipRace, ChampionshipSaves,
    DemoChoice, Dolby, GhostChoice, GhostLine, Grid, Intro, MAX_VOLUME, MirrorUnlocks, MusicPlayer,
    Outcome, OwnGhost, RaceChoice, RaceTrack, Rumble, SecondCar, Settings, Showing, SoundSettings,
    Start, Stereo, TEST_TRACK, TrackChoice,
};
pub use control_texts::ControlTexts;
pub use controls::{PLAYER_IMAGE_MENU, PLAYER_IMAGES};
pub use edit::EditKey;
pub use front_end::{Action, FrontEnd, MenuInput};
pub use ghost_menu::GhostTransfer;
pub use graphics::{BORROWED_IMAGES, ModelKind, ModelView};
pub use graphics_settings::{
    Antialiasing, AssetGroups, Assets, CarView, FrameRate, GraphicsSettings, Resolution, Style,
    VSync, WindowMode, resolutions,
};
pub use loading::{LOADING_SCREEN, LoadingBar, loading_frame};
pub use menu_id::MenuId;
pub use net_lobby::{LobbyShare, Seats, Stage};
pub use open_pod_frame::{
    MenuFrame, Part, Span, Split, SpriteDraw, SpriteMirror, TextDraw, Tint, UNTINTED,
};
pub use records_screen::{
    COLUMNS, RecordCell, RecordRow, RecordsOrigin, RecordsRequest, TRACKS_PER_PAGE,
};
pub use results::{
    AttackResult, BestLap, Columns, Finish, GhostTimes, RaceResults, ResultRow, ResultTexts,
    SecondResult,
};
pub use sessions::{NetNotice, NetRequest, Role, SessionRow, Transport};
pub use settings_file::{SettingsError, antialiasing_in_settings, data_dir_in_settings};
pub use testing::TestOption;
pub use track_info::{TrackInfoTexts, TrackRecordsRequest};
