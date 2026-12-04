// SPDX-License-Identifier: GPL-3.0-or-later
use glam::Vec3;
use open_pod_formats::car::DamageState;
use open_pod_mesh::SceneOptions;
use open_pod_mesh::light::RenderProfile;
use open_pod_render::{Fill, OrbitCamera};

use crate::command::Command;

/// Everything the user can change, kept free of raylib so it can be unit-tested.
///
/// The main loop compares [`AppState::car_index`] with the loaded car to decide when to
/// reload; `apply` itself never performs I/O.
#[derive(Clone, Debug)]
pub(crate) struct AppState {
    car_count: usize,
    pub(crate) car_index: usize,
    pub(crate) scene: SceneOptions,
    pub(crate) profile: RenderProfile,
    pub(crate) wireframe: bool,
    pub(crate) grid: bool,
    pub(crate) info: bool,
    pub(crate) camera: OrbitCamera,
    home_camera: OrbitCamera,
}

impl AppState {
    /// How the car is drawn.
    pub(crate) fn fill(&self) -> Fill {
        if self.wireframe {
            Fill::Wireframe
        } else {
            Fill::Solid
        }
    }

    /// Creates the state for `car_count` cars (at least one), starting at `car_index`.
    pub(crate) fn new(car_count: usize, car_index: usize) -> Self {
        assert!(car_count > 0, "the viewer needs at least one car");
        Self {
            car_count,
            car_index: car_index.min(car_count - 1),
            scene: SceneOptions::default(),
            profile: RenderProfile::default(),
            wireframe: false,
            grid: true,
            info: true,
            camera: OrbitCamera::default(),
            home_camera: OrbitCamera::default(),
        }
    }

    /// Points the camera at a freshly loaded car and makes that the reset position.
    pub(crate) fn frame(&mut self, lo: Vec3, hi: Vec3) {
        self.home_camera = OrbitCamera::framing(lo, hi);
        self.camera = self.home_camera;
    }

    pub(crate) fn apply(&mut self, command: Command) {
        match command {
            Command::NextCar => self.car_index = (self.car_index + 1) % self.car_count,
            Command::PreviousCar => {
                self.car_index = (self.car_index + self.car_count - 1) % self.car_count;
            }
            Command::CycleDamage => self.scene.damage = next_damage(self.scene.damage),
            Command::CycleDetail => self.scene.detail = self.scene.detail.next(),
            Command::SwitchProfile => {
                self.profile = match self.profile {
                    RenderProfile::Software => RenderProfile::Glide,
                    RenderProfile::Glide => RenderProfile::Software,
                };
            }
            Command::ToggleWheels => self.scene.wheels ^= true,
            Command::ToggleShadow => self.scene.shadow ^= true,
            Command::ToggleWireframe => self.wireframe ^= true,
            Command::ToggleGrid => self.grid ^= true,
            Command::ToggleInfo => self.info ^= true,
            Command::ResetCamera => self.camera = self.home_camera,
            Command::Orbit { yaw, pitch } => self.camera.orbit(yaw, pitch),
            Command::Pan { x, y } => self.camera.pan(x, y),
            Command::Zoom(steps) => self.camera.zoom(steps),
        }
    }
}

fn next_damage(state: DamageState) -> DamageState {
    let all = DamageState::ALL;
    let i = all.iter().position(|&s| s == state).unwrap_or(0);
    all[(i + 1) % all.len()]
}

#[cfg(test)]
mod tests {
    use open_pod_mesh::Detail;

    use super::*;

    #[test]
    fn render_profile_switches_both_ways() {
        let mut s = AppState::new(1, 0);
        s.profile = RenderProfile::Glide;
        s.apply(Command::SwitchProfile);
        assert_eq!(s.profile, RenderProfile::Software);
        s.apply(Command::SwitchProfile);
        assert_eq!(s.profile, RenderProfile::Glide);
    }

    #[test]
    fn car_selection_wraps_both_ways() {
        let mut s = AppState::new(3, 2);
        s.apply(Command::NextCar);
        assert_eq!(s.car_index, 0);
        s.apply(Command::PreviousCar);
        assert_eq!(s.car_index, 2);
    }

    #[test]
    fn start_index_is_clamped() {
        assert_eq!(AppState::new(2, 7).car_index, 1);
    }

    #[test]
    fn damage_and_detail_cycle() {
        let mut s = AppState::new(1, 0);
        let damage: Vec<_> = (0..3)
            .map(|_| {
                s.apply(Command::CycleDamage);
                s.scene.damage
            })
            .collect();
        assert_eq!(
            damage,
            [
                DamageState::Damaged,
                DamageState::Wrecked,
                DamageState::Intact
            ]
        );
        s.apply(Command::CycleDetail);
        assert_eq!(s.scene.detail, Detail::Lod1);
    }

    #[test]
    fn toggles_flip() {
        let mut s = AppState::new(1, 0);
        let before = (s.scene.wheels, s.scene.shadow, s.wireframe, s.grid, s.info);
        for c in [
            Command::ToggleWheels,
            Command::ToggleShadow,
            Command::ToggleWireframe,
            Command::ToggleGrid,
            Command::ToggleInfo,
        ] {
            s.apply(c);
        }
        let after = (s.scene.wheels, s.scene.shadow, s.wireframe, s.grid, s.info);
        assert_eq!(
            after,
            (!before.0, !before.1, !before.2, !before.3, !before.4)
        );
    }

    #[test]
    fn reset_restores_framed_camera() {
        let mut s = AppState::new(1, 0);
        s.frame(Vec3::splat(-1.0), Vec3::splat(1.0));
        let home = s.camera;
        s.apply(Command::Orbit {
            yaw: 1.0,
            pitch: 0.2,
        });
        s.apply(Command::Zoom(3.0));
        assert_ne!(s.camera, home);
        s.apply(Command::ResetCamera);
        assert_eq!(s.camera, home);
    }
}
