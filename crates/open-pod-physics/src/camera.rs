// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3, exp2};

use crate::camera_script::CameraEvent;
use crate::car::Car;
use crate::world::{BOUNDS_MARGIN, CollisionWorld};

/// Radius of the camera's collision sphere.
const SPHERE_RADIUS: Fixed = Fixed::from_raw(0x2_8000);
/// Height the chase camera may reach: no limit in practice.
const CEILING: Fixed = Fixed::from_raw(0xFA0_0000);
/// How much of the distance error goes per second (`0xFFFF0000`).
const CHASE_RATE: Fixed = Fixed::from_raw(-0x1_0000);
/// How far above the car the camera looks.
const LOOK_HEIGHT: Fixed = Fixed::from_int(2);
/// Limits of the distance and the height.
const DISTANCE_LIMITS: (Fixed, Fixed) = (Fixed::from_raw(0x1_0000), Fixed::from_raw(0x7_0000));
const HEIGHT_LIMITS: (Fixed, Fixed) = (Fixed::from_raw(0x4CCB), Fixed::from_raw(0x5_0000));
/// Bonnet view: up along the car's Z, back along its X.
const BONNET_UP: Fixed = Fixed::from_raw(0x2_8000);
const BONNET_BACK: Fixed = Fixed::from_raw(-0x1_8000);
/// A mode change blends at this rate (`0xFFFDA667`).
const BLEND_RATE: Fixed = Fixed::from_raw(0xFFFD_A667_u32 as i32);
/// The mode change ends at this distance (`0xFA0`).
const BLEND_DONE: Fixed = Fixed::from_raw(0xFA0);
/// Share of the look direction taken from the car per step (`0x3E8`).
const BLEND_LOOK: Fixed = Fixed::from_raw(0x3E8);
/// Pushes per update.
const MAX_PUSHES: i32 = 3;
/// How much of a push happens per second (`0xFFFE8000`).
const PUSH_RATE: Fixed = Fixed::from_raw(-0x1_8000);
/// Forward pushes while driving forward are slowed (`0xFFFF8000`).
const FORWARD_PUSH_RATE: Fixed = Fixed::from_raw(-0x8000);
/// Forward share of a push from which it is slowed.
const FORWARD_PUSH: Fixed = Fixed::from_raw(0x1388);
/// Most sectors the camera tests.
const MAX_SECTORS: usize = 5;

/// The modes the keys reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    /// Mode 1: chase, far; single player.
    ChaseFar,
    /// Mode 3: on the bonnet.
    Bonnet,
    /// Mode 6: chase, near; single player.
    ChaseNear,
    /// Mode 4: chase, low; split screen, its start.
    SplitNear,
    /// Mode 5: chase, far and higher; split screen.
    SplitFar,
}

/// How many views the screen has: the camera keys cycle other modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Views {
    /// One player's.
    Single,
    /// Split screen's two.
    Split,
}

impl CameraMode {
    /// The mode a race starts with.
    #[must_use]
    pub const fn first(views: Views) -> Self {
        match views {
            Views::Single => Self::ChaseFar,
            Views::Split => Self::SplitNear,
        }
    }

    /// The mode kept from an earlier race on `views`: one of the other cycle starts it.
    #[must_use]
    pub const fn within(self, views: Views) -> Self {
        match (views, self) {
            (_, Self::Bonnet)
            | (Views::Single, Self::ChaseFar | Self::ChaseNear)
            | (Views::Split, Self::SplitNear | Self::SplitFar) => self,
            _ => Self::first(views),
        }
    }

    /// The next mode on the view's key, F2 or Insert: single player 1 → 3 → 6, split screen 3 → 4 →
    /// 5; a mode of the other cycle goes to the bonnet.
    #[must_use]
    pub const fn next(self, views: Views) -> Self {
        match (views, self) {
            (Views::Single, Self::Bonnet) => Self::ChaseNear,
            (Views::Single, Self::ChaseNear) => Self::ChaseFar,
            (Views::Split, Self::Bonnet) => Self::SplitNear,
            (Views::Split, Self::SplitNear) => Self::SplitFar,
            // 1 → 3, 5 → 3, and a mode of the other cycle.
            _ => Self::Bonnet,
        }
    }
}

/// Where the camera is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraPose {
    /// Position.
    pub pos: FixedVec3,
    /// Right axis (the car's Y on the bonnet).
    pub right: FixedVec3,
    /// Up axis.
    pub up: FixedVec3,
    /// View direction.
    pub forward: FixedVec3,
}

