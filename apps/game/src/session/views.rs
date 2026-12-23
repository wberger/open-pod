// SPDX-License-Identifier: GPL-3.0-or-later
//! What the views show: cameras, the cars' drawn poses and the rollback corrections.

use glam::Vec3;
use open_pod_formats::car::DamageState;
use open_pod_math::Fixed;
use open_pod_mesh::{BodyDamage, CarPose};
use open_pod_physics::{
    Action, Camera, CameraEvent, CameraMode, Car, CollisionWorld, FollowedTrails, Gear, TICK_DT,
    Views, WHEELS,
};

use super::{
    PLAYER, SETTLE_DT, SETTLE_STEPS, Session, TickRun, View, ViewSwitch, camera_view, car_pose,
    pose_view,
};
use crate::correction::{Correction, Fading};
use crate::trails::VisibleTrails;
use crate::viewer::Viewer;

/// Checks of the graph the wrong way before the sign shows.
const WRONG_WAY_SHOWN: u32 = 6;
/// km/h per unit/s, the game's factor for most languages.
const KMH: f32 = 3.6;

impl Session {
    /// A view of nobody's watching `racer`: the demo's.
    pub(crate) fn watch(&mut self, racer: usize) {
        let viewer = Viewer::new(None, racer, &self.cars[racer], &self.world);
        self.viewers.push(viewer);
    }

    /// The events ran during the car's tick, before the camera's update: the car's ceiling, and the
    /// cameras watching it.
    pub(super) fn camera_events(&mut self) {
        self.ceilings.resize(self.cars.len(), None);
        for (racer, car) in self.cars.iter().enumerate() {
            for effect in &car.effects {
                let Action::Camera(event) = effect.action else {
                    continue;
                };
                self.ceilings[racer] = match event {
                    CameraEvent::Ceiling(ceiling) => Some(ceiling),
                    CameraEvent::Free => None,
                };
                for viewer in self.viewers.iter_mut().filter(|v| v.watched == racer) {
                    viewer.camera.apply(event);
                }
            }
        }
    }

    /// The cameras follow their cars; the camera keys move a lone view's.
    pub(super) fn update_cameras(&mut self) {
        if let [viewer] = &mut self.viewers[..] {
            viewer
                .camera
                .nudge(self.nudge, self.ceilings[viewer.watched]);
        }
        for viewer in &mut self.viewers {
            let car = &self.cars[viewer.watched];
            // A put-back cuts the view behind the car.
            if car.respawn_count() != viewer.respawns_seen {
                viewer.respawns_seen = car.respawn_count();
                viewer.camera.put_behind(car);
            }
            viewer.camera.update(car, &self.world, TICK_DT);
        }
    }

    /// The humans' poses and views, the ghosts, the rivals' poses: what the frames blend.
    pub(super) fn advance_poses(&mut self, run: TickRun) {
        for (human, car) in self.humans.iter_mut().zip(&self.cars) {
            advance_pose(car, &self.world, &mut human.roll, &mut human.pose);
        }
        for viewer in &mut self.viewers {
            viewer.view = (viewer.view.1, camera_view(&viewer.camera));
            let watched = &self.cars[viewer.watched];
            viewer.rear = (
                viewer.rear.1,
                pose_view(&open_pod_physics::rear_pose(watched)),
            );
        }
        if let Some(player) = self.humans.get(PLAYER)
            && run == TickRun::First
        {
            let lap = player.race.as_ref().map_or(0, |race| race.progress.lap);
            self.ghosts
                .tick(&self.cars[PLAYER], player.roll[0], lap, TICK_DT);
        }
        let first_rival = self.first_rival();
        for (rival, car) in self.rivals.iter_mut().zip(&self.cars[first_rival..]) {
            advance_pose(car, &self.world, &mut rival.roll, &mut rival.pose);
        }
    }

    /// The cameras the race starts with, by view, settled behind their cars as the first.
    pub(crate) fn start_cameras(&mut self, modes: &[CameraMode]) {
        for (viewer, &mode) in self.viewers.iter_mut().zip(modes) {
            let car = &self.cars[viewer.watched];
            if mode == viewer.camera.mode {
                continue;
            }
            let ceiling = self.ceilings.get(viewer.watched).copied().flatten();
            viewer.camera.set_mode(mode, ceiling);
            viewer.camera.whole_units();
            for _ in 0..SETTLE_STEPS {
                viewer.camera.update(car, &self.world, SETTLE_DT);
            }
            let view = camera_view(&viewer.camera);
            viewer.view = (view, view);
        }
    }

    /// The racer a view watches: its owner's, or another the view keys chose.
    pub(crate) fn watched(&self, view: usize) -> usize {
        self.viewers[view].watched
    }

    /// A view watches the next racer, after the last the first.
    pub(crate) fn watch_next(&mut self, view: usize, switch: ViewSwitch) {
        if let Some(viewer) = self.viewers.get(view) {
            let racer = (viewer.watched + 1) % self.cars.len();
            self.watch_racer(view, racer, switch);
        }
    }

