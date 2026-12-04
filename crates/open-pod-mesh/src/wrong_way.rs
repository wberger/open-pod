// SPDX-License-Identifier: GPL-3.0-or-later
//! The wrong-way sign (`wrongway.ani`): a track animation the game plays per view, in the eye's
//! space, while that view's car drives the wrong way.
//!
//! ```text
//!  frames  0 ──── in ────▶ 30 ◀──── loop ────▶ 69 ──── out ────▶ 98
//!          wrong way: start      while wrong: back to 30     right way: from 69, then gone
//! ```

use glam::{Mat4, Vec3};

use crate::coords::from_pod_f32;
use crate::light::{self, ObjectLight};
use crate::light_source::{self, LightSource};
use crate::{Rgba, TriMesh};

/// Where the sign stands in the eye's space, POD units: before the eye and below its line alone,
/// above it in split screen.
const ALONE_PLACE: [f32; 3] = [0.0, -16.0, -85.0];
/// The game's split place is 25 high, in views it squashes to half their vertical scale
/// (`ky = kx/2` at 640×240). *Port:* the views keep square pixels, so half the height puts the sign
/// where the game shows it, in the view's upper third.
const SPLIT_PLACE: [f32; 3] = [0.0, 12.5, -65.0];

/// The view the sign is placed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignPlace {
    /// A view of the screen's height: alone, or side by side (the port's).
    Alone,
    /// Half the screen's height: top and bottom.
    Split,
}

impl SignPlace {
    /// Where the sign stands in the eye's space, POD units.
    const fn offset(self) -> [f32; 3] {
        match self {
            Self::Alone => ALONE_PLACE,
            Self::Split => SPLIT_PLACE,
        }
    }
}

/// One part of the sign: its mesh, and its pose per frame in the sign's space.
#[derive(Clone, Debug, PartialEq)]
pub struct SignPart {
    /// Index into [`crate::TrackScene::atlases`].
    pub atlas: usize,
    /// The part in its own frame, lit in its first pose.
    pub mesh: TriMesh,
    /// The sign-space transform per frame.
    pub poses: Vec<Mat4>,
}

/// The sign's frames and rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignTiming {
    /// Frames a second: `2^speed`.
    pub frames_per_second: u32,
    /// Where a loop starts again.
    pub loop_start: usize,
    /// Where a loop ends, and the way out starts.
    pub loop_end: usize,
    /// The last frame.
    pub last: usize,
}

/// What lights the sign: the track's object light and its list's lights.
#[derive(Clone, Debug, PartialEq)]
pub struct SignLight {
    /// Ambient and highlight.
    pub object: ObjectLight,
    /// The light sources, in the sign's space.
    pub lights: Vec<LightSource>,
}

/// The track's wrong-way sign.
#[derive(Clone, Debug, PartialEq)]
pub struct WrongWaySign {
    /// Its parts, in the order the game draws them.
    pub parts: Vec<SignPart>,
    /// Its frames.
    pub timing: SignTiming,
    /// Its light.
    pub light: SignLight,
}

impl WrongWaySign {
    /// Part `part`'s vertex colours in frame `frame` at `place` ([`light::sign_color`]). The game
    /// relights the sign at every draw in its pose, where the sign's eye sees it: at the origin
    /// of the sign's space.
    #[must_use]
    pub fn colors(&self, part: usize, frame: usize, place: SignPlace) -> Vec<Rgba> {
        let Some(part) = self.parts.get(part) else {
            return Vec::new();
        };
        let Some(&pose) = part.poses.get(frame) else {
            return Vec::new();
        };
        let placed = Mat4::from_translation(from_pod_f32(place.offset())) * pose;
        let corners = part.mesh.positions.iter().zip(&part.mesh.normals);
        corners
            .map(|(&position, &normal)| {
                let at = placed.transform_point3(position);
                let normal = placed.transform_vector3(normal).normalize_or_zero();
                let index = self.light.object.highlight(normal, at.normalize_or_zero())
                    + light_source::sum_at(&self.light.lights, at);
                light::sign_color(index)
            })
            .collect()
    }
}