/// `RETRO`'s mirror: the bonnet's place, looking back: forward and right turned round.
#[must_use]
pub fn rear_pose(car: &Car) -> CameraPose {
    let (front_right, front_left) = (car.parts[0].pos, car.parts[2].pos);
    let target = (front_right + front_left).sar(1);
    let [x, y, z] = car.rot;
    CameraPose {
        pos: target + z.scale(BONNET_UP) + x.scale(BONNET_BACK),
        right: -y,
        up: z,
        forward: -x,
    }
}

/// The race camera.
#[derive(Clone, Debug)]
pub struct Camera {
    /// The camera.
    pub pose: CameraPose,
    /// Current mode.
    pub mode: CameraMode,
    /// Last mode, until a change has finished.
    previous: Option<CameraMode>,
    /// Distance parameter.
    distance: Fixed,
    /// Height parameter.
    height: Fixed,
    /// A mode change is running.
    blending: bool,
    /// The pose the change blends from.
    start: CameraPose,
    /// Position of the mode at the last step of the change.
    last_position: FixedVec3,
    /// Point the chase measures its distance from.
    look_at: FixedVec3,
    /// Height and distance kept by a ceiling, for when it is lifted (view +0xCC, +0xD0).
    saved: (Fixed, Fixed),
}

/// A chase mode's distance behind the car and height above it; the bonnet view has none.
const fn chase_place(mode: CameraMode) -> Option<(Fixed, Fixed)> {
    match mode {
        CameraMode::ChaseFar => Some((Fixed::from_raw(0x5_4CCB), Fixed::from_raw(0x3_199F))),
        CameraMode::ChaseNear => Some((Fixed::from_raw(0x4_7FFD), Fixed::from_raw(0x1_8003))),
        CameraMode::SplitNear => Some((Fixed::from_raw(0x4_CCCE), Fixed::from_raw(0xCCCE))),
        // 9.0 is clamped to 7.0 by the update.
        CameraMode::SplitFar => Some((Fixed::from_raw(0x8_FFE8), Fixed::from_raw(0x1_333E))),
        CameraMode::Bonnet => None,
    }
}

impl Camera {
    /// A chase camera put behind the car without a transition.
    #[must_use]
    pub fn behind(car: &Car) -> Self {
        let mut camera = Self {
            pose: CameraPose::default(),
            mode: CameraMode::ChaseFar,
            previous: None,
            distance: Fixed::ZERO,
            height: Fixed::ZERO,
            blending: false,
            start: CameraPose::default(),
            last_position: FixedVec3::ZERO,
            look_at: car.pos,
            saved: (Fixed::ZERO, Fixed::ZERO),
        };
        camera.set_mode(CameraMode::ChaseFar, None);
        let [x, y, z] = car.rot;
        camera.pose.pos = car.pos
            + z.scale(camera.height + camera.height)
            + x.scale(-(camera.distance + camera.distance));
        camera.pose.right = y;
        camera.pose.up = z;
        camera.pose.forward = x;
        // The game clears the previous mode, so the first update runs as a transition.
        camera.previous = None;
        camera
    }

    /// Changes the mode: the camera then glides over. Its height is capped at the viewed car's
    /// `ceiling`; without one, its height and distance are those a free restores.
    pub fn set_mode(&mut self, mode: CameraMode, ceiling: Option<Fixed>) {
        self.previous = Some(self.mode);
        self.mode = mode;
        self.blending = false;
        if let Some(place) = chase_place(mode) {
            (self.distance, self.height) = place;
        }
        match ceiling {
            Some(ceiling) => self.height = self.height.min(ceiling),
            None => self.saved = (self.height, self.distance),
        }
    }

    /// The race start's distance and height: the game reads them back from its settings in whole
    /// units, so a mode's 5.30 starts the race as 5. Also what a free restores.
    pub fn whole_units(&mut self) {
        let whole = |value: Fixed| Fixed::from_int(value.to_int());
        self.distance = whole(self.distance);
        self.height = whole(self.height);
        self.saved = (whole(self.saved.0), whole(self.saved.1));
    }

    /// Height parameter.
    #[must_use]
    pub fn height(&self) -> Fixed {
        self.height
    }

    /// Distance parameter.
    #[must_use]
    pub fn distance(&self) -> Fixed {
        self.distance
    }

