// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback of the track animations (§8.4).
//!
//! An animation plays once and stops; the game no longer draws a stopped one. A `Relance Anim`
//! event at a frame within it restarts it there, which makes every shipped animation loop but
//! ROAD70's propeller (design decision D20).

use glam::Mat4;

use crate::TriMesh;

/// How an animation plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    /// Restarted at its last frame (`Relance Anim`).
    Loop,
    /// Played once, then no longer drawn.
    Once,
}

/// One animated object of a placed `.ani` animation.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatedObject {
    /// Index into [`crate::TrackScene::atlases`].
    pub atlas: usize,
    /// The object in its own frame, lit in its first pose.
    pub mesh: TriMesh,
    /// World transform per animation frame.
    pub poses: Vec<Mat4>,
    /// Playback rate: `2^speed` frames per second.
    pub frames_per_second: f32,
    /// Looping or once.
    pub playback: Playback,
    /// The sector it is drawn with; `None` for the global list, drawn regardless.
    pub sector: Option<usize>,
}

impl AnimatedObject {
    /// The animation frame shown `seconds` after the start; `None` once a single play is over.
    pub fn frame_at(&self, seconds: f32) -> Option<usize> {
        let frame = (seconds.max(0.0) * self.frames_per_second) as usize;
        match self.playback {
            Playback::Loop => frame.checked_rem(self.poses.len()),
            Playback::Once => (frame < self.poses.len()).then_some(frame),
        }
    }

    /// The world transform `seconds` after the start; `None` once it is no longer drawn.
    pub fn pose_at(&self, seconds: f32) -> Option<Mat4> {
        self.frame_at(seconds)
            .and_then(|frame| self.poses.get(frame).copied())
    }
}

/// Each animated object's play time. The game advances the global list every frame and a sector's
/// animations only while it draws that sector, so an animation that plays once is seen when the car
/// first gets there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimationClock {
    seconds: Vec<f32>,
}

impl AnimationClock {
    /// All of `objects` at their start.
    #[must_use]
    pub fn new(objects: usize) -> Self {
        Self::uniform(objects, 0.0)
    }

    /// All of `objects` at the same time: a view without sectors.
    #[must_use]
    pub fn uniform(objects: usize, seconds: f32) -> Self {
        Self {
            seconds: vec![seconds; objects],
        }
    }

    /// Advances by `dt` every object whose sector `runs`, and those without one.
    pub fn advance(&mut self, objects: &[AnimatedObject], dt: f32, runs: impl Fn(usize) -> bool) {
        for (seconds, object) in self.seconds.iter_mut().zip(objects) {
            if object.sector.is_none_or(&runs) {
                *seconds += dt;
            }
        }
    }

    /// Object `k`'s play time.
    #[must_use]
    pub fn seconds(&self, k: usize) -> f32 {
        self.seconds.get(k).copied().unwrap_or_default()
    }
}

/// Route faces of one sector whose texture mapping is animated (`.cta`).
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatedFaces {
    /// Index into [`crate::TrackScene::atlases`] (the route atlas).
    pub atlas: usize,
    /// The faces' sector: drawn with it, as part of its mesh.
    pub sector: usize,
    /// Variant 0 is the faces' own mapping, variant `1 + k` uses key `k`.
    pub variants: Vec<TriMesh>,
    /// Length of one cycle in seconds.
    pub duration: f32,
    /// `(time, variant)` in time order.
    pub steps: Vec<(f32, usize)>,
}

impl AnimatedFaces {
    /// The variant shown `seconds` after the start, looping over the duration. Before the
    /// first step the faces keep their own mapping.
    pub fn variant_at(&self, seconds: f32) -> usize {
        if self.duration <= 0.0 {
            return 0;
        }
        let t = seconds.max(0.0) % self.duration;
        self.steps
            .iter()
            .take_while(|(time, _)| *time <= t)
            .last()
            .map_or(0, |&(_, variant)| variant)
    }
}

/// Variant index of a texture-animation step key: negative keys restore the own mapping.
pub(crate) fn variant_of_key(key: i32, keys: usize) -> usize {
    usize::try_from(key)
        .ok()
        .filter(|&k| k < keys)
        .map_or(0, |k| k + 1)
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    #[test]
    fn objects_loop_at_their_frame_rate() {
        let object = object(Playback::Loop);
        assert_eq!(object.frame_at(0.0), Some(0));
        assert_eq!(object.frame_at(2.0 / 32.0 + 0.001), Some(2));
        assert_eq!(object.frame_at(5.0 / 32.0 + 0.001), Some(1));
        assert_eq!(object.pose_at(3.0 / 32.0 + 0.001).unwrap().w_axis.x, 3.0);
    }

    /// Without a restart within its frames the game stops it at its end and no longer draws it.
    #[test]
    fn objects_that_play_once_vanish_at_their_end() {
        let object = object(Playback::Once);
        assert_eq!(object.frame_at(3.0 / 32.0 + 0.001), Some(3));
        assert_eq!(object.frame_at(4.0 / 32.0 + 0.001), None);
        assert_eq!(object.pose_at(9.0), None);
    }

    /// The game advances a sector's animations only while it draws that sector; the global list
    /// always.
    #[test]
    fn animations_run_only_while_their_sector_is_drawn() {
        let objects = [
            AnimatedObject {
                sector: Some(3),
                ..object(Playback::Once)
            },
            object(Playback::Once),
        ];
        let mut clock = AnimationClock::new(objects.len());
        clock.advance(&objects, 0.5, |sector| sector != 3);
        clock.advance(&objects, 0.25, |_| true);
        assert_eq!(clock.seconds(0), 0.25);
        assert_eq!(clock.seconds(1), 0.75);
        assert_eq!(AnimationClock::uniform(2, 4.0).seconds(1), 4.0);
    }

    fn object(playback: Playback) -> AnimatedObject {
        AnimatedObject {
            atlas: 0,
            mesh: TriMesh::default(),
            poses: (0..4)
                .map(|i| Mat4::from_translation(Vec3::X * i as f32))
                .collect(),
            frames_per_second: 32.0,
            playback,
            sector: None,
        }
    }

    #[test]
    fn faces_follow_the_steps_and_loop() {
        let faces = AnimatedFaces {
            atlas: 0,
            sector: 0,
            variants: vec![TriMesh::default(); 3],
            duration: 2.0,
            steps: vec![(0.5, 1), (1.0, 2), (1.5, 0)],
        };
        assert_eq!(faces.variant_at(0.2), 0);
        assert_eq!(faces.variant_at(0.7), 1);
        assert_eq!(faces.variant_at(1.2), 2);
        assert_eq!(faces.variant_at(1.7), 0);
        assert_eq!(faces.variant_at(2.6), 1);
    }

    #[test]
    fn negative_or_unknown_keys_restore_the_mapping() {
        assert_eq!(variant_of_key(-1, 2), 0);
        assert_eq!(variant_of_key(0, 2), 1);
        assert_eq!(variant_of_key(5, 2), 0);
    }
}
