// SPDX-License-Identifier: GPL-3.0-or-later
use glam::Vec3;
use open_pod_formats::track::TrackDirection;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::SkyStyle;
use open_pod_mesh::{LayerKind, MarkerKind, StartPose};
use open_pod_render::{Fill, FlyCamera, TrackView};

use crate::command::{Command, Toggle};

/// Number of difficulty levels per direction (EASY, MEDIUM, HARD).
const DIFFICULTIES: usize = 3;
/// Start view: this far behind and above the first grid slot, looking this far ahead.
const START_BEHIND: f32 = 12.0;
const START_ABOVE: f32 = 5.0;
const START_AHEAD: f32 = 20.0;

/// What is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // independent on/off switches
pub(crate) struct Visibility {
    pub(crate) road: bool,
    pub(crate) decorations: bool,
    pub(crate) grid: bool,
    pub(crate) beacons: bool,
    pub(crate) driving_lines: bool,
    pub(crate) repair_zones: bool,
    pub(crate) sky: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            road: true,
            decorations: true,
            grid: true,
            beacons: false,
            driving_lines: false,
            repair_zones: false,
            sky: true,
        }
    }
}

impl Visibility {
    pub(crate) fn layer(self, kind: LayerKind) -> bool {
        match kind {
            LayerKind::Road | LayerKind::Mirror => self.road,
            LayerKind::Decoration => self.decorations,
        }
    }

    pub(crate) fn marker(self, kind: MarkerKind) -> bool {
        match kind {
            MarkerKind::Grid => self.grid,
            MarkerKind::Beacons => self.beacons,
            MarkerKind::DrivingLines => self.driving_lines,
            MarkerKind::RepairZones => self.repair_zones,
        }
    }
}

/// Everything the user can change, kept free of raylib so it can be unit-tested.
///
/// The main loop compares the track index, direction and difficulty with what it has
/// built to decide what to rebuild; `apply` itself never performs I/O.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)] // independent on/off switches
pub(crate) struct AppState {
    track_count: usize,
    pub(crate) track_index: usize,
    pub(crate) direction: TrackDirection,
    pub(crate) difficulty: usize,
    /// Whose renderer the scene imitates.
    pub(crate) profile: RenderProfile,
    pub(crate) sky_style: SkyStyle,
    pub(crate) show: Visibility,
    pub(crate) wireframe: bool,
    pub(crate) info: bool,
    /// Animations run (`true`) or are paused.
    pub(crate) animate: bool,
    /// Game view: race fog and the far plane of the game.
    pub(crate) game_view: bool,
    /// Animation clock in seconds.
    pub(crate) seconds: f32,
    pub(crate) camera: FlyCamera,
    start_camera: FlyCamera,
    top_camera: FlyCamera,
}

impl AppState {
    /// How the models are drawn.
    pub(crate) fn fill(&self) -> Fill {
        if self.wireframe {
            Fill::Wireframe
        } else {
            Fill::Solid
        }
    }

    /// The race's look or the plain one.
    pub(crate) fn track_view(&self) -> TrackView {
        if self.game_view {
            TrackView::Game
        } else {
            TrackView::Viewer
        }
    }

    /// Creates the state for `track_count` tracks (at least one), starting at `track_index`.
    pub(crate) fn new(track_count: usize, track_index: usize, direction: TrackDirection) -> Self {
        assert!(track_count > 0, "the viewer needs at least one track");
        Self {
            track_count,
            track_index: track_index.min(track_count - 1),
            direction,
            difficulty: 0,
            profile: RenderProfile::default(),
            sky_style: SkyStyle::default(),
            show: Visibility::default(),
            wireframe: false,
            info: true,
            animate: true,
            game_view: false,
            seconds: 0.0,
            camera: FlyCamera::default(),
            start_camera: FlyCamera::default(),
            top_camera: FlyCamera::default(),
        }
    }

    /// Sets the views of a freshly loaded track or direction: behind the first grid slot
    /// (or the top view if there is none) and above the track bounds `lo..hi`.
    pub(crate) fn set_views(&mut self, start: Option<StartPose>, lo: Vec3, hi: Vec3) {
        let centre = (lo + hi) * 0.5;
        let size = (hi - lo).max_element();
        // High enough for a 60° view to take in the whole track, slightly from the south.
        self.top_camera =
            FlyCamera::looking_at(centre + Vec3::new(0.0, size * 0.65, size * 0.25), centre);
        self.start_camera = start.map_or(self.top_camera, |s| {
            let eye = s.position - s.forward * START_BEHIND + Vec3::Y * START_ABOVE;
            FlyCamera::looking_at(eye, s.position + s.forward * START_AHEAD)
        });
        self.camera = self.start_camera;
    }

    /// The camera to draw from: in the game view with the game's view angle.
    pub(crate) fn view(&self) -> FlyCamera {
        let mut view = self.camera;
        if self.game_view {
            view.fovy = open_pod_render::game_fov_degrees(self.profile);
        }
        view
    }

    /// Advances the animation clock by a frame's duration, unless paused.
    pub(crate) fn advance(&mut self, frame_seconds: f32) {
        if self.animate {
            self.seconds += frame_seconds;
        }
    }

