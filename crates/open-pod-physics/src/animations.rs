// SPDX-License-Identifier: GPL-3.0-or-later
//! The track animations' playback: which placed animation runs, at which frame, moved how far.
//!
//! Each placement is an instance. A running one advances `2^speed` frames a second, while its
//! list runs (the global list always, a sector's while it is drawn); at its end it stops and is
//! no longer drawn. At its frames it runs the track's event chains, which restart, stop, freeze or
//! move it or other instances. Every shipped placement restarts itself at its last frame, so it
//! loops.
//!
//! ```text
//!   advance ─► per running, unfrozen instance:
//!     acc += dt; n = whole frames due
//!     frame + n > last?  yes: events ≤ last − 1, stop, events ≤ last
//!                        no:  events ≤ frame, frame += n
//! ```
//!
//! The player keeps its own chains and [`ScriptState`], of the track it plays (the shown one):
//! what is drawn differs per machine, so the animations stay out of the network race's lockstep,
//! and nothing of theirs reaches the race.

use open_pod_formats::track::{AnimationFrame, AnimationMotion, AnimationStart, Track};
use open_pod_math::FixedVec3;

use crate::script::{Action, AnimationEvent, AnimationTarget, Script, ScriptState};

/// One second in the accumulator's 16.16 fixed point.
const SECOND: f32 = 65536.0;
/// The accumulator's fraction bits: `2^speed` frames a second leave `16 − speed` per frame.
const FRACTION_BITS: i32 = 16;

/// Whether an instance plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Play {
    /// Advancing (unless frozen) and drawn.
    Running,
    /// Neither: not started yet, or at its end.
    Stopped,
}

/// The wrong-way sign plays per view, apart from the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Track,
    Sign,
}

/// A placed animation.
#[derive(Clone, Debug)]
struct Instance {
    role: Role,
    /// The list: 0 global, `1 + s` sector `s`'s.
    list: usize,
    last: i32,
    /// Frames a second: `2^speed`.
    speed: i32,
    /// `(frame, event)` in file order; a frame beyond the last is −1, due at once.
    events: Vec<(i32, Option<usize>)>,
    play: Play,
    motion: AnimationMotion,
    frame: i32,
    /// Time towards the next frame, 16.16 seconds.
    acc: u32,
    /// The first event not yet run; `None` past the end.
    cursor: Option<usize>,
    /// How far `Deplace Anim` moved it.
    offset: FixedVec3,
}

impl Instance {
    /// Back to the first frame and the first event.
    fn reset(&mut self) {
        self.frame = 0;
        self.acc = 0;
        self.cursor = (!self.events.is_empty()).then_some(0);
    }

    /// Running, unless past its end.
    fn start(&mut self) {
        if self.frame <= self.last {
            self.play = Play::Running;
        }
    }
}

/// The track's placed animations as they play.
#[derive(Clone, Debug)]
pub struct AnimationPlayer {
    /// By placement number ([`open_pod_formats::track::Animations::numbered`]).
    instances: Vec<Instance>,
    /// The chains the placements run.
    script: Script,
    state: ScriptState,
}

impl AnimationPlayer {
    /// The track's placements as the loader leaves them: those marked to start
    /// running, at frame 0.
    #[must_use]
    pub fn new(track: &Track) -> Self {
        let script = Script::new(track);
        let mut player = Self {
            instances: Vec::new(),
            state: ScriptState::new(&script),
            script,
        };
        let Some(animations) = &track.animations else {
            return player;
        };
        for (list, placement) in animations.numbered() {
            let file = &animations.files[placement.descriptor];
            let last = file.frame_count.max(1) - 1;
            let role = if file.is_wrong_way() {
                Role::Sign
            } else {
                Role::Track
            };
            let events = (placement.frame_events.iter())
                .map(|e| (if e.frame > last { -1 } else { e.frame }, e.event))
                .collect();
            let mut instance = Instance {
                role,
                list,
                last,
                speed: placement.speed.clamp(0, FRACTION_BITS),
                events,
                play: Play::Stopped,
                motion: placement.motion,
                frame: 0,
                acc: 0,
                cursor: None,
                offset: FixedVec3::ZERO,
            };
            instance.reset();
            if placement.start == AnimationStart::Running && role == Role::Track {
                instance.start();
            }
            player.instances.push(instance);
        }
        player
    }