    /// A track event on the viewed car. A ceiling keeps the current height and distance, even an
    /// already lowered height, and caps the height; freeing restores them.
    pub fn apply(&mut self, event: CameraEvent) {
        match event {
            CameraEvent::Ceiling(limit) => {
                self.saved = (self.height, self.distance);
                self.height = self.height.min(limit);
            }
            CameraEvent::Free => (self.height, self.distance) = self.saved,
        }
    }

    /// Ctrl+F / V and Ctrl+G / B: the distance and the height moved `by`, the height then capped at
    /// the viewed car's ceiling. The update clamps both after.
    pub fn nudge(&mut self, by: (Fixed, Fixed), ceiling: Option<Fixed>) {
        self.distance += by.0;
        self.height += by.1;
        if let Some(ceiling) = ceiling {
            self.height = self.height.min(ceiling);
        }
    }

    /// The view follows another car: the height and distance kept when a ceiling comes, back when
    /// it goes; the height capped at the new one.
    pub fn follow(&mut self, from: Option<Fixed>, to: Option<Fixed>) {
        match (from, to) {
            (None, Some(ceiling)) => self.apply(CameraEvent::Ceiling(ceiling)),
            (Some(_), None) => self.apply(CameraEvent::Free),
            (Some(_), Some(ceiling)) => self.height = self.height.min(ceiling),
            (None, None) => {}
        }
    }

    /// Whether the viewed car and its shadow are left out: the camera has settled on the bonnet.
    /// During the glide there, the car still shows.
    #[must_use]
    pub fn hides_car(&self) -> bool {
        self.mode == CameraMode::Bonnet
            && self.previous == Some(CameraMode::Bonnet)
            && !self.blending
    }

    /// One update, after the car's tick.
    pub fn update(&mut self, car: &Car, world: &CollisionWorld, dt: Fixed) {
        let (front_right, front_left) = (car.parts[0].pos, car.parts[2].pos);
        let target = (front_right + front_left).sar(1);
        self.distance = self.distance.max(DISTANCE_LIMITS.0).min(DISTANCE_LIMITS.1);
        self.height = self.height.max(HEIGHT_LIMITS.0).min(HEIGHT_LIMITS.1);

        if Some(self.mode) == self.previous {
            self.place(car, target, dt);
        } else {
            self.start.pos = self.pose.pos;
            self.look_at = match self.mode {
                CameraMode::Bonnet => car.rot[0],
                _ => target,
            };
            if !self.blending {
                self.blending = true;
                self.place(car, target, dt);
                self.last_position = self.pose.pos;
            }
            self.place(car, target, dt);
            if self.blending {
                self.start.pos += self.pose.pos - self.last_position;
                self.last_position = self.pose.pos;
                if self.blend(car.pos, dt) {
                    self.previous = Some(self.mode);
                    self.blending = false;
                }
            }
        }

        if self.blending && self.mode == CameraMode::Bonnet {
            return;
        }
        self.collide(car, world, dt);
        if self.mode == CameraMode::Bonnet {
            return;
        }
        self.look_at = target;
    }

    fn place(&mut self, car: &Car, target: FixedVec3, dt: Fixed) {
        match self.mode {
            CameraMode::Bonnet => {
                let [x, y, z] = car.rot;
                self.pose.forward = x;
                self.pose.right = y;
                self.pose.up = z;
                self.pose.pos = target + z.scale(BONNET_UP) + x.scale(BONNET_BACK);
            }
            _ => self.chase(car, target, dt),
        }
    }

    /// Follows the car with a lag.
    fn chase(&mut self, car: &Car, target: FixedVec3, dt: Fixed) {
        let x = car.rot[0];
        let keep = exp2(CHASE_RATE * dt);
        let take = Fixed::ONE - keep;
        let down = FixedVec3::new(Fixed::ZERO, Fixed::ZERO, -Fixed::ONE);
        let reach = self.distance + self.distance;

        let pose = &mut self.pose;
        let height_now = pose.pos.z - self.look_at.z;
        let mut flat = pose.pos - self.look_at;
        flat.z = Fixed::ZERO;
        let mut radius = flat.length();

        let back = x.scale(-reach);
        let back_point = target + back;
        let lift = down.scale(-(self.height + self.height));
        let wanted = target + lift + back;
        pose.pos += (wanted - pose.pos).scale(take);

        let mut around = pose.pos - target;
        around.z = Fixed::ZERO;
        let _ = around.normalize_len();
        radius += (reach.abs() - radius) * take;
        let limit = (reach.sar(3) + reach).abs();
        if limit < radius {
            radius = limit;
        }
        around = around.scale(radius);
        around.x += lift.x;
        around.y += lift.y;
        around.z = height_now + ((self.height + self.height) - height_now) * take;
        pose.pos = target + around;
        pose.pos.z = pose.pos.z.min(CEILING);
        pose.pos.z = pose.pos.z.max(target.z);
        if back_point.z > pose.pos.z {
            pose.pos.z = back_point.z;
        }
        self.look_at = target;

        let mut eye_target = car.pos;
        eye_target.z += LOOK_HEIGHT;
        let mut forward = eye_target - pose.pos + x;
        let _ = forward.normalize_len();
        let mut right = forward.cross(down);
        let _ = right.normalize_len();
        pose.forward = forward;
        pose.right = right;
        pose.up = forward.cross(right);
    }

