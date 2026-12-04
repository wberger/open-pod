// SPDX-License-Identifier: GPL-3.0-or-later
//! Time Attack ghosts (§5): the run recorded at 10 frames a second, and a recorded run played back
//! between its frames.
//!
//! ```text
//! record   every tick: time += DT; past 0.1 s a frame: time, wheels, place
//! replay   cursor += DT; the frames around it; each key blended linearly
//! ```

use open_pod_formats::sequence::{
    Channel, ChannelKind, INFO_VERSION, Info, Key, NO_CHANNEL, Racer, Sequence, Times,
    TransformKey, WheelsKey,
};
use open_pod_math::{Fixed, FixedVec3};

use crate::car::{Car, WHEELS};

/// A frame every 0.1 s of race time.
pub const FRAME_STEP: Fixed = Fixed::from_raw(0x1999);
/// The racer recorded: the player.
const RACER: i32 = 0;
/// The channels the game records for one racer: time, then its wheels and place.
const TIME_CHANNEL: usize = 0;
const WHEELS_CHANNEL: usize = 1;
const TRANSFORM_CHANNEL: usize = 2;
/// The info's unknown word and skip counts, as the game's files have them.
const UNKNOWN: i32 = -1;
const SKIPPED: i32 = 1;

/// A car's frame: its place and wheels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GhostFrame {
    /// Where the car is.
    pub place: TransformKey,
    /// Its wheels.
    pub wheels: WheelsKey,
}

impl GhostFrame {
    /// A car's frame; `spin` is its wheels' turn, which the caller keeps.
    #[must_use]
    pub fn of(car: &Car, spin: Fixed) -> Self {
        Self {
            place: TransformKey {
                position: car.pos,
                x: car.rot[0],
                y: car.rot[1],
            },
            wheels: WheelsKey {
                spin,
                steer: car.parts[0].steer,
                travel: std::array::from_fn(|i| car.parts[i].offset.z),
            },
        }
    }
}

/// The run being recorded.
#[derive(Clone, Debug)]
pub struct GhostRecorder {
    sequence: Sequence,
    /// Race time not yet in a frame's step, and since the last frame.
    pending: Fixed,
    since_frame: Fixed,
    /// The time channel: the sum of the frames' steps.
    clock: Fixed,
    /// Before the line.
    pre_start: Fixed,
}

impl GhostRecorder {
    /// A recording of one racer: its car's file stem and its name.
    #[must_use]
    pub fn new(car: &str, name: &str, track: u32) -> Self {
        let channels = vec![
            Channel {
                kind: ChannelKind::Time,
                racer: None,
            },
            Channel {
                kind: ChannelKind::Wheels,
                racer: Some(RACER),
            },
            Channel {
                kind: ChannelKind::Transform,
                racer: Some(RACER),
            },
        ];
        let info = Info {
            version: INFO_VERSION,
            track,
            duration: Fixed::ZERO,
            unknown: UNKNOWN,
            delta_channel: NO_CHANNEL,
            time_channel: TIME_CHANNEL as i32,
            skip_globals: SKIPPED,
            skip_racers: SKIPPED,
            times: None,
            globals: vec![(ChannelKind::Time, TIME_CHANNEL as i32)],
            racers: vec![Racer {
                index: RACER,
                car: car.to_ascii_lowercase(),
                name: name.to_owned(),
                stamp: [0; 7],
                masked: [0; 8],
                settings: [0; 6],
                channels: vec![
                    (ChannelKind::Wheels, WHEELS_CHANNEL as i32),
                    (ChannelKind::Transform, TRANSFORM_CHANNEL as i32),
                ],
            }],
        };
        Self {
            sequence: Sequence::new(channels, info),
            pending: Fixed::ZERO,
            since_frame: Fixed::ZERO,
            clock: Fixed::ZERO,
            pre_start: Fixed::ZERO,
        }
    }

    /// A tick of `dt`: before the line (lap 0) it adds to the pre-start time; past 0.1 s
    /// since the last frame it writes one, the steps over carried on.
    pub fn tick(&mut self, frame: &GhostFrame, lap: u8, dt: Fixed) {
        if lap == 0 {
            self.pre_start += dt;
        }
        self.pending += dt;
        self.since_frame += dt;
        if self.pending < FRAME_STEP {
            return;
        }
        self.clock += self.since_frame;
        self.sequence.push_frame(&[
            Key::Time(self.clock),
            Key::Wheels(frame.wheels),
            Key::Transform(frame.place),
        ]);
        while self.pending >= FRAME_STEP {
            self.pending -= FRAME_STEP;
        }
        self.since_frame = Fixed::ZERO;
    }

