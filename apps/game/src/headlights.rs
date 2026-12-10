// SPDX-License-Identifier: GPL-3.0-or-later
//! `FOX`'s headlights: which racers' lamps burn, and where they are now.
//!
//! The original turns every lamp with the first lit racer's car, and loses count when one of
//! several goes out *(port: each lamp follows its own car)*.

use open_pod_formats::car::Car;
use open_pod_mesh::{CarPose, Headlight};

/// Whether a racer's lamp burns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lamp {
    Off,
    On,
}

/// The racers' lamps in their cars' frames, off at a race's start.
#[derive(Debug)]
pub(crate) struct Headlights(Vec<(Lamp, Headlight)>);

impl Headlights {
    /// The lamps of `cars`, by racer.
    pub(crate) fn new<'c>(cars: impl Iterator<Item = &'c Car>) -> Self {
        Self(
            cars.map(|car| (Lamp::Off, Headlight::new(&car.headlight)))
                .collect(),
        )
    }

    /// Racer `racer`'s lamp on, or off again.
    pub(crate) fn toggle(&mut self, racer: usize) {
        if let Some((lamp, _)) = self.0.get_mut(racer) {
            *lamp = match lamp {
                Lamp::Off => Lamp::On,
                Lamp::On => Lamp::Off,
            };
        }
    }

    /// The burning lamps in the world with their racers, the cars standing at `poses`, by racer.
    pub(crate) fn burning(&self, poses: impl Iterator<Item = CarPose>) -> Vec<(usize, Headlight)> {
        self.0
            .iter()
            .zip(poses)
            .enumerate()
            .filter(|(_, ((lamp, _), _))| *lamp == Lamp::On)
            .map(|(racer, ((_, light), pose))| (racer, light.carried(pose.chassis_frame())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use open_pod_formats::common::{Light, LightDiffusion, LightKind};
    use open_pod_math::{Fixed, FixedMat3, FixedVec3};
    use open_pod_mesh::WheelPose;

    use super::*;

    fn lamps(racers: usize) -> Headlights {
        let light = Headlight::new(&Light {
            kind: LightKind::Cone,
            position: FixedVec3::ZERO,
            rotation: FixedMat3::IDENTITY,
            radius: Fixed::from_f32(10.0),
            intensity: Fixed::from_raw(4000),
            diffusion: LightDiffusion::None,
            angle: Fixed::from_f32(1.0),
        });
        Headlights(vec![(Lamp::Off, light); racers])
    }

    fn pose(x: f32) -> CarPose {
        CarPose {
            chassis: [x, 0.0, 0.0],
            rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            wheels: [WheelPose::default(); 4],
            shadow: None,
        }
    }

    /// Two lamps on, the first off again: the second still burns, on its own car.
    #[test]
    fn each_lamp_stays_with_its_car() {
        let poses = || [pose(0.0), pose(50.0), pose(100.0)].into_iter();
        let mut lights = lamps(3);
        assert_eq!(lights.burning(poses()).len(), 0);

        lights.toggle(0);
        lights.toggle(2);
        assert_eq!(lights.burning(poses()).len(), 2);

        lights.toggle(0);
        let left = lights.burning(poses());
        assert_eq!(left.len(), 1);
        assert_eq!((left[0].0, left[0].1.position.x), (2, 100.0));
        lights.toggle(7);
    }
}
