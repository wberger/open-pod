// SPDX-License-Identifier: GPL-3.0-or-later
//! The track animations' parts and their poses. Which frame each placement shows, and
//! whether it is drawn, is up to the game's playback (`open_pod_physics::AnimationPlayer`).

use glam::Mat4;
use open_pod_formats::track::AnimationFrame;

use crate::{TriMesh, coords};

/// One animated object of a placed `.ani` animation.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatedObject {
    /// Index into [`crate::TrackScene::atlases`].
    pub atlas: usize,
    /// The object in its own frame, lit in its first pose.
    pub mesh: TriMesh,
    /// Its corners, relit in each pose as the view moves.
    pub lit: crate::ViewLit,
    /// World transform per animation frame.
    pub poses: Vec<Mat4>,
    /// Its placement's number ([`open_pod_formats::track::Animations::numbered`]).
    pub placement: usize,
    /// The sector it is drawn with; `None` for the global list, drawn regardless.
    pub sector: Option<usize>,
}

impl AnimatedObject {
    /// The world transform where its placement shows (the last pose past the end).
    #[must_use]
    pub fn pose(&self, shown: AnimationFrame) -> Mat4 {
        let pose = (self.poses.get(shown.frame))
            .or(self.poses.last())
            .copied()
            .unwrap_or(Mat4::IDENTITY);
        Mat4::from_translation(coords::to_render(shown.offset)) * pose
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

    /// A moved placement carries its parts along; past the end the last pose stays.
    #[test]
    fn poses_follow_frame_and_offset() {
        use open_pod_math::{Fixed, FixedVec3};

        let object = AnimatedObject {
            atlas: 0,
            mesh: TriMesh::default(),
            lit: crate::ViewLit::new(crate::light::RenderProfile::Software),
            poses: (0..4)
                .map(|i| Mat4::from_translation(Vec3::X * i as f32))
                .collect(),
            placement: 0,
            sector: None,
        };
        let at = |frame, offset| AnimationFrame { frame, offset };
        assert_eq!(object.pose(at(2, FixedVec3::ZERO)).w_axis.x, 2.0);
        assert_eq!(object.pose(at(9, FixedVec3::ZERO)).w_axis.x, 3.0);
        let up = FixedVec3::new(Fixed::ZERO, Fixed::ZERO, Fixed::from_int(5));
        // POD's Z is the renderer's Y.
        assert_eq!(object.pose(at(1, up)).w_axis.y, 5.0);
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