    /// The game's update after a frame of `dt` seconds: every running, unfrozen
    /// instance of the global list, and of the sectors that `runs`.
    pub fn advance(&mut self, dt: f32, runs: impl Fn(usize) -> bool) {
        let dt = (dt.max(0.0) * SECOND).round() as u32;
        for k in 0..self.instances.len() {
            let instance = &self.instances[k];
            let listed = instance.list.checked_sub(1).is_none_or(&runs);
            if instance.role == Role::Track
                && instance.play == Play::Running
                && instance.motion == AnimationMotion::Advancing
                && listed
            {
                self.update(k, dt);
            }
        }
    }

    /// Placement `k` (by its number), if drawn: its frame and how far it was moved.
    #[must_use]
    pub fn shown(&self, k: usize) -> Option<AnimationFrame> {
        let instance = self.instances.get(k)?;
        let frame = usize::try_from(instance.frame).ok()?;
        (instance.play == Play::Running).then_some(AnimationFrame {
            frame,
            offset: instance.offset,
        })
    }

    /// One instance's update: its frames due, its events, its end.
    fn update(&mut self, k: usize, dt: u32) {
        let instance = &mut self.instances[k];
        let shift = FRACTION_BITS - instance.speed;
        instance.acc = instance.acc.wrapping_add(dt);
        let frames = (instance.acc >> shift) as i32;
        instance.acc &= (1 << shift) - 1;
        if frames == 0 {
            return;
        }

        let (frame, last) = (instance.frame, instance.last);
        if frame + frames > last {
            // The events up to the end, the stop, then those of the last frame: where a restart
            // makes it loop. That last walk's cursor is not kept.
            self.run_events(k, last - 1);
            self.instances[k].play = Play::Stopped;
            if let Some(cursor) = self.instances[k].cursor {
                self.walk(k, cursor, last);
            }
        } else {
            self.run_events(k, frame);
            self.instances[k].frame += frames;
        }
    }

    /// The events due by `frame` from the cursor, which then points at the first not due.
    fn run_events(&mut self, k: usize, frame: i32) {
        if let Some(cursor) = self.instances[k].cursor {
            self.instances[k].cursor = self.walk(k, cursor, frame);
        }
    }

    /// Runs the chains from `from` on while due by `frame`; the first not due.
    fn walk(&mut self, k: usize, from: usize, frame: i32) -> Option<usize> {
        let mut at = from;
        while let Some(&(due, event)) = self.instances[k].events.get(at) {
            if frame < due {
                return Some(at);
            }
            if let Some(event) = event {
                for action in self.script.animation_event(event, &mut self.state) {
                    if let Action::Animation(event) = action {
                        self.apply(k, event);
                    }
                }
            }
            at += 1;
        }
        None
    }

    /// An animation event run by instance `k`.
    fn apply(&mut self, k: usize, event: AnimationEvent) {
        let own = &mut self.instances[k];
        match event {
            AnimationEvent::Restart => {
                own.reset();
                own.start();
            }
            AnimationEvent::Reinit => {
                own.reset();
                own.play = Play::Stopped;
            }
            AnimationEvent::Stop => own.play = Play::Stopped,
            AnimationEvent::Freeze => own.motion = AnimationMotion::Frozen,
            AnimationEvent::Shift(step) => own.offset += step,
            AnimationEvent::Launch(target) => {
                if let Some(other) = self.target(target) {
                    other.start();
                    other.motion = AnimationMotion::Advancing;
                }
            }
            AnimationEvent::Fix(target) => {
                if let Some(other) = self.target(target) {
                    other.motion = AnimationMotion::Frozen;
                }
            }
            AnimationEvent::Halt(target) => {
                if let Some(other) = self.target(target) {
                    other.play = Play::Stopped;
                }
            }
        }
    }

    fn target(&mut self, AnimationTarget(k): AnimationTarget) -> Option<&mut Instance> {
        self.instances.get_mut(k)
    }
}