    /// The recording with the run's times: `laps[0]` is the pre-start time.
    #[must_use]
    pub fn finish(mut self, mut times: Times) -> Sequence {
        times.laps[0] = self.pre_start;
        self.sequence.info.times = Some(times);
        self.sequence.info.duration = self.clock;
        self.sequence
    }
}

/// Why a sequence is no ghost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhostError {
    /// Not the info's version 3 (−14).
    Version,
    /// No time, wheels or place channel for a racer.
    Channels,
}

/// A recorded run played back.
#[derive(Clone, Debug)]
pub struct GhostReplay {
    sequence: Sequence,
    time: usize,
    wheels: usize,
    place: usize,
    cursor: Fixed,
    /// The frame at or before the cursor, kept to search on from.
    at: usize,
}

impl GhostReplay {
    /// The first racer of a sequence.
    pub fn new(sequence: Sequence) -> Result<Self, GhostError> {
        if sequence.info.version != INFO_VERSION {
            return Err(GhostError::Version);
        }
        let racer = sequence.info.racers.first().map(|r| r.index);
        let time = sequence.channel(ChannelKind::Time, None);
        let wheels = sequence.channel(ChannelKind::Wheels, racer);
        let place = sequence.channel(ChannelKind::Transform, racer);
        let (Some(time), Some(wheels), Some(place)) = (time, wheels, place) else {
            return Err(GhostError::Channels);
        };
        if sequence.frame_count() == 0 {
            return Err(GhostError::Channels);
        }
        let mut replay = Self {
            sequence,
            time,
            wheels,
            place,
            cursor: Fixed::ZERO,
            at: 0,
        };
        replay.rewind();
        Ok(replay)
    }

    /// The recording.
    #[must_use]
    pub fn sequence(&self) -> &Sequence {
        &self.sequence
    }

    /// Back to where the run crossed the line, its pre-start time: the ghost starts there, not on
    /// the grid.
    pub fn rewind(&mut self) {
        self.cursor = self
            .sequence
            .info
            .times
            .map_or(Fixed::ZERO, |times| times.laps[0]);
        self.at = 0;
    }

    fn frame_time(&self, frame: usize) -> Fixed {
        self.sequence.time(frame, self.time).unwrap_or_default()
    }

    fn frame(&self, frame: usize) -> GhostFrame {
        GhostFrame {
            place: self
                .sequence
                .transform(frame, self.place)
                .unwrap_or_default(),
            wheels: self.sequence.wheels(frame, self.wheels).unwrap_or_default(),
        }
    }

    /// Moves on by `dt`, to the recording's end at most, and gives the frame there: the two
    /// frames around the cursor blended.
    pub fn advance(&mut self, dt: Fixed) -> GhostFrame {
        let last = self.sequence.frame_count() - 1;
        self.cursor = (self.cursor + dt).min(self.frame_time(last));
        while self.at < last && self.frame_time(self.at + 1) <= self.cursor {
            self.at += 1;
        }
        let (a, b) = (self.at, (self.at + 1).min(last));
        let (ta, tb) = (self.frame_time(a), self.frame_time(b));
        if tb <= ta || self.cursor <= ta {
            return self.frame(a);
        }
        let t = (self.cursor - ta) / (tb - ta);
        blend(&self.frame(a), &self.frame(b), t)
    }
}

fn lerp(a: Fixed, b: Fixed, t: Fixed) -> Fixed {
    a + (b - a) * t
}

fn lerp_vec(a: FixedVec3, b: FixedVec3, t: Fixed) -> FixedVec3 {
    a + (b - a).scale(t)
}

/// A row blended: linearly, then to unit length and scaled to the blend of the two rows' lengths.
fn blend_row(a: FixedVec3, b: FixedVec3, t: Fixed) -> FixedVec3 {
    let mut row = lerp_vec(a, b, t);
    let _ = row.normalize_len();
    row.scale(lerp(a.length(), b.length(), t))
}

/// Two frames blended: the position and every wheel value linearly, the rows as [`blend_row`].
fn blend(a: &GhostFrame, b: &GhostFrame, t: Fixed) -> GhostFrame {
    GhostFrame {
        place: TransformKey {
            position: lerp_vec(a.place.position, b.place.position, t),
            x: blend_row(a.place.x, b.place.x, t),
            y: blend_row(a.place.y, b.place.y, t),
        },
        wheels: WheelsKey {
            spin: lerp(a.wheels.spin, b.wheels.spin, t),
            steer: lerp(a.wheels.steer, b.wheels.steer, t),
            travel: std::array::from_fn(|i| lerp(a.wheels.travel[i], b.wheels.travel[i], t)),
        },
    }
}