    /// A view watches `racer`.
    pub(crate) fn watch_racer(&mut self, view: usize, racer: usize, switch: ViewSwitch) {
        self.ceilings.resize(self.cars.len(), None);
        let Some(viewer) = self.viewers.get_mut(view) else {
            return;
        };
        let from = viewer.watched;
        viewer.watched = racer;
        viewer.respawns_seen = self.cars[viewer.watched].respawn_count();
        if switch == ViewSwitch::ByCar {
            viewer
                .camera
                .follow(self.ceilings[from], self.ceilings[viewer.watched]);
        }
    }

    /// A view's camera.
    pub(crate) fn camera(&self, view: usize) -> &Camera {
        &self.viewers[view].camera
    }

    /// A view's next camera in the cycle of `views`.
    pub(crate) fn next_camera(&mut self, view: usize, views: Views) {
        let next: CameraMode = self.viewers[view].camera.mode.next(views);
        self.set_camera(view, next);
    }

    /// A view's camera in `mode`, under the watched car's ceiling.
    pub(crate) fn set_camera(&mut self, view: usize, mode: CameraMode) {
        let viewer = &mut self.viewers[view];
        let ceiling = self.ceilings.get(viewer.watched).copied().flatten();
        viewer.camera.set_mode(mode, ceiling);
    }

    /// The computer drivers' cars leave marks and smoke, from wheels of these half widths, by
    /// rival.
    pub(crate) fn trail_rivals(&mut self, half_widths: impl Iterator<Item = [Fixed; WHEELS]>) {
        self.rival_trails = half_widths.map(FollowedTrails::new).collect();
    }

    /// The computer drivers' trails as of this tick, before their cars move.
    pub(super) fn follow_rivals(&mut self) {
        let cars = &self.cars[self.humans.len()..];
        for (trails, car) in self.rival_trails.iter_mut().zip(cars) {
            trails.follow(car);
        }
    }