#[cfg(test)]
mod tests {
    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::AssetVariant;
    use open_pod_math::Fixed;

    use super::*;

    /// A 30 Hz frame.
    const FRAME: f32 = 1.0 / 30.0;

    fn load(id: &str) -> Option<Track> {
        let data = GameData::new(DirSource::new(locate_data_dir(None)?));
        let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
        data.load_track(tracks.iter().find(|t| t.id == id)?).ok()
    }

    fn play(track: &Track, seconds: f32) -> AnimationPlayer {
        let mut player = AnimationPlayer::new(track);
        for _ in 0..(seconds / FRAME) as usize {
            player.advance(FRAME, |_| true);
        }
        player
    }

    /// Each placement restarts itself at its last frame.
    #[test]
    fn shipped_animations_loop() {
        let Some(track) = load("MEGAPOL") else {
            eprintln!("no game data: skipped");
            return;
        };
        let player = play(&track, 60.0);
        let track_instances = player.instances.iter().filter(|i| i.role == Role::Track);
        assert!(track_instances.clone().count() > 0);
        for (k, instance) in track_instances.enumerate() {
            assert_eq!(instance.play, Play::Running, "instance {k}");
        }
    }

    /// Its restart lies beyond its frames: it fires at once, and the propeller plays once,
    /// 59 frames at 32 a second.
    #[test]
    fn road70s_propeller_plays_once() {
        let Some(track) = load("ROAD70") else {
            return;
        };
        let animations = track.animations.as_ref().expect("animations");
        let propeller = (animations.placements.iter().flatten())
            .position(|p| {
                animations.files[p.descriptor]
                    .file
                    .eq_ignore_ascii_case("Helice.ani")
            })
            .expect("propeller");
        assert!(play(&track, 1.0).shown(propeller).is_some());
        assert!(play(&track, 2.0).shown(propeller).is_none());
    }

    /// A sector's animations stand still while it is not drawn, a frozen one while drawn.
    #[test]
    fn hidden_and_frozen_animations_stand_still() {
        let Some(track) = load("MEGAPOL") else {
            return;
        };
        let mut player = AnimationPlayer::new(&track);
        let k = (player.instances.iter())
            .position(|i| i.list > 0 && i.play == Play::Running)
            .expect("a sector's animation");
        for _ in 0..30 {
            player.advance(FRAME, |_| false);
        }
        assert_eq!(
            player.shown(k),
            Some(AnimationFrame {
                frame: 0,
                offset: FixedVec3::ZERO
            })
        );

        player.instances[k].motion = AnimationMotion::Frozen;
        player.advance(1.0, |_| true);
        assert_eq!(
            player.shown(k),
            Some(AnimationFrame {
                frame: 0,
                offset: FixedVec3::ZERO
            })
        );
        player.instances[k].motion = AnimationMotion::Advancing;
        player.advance(FRAME, |_| true);
        assert!(player.shown(k).is_some_and(|shown| shown.frame > 0));
    }

    /// The events a chain runs: on itself, or on a target.
    #[test]
    fn events_drive_instances() {
        let Some(track) = load("MEGAPOL") else {
            return;
        };
        let mut player = AnimationPlayer::new(&track);
        // MEGAPOL's ship: the global list's second placement, after the wrong-way sign.
        let k = 1;
        let target = AnimationTarget(k);

        player.apply(k, AnimationEvent::Halt(target));
        assert_eq!(player.shown(k), None);
        player.apply(k, AnimationEvent::Launch(target));
        assert!(player.shown(k).is_some());

        let step = FixedVec3::new(Fixed::from_int(2), Fixed::ZERO, Fixed::ZERO);
        player.apply(k, AnimationEvent::Shift(step));
        player.apply(k, AnimationEvent::Shift(step));
        assert_eq!(player.shown(k).map(|shown| shown.offset), Some(step + step));

        player.apply(k, AnimationEvent::Reinit);
        assert_eq!(player.shown(k), None);
        player.apply(k, AnimationEvent::Restart);
        assert_eq!(player.shown(k).map(|shown| shown.frame), Some(0));
    }
}