/// The renderer-space transform from the sign's space to the world for an eye: the game draws the
/// sign with its own camera (right −X, up Y, forward −Z) in place of the view's, so a sign
/// point `p` lands at `eye − right·p.x + up·p.y − forward·p.z` (POD axes). The eye's axes are in
/// renderer space.
#[must_use]
pub fn sign_frame(eye: Vec3, [right, up, forward]: [Vec3; 3], place: SignPlace) -> Mat4 {
    // A renderer point q is POD (q.x, −q.z, q.y).
    let eye_space = Mat4::from_cols(
        (-right).extend(0.0),
        (-forward).extend(0.0),
        (-up).extend(0.0),
        eye.extend(1.0),
    );
    eye_space * Mat4::from_translation(from_pod_f32(place.offset()))
}

/// The car's heading, as the wrong-way counter has it (≥ 6: wrong).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Heading {
    /// The right way.
    #[default]
    Right,
    /// The wrong way.
    Wrong,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Play {
    #[default]
    Stopped,
    Running,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Out {
    #[default]
    No,
    Playing,
}

/// A view's sign (the instance state it keeps per view).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SignPlayer {
    frame: usize,
    /// Seconds not yet a frame.
    pending: f32,
    play: Play,
    /// The heading last time.
    last: Heading,
    out: Out,
    /// The frames the last update advanced.
    step: usize,
}

impl SignPlayer {
    /// The frame to draw for `heading`, if any, then the time on by `dt` seconds.
    pub fn frame(&mut self, timing: SignTiming, heading: Heading, dt: f32) -> Option<usize> {
        self.turn(timing, heading);
        let shown = (self.play == Play::Running).then_some(self.frame);
        self.advance(timing, dt);
        shown
    }

    /// Starts, loops or leads out.
    fn turn(&mut self, timing: SignTiming, heading: Heading) {
        match heading {
            Heading::Right => {
                // Turned right: out from the loop's end.
                if self.last == Heading::Wrong {
                    self.frame = timing.loop_end;
                    self.out = Out::Playing;
                }
                // Stopped and back to the start one step before the end.
                if self.play == Play::Running && timing.last.saturating_sub(self.step) <= self.frame
                {
                    self.reset();
                }
            }
            Heading::Wrong => {
                // *Port:* the way out ended while wrong again; the original then never starts
                // the sign again (its way out stays set).
                if self.out == Out::Playing && self.play == Play::Stopped {
                    self.reset();
                }
                if self.out == Out::No {
                    match self.play {
                        Play::Running => {
                            if timing.loop_end.saturating_sub(self.step) < self.frame {
                                self.frame = timing.loop_start;
                            }
                        }
                        Play::Stopped => {
                            self.pending = 0.0;
                            self.play = Play::Running;
                        }
                    }
                }
            }
        }
        self.last = heading;
    }

    /// Stopped at frame 0.
    fn reset(&mut self) {
        self.play = Play::Stopped;
        self.frame = 0;
        self.pending = 0.0;
        self.out = Out::No;
    }