    pub(crate) fn apply(&mut self, command: Command) {
        match command {
            Command::NextTrack => self.track_index = (self.track_index + 1) % self.track_count,
            Command::PreviousTrack => {
                self.track_index = (self.track_index + self.track_count - 1) % self.track_count;
            }
            Command::FlipDirection => self.direction = self.direction.flipped(),
            Command::CycleDifficulty => self.difficulty = (self.difficulty + 1) % DIFFICULTIES,
            Command::SwitchSkyStyle => {
                self.sky_style = match self.sky_style {
                    SkyStyle::Original => SkyStyle::Extended,
                    SkyStyle::Extended => SkyStyle::Original,
                };
            }
            Command::SwitchProfile => {
                self.profile = match self.profile {
                    RenderProfile::Software => RenderProfile::Glide,
                    RenderProfile::Glide => RenderProfile::Software,
                };
            }
            Command::Toggle(t) => self.toggle(t),
            Command::StartView => self.camera = self.start_camera,
            Command::TopView => self.camera = self.top_camera,
            Command::Look { yaw, pitch } => self.camera.look(yaw, pitch),
            Command::Move { forward, right, up } => self.camera.travel(forward, right, up),
        }
    }

    fn toggle(&mut self, toggle: Toggle) {
        let flag = match toggle {
            Toggle::Road => &mut self.show.road,
            Toggle::Decorations => &mut self.show.decorations,
            Toggle::Grid => &mut self.show.grid,
            Toggle::Beacons => &mut self.show.beacons,
            Toggle::DrivingLines => &mut self.show.driving_lines,
            Toggle::RepairZones => &mut self.show.repair_zones,
            Toggle::Sky => &mut self.show.sky,
            Toggle::Animations => &mut self.animate,
            Toggle::GameView => &mut self.game_view,
            Toggle::Wireframe => &mut self.wireframe,
            Toggle::Info => &mut self.info,
        };
        *flag ^= true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_selection_wraps_both_ways() {
        let mut s = AppState::new(3, 2, TrackDirection::Forward);
        s.apply(Command::NextTrack);
        assert_eq!(s.track_index, 0);
        s.apply(Command::PreviousTrack);
        assert_eq!(s.track_index, 2);
        assert_eq!(AppState::new(2, 9, TrackDirection::Forward).track_index, 1);
    }

    #[test]
    fn direction_and_difficulty_cycle() {
        let mut s = AppState::new(1, 0, TrackDirection::Mirrored);
        s.apply(Command::FlipDirection);
        assert_eq!(s.direction, TrackDirection::Forward);
        let levels: Vec<_> = (0..3)
            .map(|_| {
                s.apply(Command::CycleDifficulty);
                s.difficulty
            })
            .collect();
        assert_eq!(levels, [1, 2, 0]);
    }

    #[test]
    fn toggles_flip_one_switch_each() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        s.apply(Command::Toggle(Toggle::Beacons));
        assert!(s.show.beacons && s.show.road);
        s.apply(Command::Toggle(Toggle::Road));
        assert!(!s.show.layer(LayerKind::Road));
        assert!(s.show.marker(MarkerKind::Beacons));
        s.apply(Command::Toggle(Toggle::Wireframe));
        s.apply(Command::Toggle(Toggle::Info));
        assert!(s.wireframe && !s.info);
    }

    #[test]
    fn sky_style_switches_both_ways() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        assert_eq!(s.sky_style, SkyStyle::Original);
        s.apply(Command::SwitchSkyStyle);
        assert_eq!(s.sky_style, SkyStyle::Extended);
        s.apply(Command::SwitchSkyStyle);
        assert_eq!(s.sky_style, SkyStyle::Original);
    }

    #[test]
    fn render_profile_switches_both_ways() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        s.profile = RenderProfile::Glide;
        s.apply(Command::SwitchProfile);
        assert_eq!(s.profile, RenderProfile::Software);
        s.apply(Command::SwitchProfile);
        assert_eq!(s.profile, RenderProfile::Glide);
    }

    #[test]
    fn clock_runs_only_while_animating() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        s.advance(0.5);
        assert_eq!(s.seconds, 0.5);
        s.apply(Command::Toggle(Toggle::Animations));
        s.advance(0.5);
        assert_eq!(s.seconds, 0.5);
        s.apply(Command::Toggle(Toggle::GameView));
        s.apply(Command::Toggle(Toggle::Sky));
        assert!(s.game_view && !s.show.sky);
    }

    #[test]
    fn game_view_sees_as_much_as_the_game() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        assert_eq!(s.view().fovy, FlyCamera::default().fovy);
        s.apply(Command::Toggle(Toggle::GameView));
        assert_eq!(s.view().fovy, open_pod_render::game_fov_degrees(s.profile));
        assert_eq!(s.view().position, s.camera.position);
    }

    #[test]
    fn views_start_behind_the_grid_and_reset() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        let start = StartPose {
            position: Vec3::new(10.0, 0.0, 0.0),
            forward: Vec3::X,
        };
        s.set_views(Some(start), Vec3::splat(-100.0), Vec3::splat(100.0));
        let home = s.camera;
        assert!(home.position.x < 10.0 && home.position.y > 0.0);
        assert!(home.forward().x > 0.9);
        s.apply(Command::Move {
            forward: 5.0,
            right: 0.0,
            up: 0.0,
        });
        s.apply(Command::TopView);
        assert!(s.camera.position.y > 100.0 && s.camera.forward().y < -0.5);
        s.apply(Command::StartView);
        assert_eq!(s.camera, home);
    }

    #[test]
    fn without_a_grid_the_start_view_is_the_top_view() {
        let mut s = AppState::new(1, 0, TrackDirection::Forward);
        s.set_views(None, Vec3::ZERO, Vec3::splat(10.0));
        let start = s.camera;
        s.apply(Command::TopView);
        assert_eq!(s.camera, start);
    }
}