impl Car {
    /// Puts the car where a ghost's frame has it: place, Z = X × Y, no motion; the front wheels
    /// steered, each wheel's travel; then its parts. Not simulated.
    pub fn place_ghost(&mut self, frame: &GhostFrame) {
        let place = frame.place;
        self.pos = place.position;
        self.rot = [place.x, place.y, place.x.cross(place.y)];
        self.vel = FixedVec3::ZERO;
        self.omega = FixedVec3::ZERO;
        for (i, part) in self.parts.iter_mut().take(WHEELS).enumerate() {
            part.offset.z = frame.wheels.travel[i];
            part.susp_vel = Fixed::ZERO;
        }
        // The front wheels, 0 and 2.
        for front in [0, 2] {
            self.parts[front].steer = frame.wheels.steer;
        }
        self.update_parts();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1/60 s.
    const TICK: Fixed = Fixed::from_raw(0x444);

    fn frame(x: i32) -> GhostFrame {
        GhostFrame {
            place: TransformKey {
                position: FixedVec3::new(Fixed::from_int(x), Fixed::ZERO, Fixed::ZERO),
                x: FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO),
                y: FixedVec3::new(Fixed::ZERO, Fixed::ONE, Fixed::ZERO),
            },
            wheels: WheelsKey {
                spin: Fixed::from_int(x),
                ..WheelsKey::default()
            },
        }
    }

    /// Ten frames a second of race time, each at its time since the start; the pre-start time
    /// counts until the line.
    #[test]
    fn a_second_records_ten_frames() {
        let mut recorder = GhostRecorder::new("AV1", "Player", 0);
        for tick in 0..60 {
            let lap = u8::from(tick >= 30);
            recorder.tick(&frame(tick), lap, TICK);
        }
        let sequence = recorder.finish(Times::default());
        assert!(
            (9..=10).contains(&sequence.frame_count()),
            "{}",
            sequence.frame_count()
        );
        let first = sequence.time(0, TIME_CHANNEL).expect("time");
        assert!(
            first >= FRAME_STEP && first < FRAME_STEP + TICK,
            "{first:?}"
        );
        let times = sequence.info.times.expect("times");
        assert_eq!(times.laps[0], Fixed::from_raw(TICK.raw() * 30));
        assert_eq!(sequence.info.racers[0].car, "av1");
        let last = sequence.frame_count() - 1;
        assert_eq!(
            sequence.info.duration,
            sequence.time(last, TIME_CHANNEL).expect("time")
        );
    }

    /// Between two frames the ghost is blended; past the last it stays there.
    #[test]
    fn the_replay_blends_between_frames() {
        let mut recorder = GhostRecorder::new("AV1", "Player", 0);
        for tick in 0..120 {
            recorder.tick(&frame(tick), 1, TICK);
        }
        let sequence = recorder.finish(Times::default());
        let t0 = sequence.time(0, TIME_CHANNEL).expect("time");
        let t1 = sequence.time(1, TIME_CHANNEL).expect("time");
        let x0 = sequence
            .transform(0, TRANSFORM_CHANNEL)
            .expect("place")
            .position
            .x;
        let x1 = sequence
            .transform(1, TRANSFORM_CHANNEL)
            .expect("place")
            .position
            .x;
        let mut replay = GhostReplay::new(sequence).expect("ghost");
        let middle = replay.advance(t0 + (t1 - t0) / Fixed::from_int(2));
        let expected = x0 + (x1 - x0) / Fixed::from_int(2);
        assert!((middle.place.position.x - expected).abs() <= Fixed::from_raw(2));
        let end = replay.advance(Fixed::from_int(100));
        let again = replay.advance(TICK);
        assert_eq!(end, again);
    }

    /// A replay starts where the run crossed the line: at its pre-start time, which ends with the
    /// tick before the line.
    #[test]
    fn the_replay_starts_at_the_line() {
        const LINE_TICK: i32 = 30;
        let mut recorder = GhostRecorder::new("AV1", "Player", 0);
        for tick in 0..120 {
            recorder.tick(&frame(tick), u8::from(tick >= LINE_TICK), TICK);
        }
        let mut replay = GhostReplay::new(recorder.finish(Times::default())).expect("ghost");
        let x = replay.advance(Fixed::ZERO).place.position.x;
        let before_line = Fixed::from_int(LINE_TICK - 1);
        assert!((x - before_line).abs() < Fixed::from_raw(0x100), "{x:?}");
    }

    #[test]
    fn only_version_three_is_a_ghost() {
        let mut sequence = GhostRecorder::new("AV1", "P", 0).finish(Times::default());
        sequence.info.version = 2;
        assert_eq!(GhostReplay::new(sequence).err(), Some(GhostError::Version));
    }
}