    /// Whole frames at the rate; past the last, stopped.
    fn advance(&mut self, timing: SignTiming, dt: f32) {
        if self.play == Play::Stopped {
            return;
        }
        let rate = timing.frames_per_second as f32;
        self.pending += dt;
        let n = (self.pending * rate) as usize;
        self.pending -= n as f32 / rate;
        if n == 0 {
            return;
        }
        if self.frame + n > timing.last {
            self.play = Play::Stopped;
        } else {
            self.frame += n;
            self.step = n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMING: SignTiming = SignTiming {
        frames_per_second: 32,
        loop_start: 30,
        loop_end: 69,
        last: 98,
    };
    /// One frame of the sign a step.
    const STEP: f32 = 1.0 / 32.0;

    fn run(player: &mut SignPlayer, heading: Heading, steps: usize) -> Vec<Option<usize>> {
        (0..steps)
            .map(|_| player.frame(TIMING, heading, STEP))
            .collect()
    }

    /// Wrong: in from 0, then round the loop. Right: out from 69 to the end, then gone.
    #[test]
    fn the_sign_plays_in_loops_and_plays_out() {
        let mut player = SignPlayer::default();
        assert_eq!(run(&mut player, Heading::Right, 3), [None; 3]);

        let shown = run(&mut player, Heading::Wrong, 120);
        assert_eq!(shown[..3], [Some(0), Some(1), Some(2)]);
        assert_eq!(shown[68], Some(68));
        // 69 is the loop's end: back to 30.
        assert_eq!(shown[69], Some(30));
        let frames: Vec<usize> = shown.iter().flatten().copied().collect();
        assert!(
            frames[69..].iter().all(|f| (30..69).contains(f)),
            "{frames:?}"
        );

        let out = run(&mut player, Heading::Right, 40);
        assert_eq!(out[0], Some(69));
        assert_eq!(out[1], Some(70));
        // Gone a step before the last frame, then stopped.
        let last = out.iter().rposition(Option::is_some).unwrap();
        assert_eq!(out[last], Some(96));
        assert!(out[last + 1..].iter().all(Option::is_none));

        // And in again from 0.
        assert_eq!(run(&mut player, Heading::Wrong, 1), [Some(0)]);
    }

    /// Wrong again while going out: the way out finishes, then the sign starts again.
    #[test]
    fn wrong_again_while_going_out_starts_over() {
        let mut player = SignPlayer::default();
        run(&mut player, Heading::Wrong, 50);
        run(&mut player, Heading::Right, 1);
        let shown = run(&mut player, Heading::Wrong, 40);
        // The way out goes on to its last frame, then the sign starts over from 0.
        assert_eq!(shown[0], Some(70));
        let end = shown.iter().position(|&f| f == Some(TIMING.last)).unwrap();
        assert_eq!(shown[end + 1], Some(0));
    }

    /// A part facing up in one frame, so it reflects the view from above into the light, and
    /// sideways in the next: relit in each pose, from the eye at the sign space's origin, α 144.
    #[test]
    fn the_sign_is_relit_in_each_pose() {
        let mesh = TriMesh {
            positions: vec![Vec3::ZERO; 3],
            normals: vec![Vec3::Y; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            colors: vec![[255; 4]; 3],
            indices: vec![0, 1, 2],
        };
        let quarter_turn = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let sign = WrongWaySign {
            parts: vec![SignPart {
                atlas: 0,
                mesh,
                poses: vec![Mat4::IDENTITY, quarter_turn],
            }],
            timing: TIMING,
            light: SignLight {
                object: ObjectLight::typical(),
                lights: Vec::new(),
            },
        };
        let facing = sign.colors(0, 0, SignPlace::Alone);
        let away = sign.colors(0, 1, SignPlace::Alone);
        assert!(facing[0][0] > away[0][0], "{facing:?} {away:?}");
        assert!(
            facing
                .iter()
                .chain(&away)
                .all(|c| c[3] == light::SIGN_ALPHA)
        );
    }

    /// Alone the sign stands 85 ahead and 16 below the eye; in split screen 65 ahead, 12.5
    /// above.
    #[test]
    fn the_sign_stands_before_the_eye() {
        let eye = Vec3::new(10.0, 5.0, 3.0);
        let axes = [Vec3::X, Vec3::Y, Vec3::NEG_Z];
        let at = |place| sign_frame(eye, axes, place).transform_point3(Vec3::ZERO);
        let ahead = |p: Vec3| ((p - eye).dot(Vec3::NEG_Z), (p - eye).dot(Vec3::Y));
        assert_eq!(ahead(at(SignPlace::Alone)), (85.0, -16.0));
        assert_eq!(ahead(at(SignPlace::Split)), (65.0, 12.5));
    }
}