    /// Glides from the old pose to the new. Returns `true` when done.
    fn blend(&mut self, car_pos: FixedVec3, dt: Fixed) -> bool {
        let keep = exp2(BLEND_RATE * dt);
        let step = (self.start.pos - self.pose.pos).scale(keep);
        if step.length() <= BLEND_DONE {
            return true;
        }
        let pose = &mut self.pose;
        pose.pos += step;

        pose.forward += (car_pos - pose.pos).scale(BLEND_LOOK);
        pose.forward.normalize();
        pose.up += self.start.up.sar(1);
        pose.up.normalize();
        pose.right = pose.up.cross(pose.forward);
        pose.right.normalize();
        pose.up = pose.forward.cross(pose.right);
        pose.up.normalize();

        self.start.forward = pose.forward;
        self.start.right = pose.right;
        self.start.up = pose.up;
        false
    }

    /// Keeps the sphere out of drawn faces.
    fn collide(&mut self, car: &Car, world: &CollisionWorld, dt: Fixed) {
        let Some(current) = car.parts[0].sector else {
            return;
        };
        let before = self.pose.pos;
        let keep = exp2(PUSH_RATE * dt);
        let take = Fixed::ONE - keep;
        let mut pushes = 0;
        'sectors: for s in nearby_sectors(world, current, before) {
            let sector = &world.sectors[s];
            for face in &sector.faces {
                if !face.visible
                    || !sector.may_touch(face, self.pose.pos, SPHERE_RADIUS + BOUNDS_MARGIN)
                {
                    continue;
                }
                let mut depth = sector.sphere_depth(face, self.pose.pos, SPHERE_RADIUS);
                if depth == Fixed::ZERO {
                    continue;
                }
                depth = depth.min(SPHERE_RADIUS);
                let mut push = face.normal.scale(keep * depth);
                // Floors push at once; others rise out gradually.
                if !face.road {
                    push.z = take * push.z;
                }
                self.pose.pos += push;
                pushes += 1;
                if pushes >= MAX_PUSHES {
                    break 'sectors;
                }
            }
        }
        if pushes > 0 && self.pose.forward.dot(car.vel) > Fixed::ZERO {
            let moved = self.pose.pos - before;
            if moved.dot(self.pose.forward) > FORWARD_PUSH {
                let share = Fixed::ONE - exp2(FORWARD_PUSH_RATE * dt);
                self.pose.pos = before + moved.scale(share);
            }
        }
    }
}