    /// The skid marks and smoke to draw, by racer.
    pub(crate) fn trails(&self) -> impl Iterator<Item = VisibleTrails<'_>> {
        let humans = self.humans.iter().map(|human| human.trails.visible());
        let rivals = (self.rival_trails.iter())
            .map(|rival| VisibleTrails::new(Some(&rival.skid_marks), Some(&rival.smoke)));
        humans.chain(rivals)
    }

    /// Whether the watched car shows from a view's camera.
    pub(crate) fn shows_car(&self, view: usize) -> bool {
        !self.viewers[view].camera.hides_car()
    }

    /// A human's car to draw now, between the last two ticks.
    pub(crate) fn car_pose(&self, human: usize) -> CarPose {
        let pose = &self.humans[human].pose;
        self.corrected_pose(
            human,
            pose.0.lerp(&pose.1, self.clock.interpolation_alpha()),
        )
    }

    /// `pose` of `racer` moved by what is left of its correction.
    pub(super) fn corrected_pose(&self, racer: usize, pose: CarPose) -> CarPose {
        match self.corrections.get(racer) {
            Some(Some(correction)) => correction.apply(&pose),
            _ => pose,
        }
    }

    /// Every car as drawn now, by racer.
    pub(crate) fn shown_poses(&self) -> Vec<CarPose> {
        let humans = (0..self.humans.len()).map(|h| self.car_pose(h));
        humans
            .chain(self.rival_poses().map(|(pose, _)| pose))
            .collect()
    }

    /// After a rollback: each car not driven here glides from `shown`, where it was drawn
    /// before, to where it is now (`correction.rs`). Ours follow their cameras.
    pub(crate) fn correct(&mut self, shown: &[CarPose]) {
        let blend = self.clock.interpolation_alpha();
        let humans = self.humans.iter().map(|h| h.pose);
        let fresh: Vec<CarPose> = (humans.chain(self.rivals.iter().map(|r| r.pose)))
            .map(|pose| pose.0.lerp(&pose.1, blend))
            .collect();
        self.corrections = (fresh.iter().zip(shown).enumerate())
            .map(|(racer, (fresh, shown))| {
                if self.is_local(racer) {
                    None
                } else {
                    Correction::between(shown, fresh)
                }
            })
            .collect();
    }

    /// The racers whose cars are drawn corrected.
    #[cfg(test)]
    pub(crate) fn corrected(&self) -> Vec<usize> {
        (self.corrections.iter().enumerate())
            .filter(|(_, correction)| correction.is_some())
            .map(|(racer, _)| racer)
            .collect()
    }

    /// The corrections `micros` later.
    pub(crate) fn fade_corrections(&mut self, micros: u64) {
        for slot in &mut self.corrections {
            if let Some(correction) = slot
                && correction.fade(micros) == Fading::Gone
            {
                *slot = None;
            }
        }
    }

    /// The sector a view's draw loop starts from: the watched car's stored one, the
    /// rear right wheel's.
    pub(crate) fn viewed_sector(&self, view: usize) -> Option<usize> {
        self.cars[self.watched(view)].parts[1].sector
    }

    /// A view's camera to draw from now.
    pub(crate) fn view(&self, view: usize) -> View {
        let view = &self.viewers[view].view;
        view.0.lerp(&view.1, self.clock.interpolation_alpha())
    }

    /// The watched car's heading for a view's wrong-way sign.
    pub(crate) fn heading(&self, view: usize) -> open_pod_mesh::Heading {
        if self.cars[self.watched(view)].wrong_way >= WRONG_WAY_SHOWN {
            open_pod_mesh::Heading::Wrong
        } else {
            open_pod_mesh::Heading::Right
        }
    }

    /// A racer's body as damage left it: each piece's mesh state, and the shadow halves, which show
    /// damaged once their zones' mark levels sum above 3.
    pub(crate) fn body_damage(&self, racer: usize) -> BodyDamage {
        body_damage(&self.cars[racer])
    }

    /// The racers `LABEL` names in a view watching `watched`: every other one, with the place of
    /// its chassis now.
    pub(crate) fn others(&self, watched: usize) -> Vec<(&str, Vec3)> {
        let humans = (0..self.humans.len()).map(|h| self.car_pose(h));
        let poses = humans.chain(self.rival_poses().map(|(pose, _)| pose));
        poses
            .enumerate()
            .filter(|&(racer, _)| racer != watched)
            .map(|(racer, pose)| (self.name_of(racer), Vec3::from(pose.chassis)))
            .collect()
    }

    /// The computer drivers' cars to draw now: pose and body.
    pub(crate) fn rival_poses(&self) -> impl Iterator<Item = (CarPose, BodyDamage)> + '_ {
        let blend = self.clock.interpolation_alpha();
        let first = self.first_rival();
        (self.rivals.iter().zip(&self.cars[first..]).enumerate()).map(move |(k, (rival, car))| {
            let pose = self.corrected_pose(first + k, rival.pose.0.lerp(&rival.pose.1, blend));
            (pose, body_damage(car))
        })
    }

    /// The ghosts between the last two ticks.
    pub(crate) fn ghost_poses(&self) -> impl Iterator<Item = CarPose> + '_ {
        self.ghosts.poses(self.clock.interpolation_alpha())
    }

    /// Only `mine`'s views, in that order: the humans this machine drives.
    pub(crate) fn show(&mut self, mine: &[usize]) {
        let owned = |human| {
            self.viewers
                .iter()
                .find(|v| v.owner == Some(human))
                .cloned()
        };
        self.viewers = mine.iter().filter_map(|&human| owned(human)).collect();
    }

    /// The lone camera's move per tick this frame: distance and height.
    pub(crate) fn set_nudge(&mut self, nudge: (Fixed, Fixed)) {
        self.nudge = nudge;
    }

    /// `RETRO`'s mirror of a view, between the last two ticks.
    pub(crate) fn rear_view(&self, view: usize) -> View {
        let rear = &self.viewers[view].rear;
        rear.0.lerp(&rear.1, self.clock.interpolation_alpha())
    }

    pub(crate) fn speed_kmh(&self) -> f32 {
        self.cars[PLAYER].rot[0]
            .dot(self.cars[PLAYER].vel)
            .to_f32()
            .abs()
            * KMH
    }

    pub(crate) fn gear_name(&self) -> String {
        match self.cars[PLAYER].gear {
            Gear::Neutral => "N".into(),
            Gear::Forward(n) => n.to_string(),
            Gear::Reverse => "R".into(),
        }
    }
}

/// The body as damage left it: each piece's mesh state, and the shadow halves, which show damaged
/// once their zones' mark levels sum above 3.
fn body_damage(car: &Car) -> BodyDamage {
    /// A shadow half shows damaged above this.
    const SHADOW_LEVELS: u8 = 3;
    let damage = &car.damage;
    let (front, rear) = damage.shadow_levels();
    BodyDamage {
        pieces: damage.pieces.map(|p| match p.state {
            0 => DamageState::Intact,
            1 => DamageState::Damaged,
            _ => DamageState::Wrecked,
        }),
        front_shadow: front > SHADOW_LEVELS,
        rear_shadow: rear > SHADOW_LEVELS,
    }
}

/// A tick on: the wheels rolled by their spin, the newest pose moved back one and the car's
/// taken.
fn advance_pose(
    car: &Car,
    world: &CollisionWorld,
    roll: &mut [f32; WHEELS],
    pose: &mut (CarPose, CarPose),
) {
    for (roll, part) in roll.iter_mut().zip(&car.parts) {
        *roll += part.spin.to_f32() * TICK_DT.to_f32();
    }
    *pose = (pose.1, car_pose(car, world, roll));
}