/// The sectors near a sphere: the current one and its visible list.
fn nearby_sectors(world: &CollisionWorld, current: usize, centre: FixedVec3) -> Vec<usize> {
    let mut out = Vec::new();
    let sector = &world.sectors[current];
    if sector.visible.is_some() && sector.reaches(centre, SPHERE_RADIUS) {
        out.push(current);
    }
    for &other in sector.visible.as_deref().unwrap_or_default() {
        if out.len() >= MAX_SECTORS {
            break;
        }
        if world.sectors[other].reaches(centre, SPHERE_RADIUS) {
            out.push(other);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::CameraMode::{Bonnet, ChaseFar, ChaseNear, SplitFar, SplitNear};
    use super::*;

    /// F2 and Insert cycle 1 → 3 → 6 alone, 3 → 4 → 5 in split screen; a mode of the other cycle
    /// goes to the bonnet.
    #[test]
    fn the_camera_keys_cycle_the_screens_modes() {
        let cycle = |views, from: CameraMode| {
            let mut modes = vec![from];
            for _ in 0..3 {
                modes.push(modes[modes.len() - 1].next(views));
            }
            modes
        };
        assert_eq!(
            cycle(Views::Single, ChaseFar),
            [ChaseFar, Bonnet, ChaseNear, ChaseFar]
        );
        assert_eq!(
            cycle(Views::Split, SplitNear),
            [SplitNear, SplitFar, Bonnet, SplitNear]
        );
        assert_eq!(ChaseNear.next(Views::Split), Bonnet);
        assert_eq!(SplitFar.next(Views::Single), Bonnet);
        assert_eq!(CameraMode::first(Views::Split), SplitNear);
    }

    /// A kept mode of the other cycle starts the screen's own; the bonnet is in both.
    #[test]
    fn a_kept_mode_of_the_other_cycle_starts_the_screens_own() {
        assert_eq!(SplitFar.within(Views::Single), ChaseFar);
        assert_eq!(ChaseNear.within(Views::Split), SplitNear);
        assert_eq!(ChaseNear.within(Views::Single), ChaseNear);
        assert_eq!(Bonnet.within(Views::Split), Bonnet);
    }

    fn chase() -> Camera {
        let mut camera = Camera {
            pose: CameraPose::default(),
            mode: ChaseFar,
            previous: None,
            distance: Fixed::ZERO,
            height: Fixed::ZERO,
            blending: false,
            start: CameraPose::default(),
            last_position: FixedVec3::ZERO,
            look_at: FixedVec3::ZERO,
            saved: (Fixed::ZERO, Fixed::ZERO),
        };
        camera.set_mode(ChaseFar, None);
        camera
    }

    /// The keys move distance and height; a ceiling caps the height, not the distance.
    #[test]
    fn a_nudge_moves_the_camera_under_the_ceiling() {
        let step = Fixed::from_raw(0x1999);
        let mut camera = chase();
        let (distance, height) = (camera.distance, camera.height);
        camera.nudge((step, -step), None);
        assert_eq!(
            (camera.distance, camera.height),
            (distance + step, height - step)
        );
        camera.nudge((step, step), Some(Fixed::ONE));
        assert_eq!(
            (camera.distance, camera.height),
            (distance + step + step, Fixed::ONE)
        );
    }

    /// The race start reads distance and height back from the settings in whole units: the far
    /// chase's 5.30 and 3.10 become 5 and 3, also for what a free restores.
    #[test]
    fn a_race_starts_in_whole_units() {
        let mut camera = chase();
        camera.whole_units();
        let whole = (Fixed::from_int(3), Fixed::from_int(5));
        assert_eq!((camera.height, camera.distance), whole);
        camera.apply(CameraEvent::Free);
        assert_eq!((camera.height, camera.distance), whole);
    }

    /// A free before any ceiling keeps the mode's height and distance: the mode set them as the
    /// ones to restore. MINE frees the camera at its first beacons, before its ceiling.
    #[test]
    fn a_free_without_a_ceiling_keeps_the_mode() {
        let mut camera = chase();
        let set = (camera.height, camera.distance);
        camera.apply(CameraEvent::Free);
        assert_eq!((camera.height, camera.distance), set);
    }

    /// A mode set under a ceiling is capped at it and leaves what the free restores.
    #[test]
    fn a_mode_set_under_a_ceiling_is_capped() {
        let mut camera = chase();
        let kept = (camera.height, camera.distance);
        camera.apply(CameraEvent::Ceiling(Fixed::ONE));
        camera.set_mode(ChaseNear, Some(Fixed::ONE));
        assert_eq!(camera.height, Fixed::ONE);
        camera.apply(CameraEvent::Free);
        assert_eq!((camera.height, camera.distance), kept);
    }

    /// Following a car under a ceiling keeps the height and distance and caps the height; one
    /// without brings them back; from ceiling to ceiling only the cap.
    #[test]
    fn following_a_car_takes_its_ceiling() {
        let mut camera = chase();
        let kept = (camera.height, camera.distance);
        camera.follow(None, Some(Fixed::ONE));
        assert_eq!(camera.height, Fixed::ONE);
        camera.follow(Some(Fixed::ONE), Some(Fixed::ZERO));
        assert_eq!(camera.height, Fixed::ZERO);
        camera.follow(Some(Fixed::ZERO), None);
        assert_eq!((camera.height, camera.distance), kept);
        camera.follow(None, None);
        assert_eq!((camera.height, camera.distance), kept);
    }
}
