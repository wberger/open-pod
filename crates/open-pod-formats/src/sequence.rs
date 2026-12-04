// SPDX-License-Identifier: GPL-3.0-or-later
//! `.seq` / `.BCH` sequences: Time Attack ghosts and the benchmark.
//!
//! ```text
//! header   magics, version 2, frames' and info's offsets, channels, frame count (−1)
//! channels kind and parameter: the racer index, or none
//! info     version 3, track, duration, the time channel, the run's times, the racers
//! frames   one key per channel each, in channel order, to the file's end
//! ```

use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::{Reader, Writer};

use crate::{FormatError, Result};

const MAGIC: [u32; 2] = [0x1234_5678, 0x7845_1236];
/// The file's version.
const FILE_VERSION: i32 = 2;
/// The info's version: ghosts need it.
pub const INFO_VERSION: i32 = 3;
/// The times block's size when present.
const TIMES_SIZE: i32 = 72;
/// A racer's channel parameter: its index.
const PLAYER_PARAMETER: i32 = 4;
const CAR_NAME_SIZE: usize = 32;
/// The racer's name block: name, date, masked total and settings.
const NAME_BLOCK_SIZE: usize = 64;
const NAME_SIZE: usize = 43;
const STAMP_SIZE: usize = 7;
const SETTINGS_SIZE: usize = 6;
/// The times kept: three laps of four sectors.
pub const TIMED_LAPS: usize = 3;
/// Sectors a lap's times keep.
pub const TIMED_SECTORS: usize = 4;
/// "No channel" in the info.
pub const NO_CHANNEL: i32 = -1;

/// What a channel holds per frame: the file's key types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    /// The time since the last frame.
    Delta,
    /// The race time of the frame.
    Time,
    /// A car's position, X and Y rows.
    Transform,
    /// A car's wheel spin, steering and four suspension travels.
    Wheels,
    /// Velocity, engine speed and gear.
    Tacho,
    /// A computer driver's attack state.
    Attack,
    /// A velocity.
    Velocity,
    /// Sounds, skids and a matrix: the benchmark's.
    Effects,
}

impl ChannelKind {
    const ALL: [Self; 8] = [
        Self::Delta,
        Self::Time,
        Self::Transform,
        Self::Wheels,
        Self::Tacho,
        Self::Attack,
        Self::Velocity,
        Self::Effects,
    ];

    fn from_raw(raw: i32) -> Result<Self> {
        usize::try_from(raw)
            .ok()
            .and_then(|k| Self::ALL.get(k).copied())
            .ok_or_else(|| FormatError::invalid("sequence channel kind", raw))
    }

    fn raw(self) -> i32 {
        Self::ALL
            .iter()
            .position(|&k| k == self)
            .unwrap_or_default() as i32
    }

    /// Bytes of a key.
    #[must_use]
    pub fn size(self) -> usize {
        match self {
            Self::Delta | Self::Time => 4,
            Self::Transform => 36,
            Self::Wheels => 24,
            Self::Tacho | Self::Attack => 20,
            Self::Velocity => 12,
            Self::Effects => 292,
        }
    }
}

/// A channel: its kind and, per racer, the racer's index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    /// What it holds.
    pub kind: ChannelKind,
    /// The racer's index, for a racer's channel.
    pub racer: Option<i32>,
}

/// The run's times: the pre-start time, laps and splits, and the total; 0 when the run did not
/// finish.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times {
    /// The run's time from the line; 0 unfinished.
    pub total: Fixed,
    /// Before the line, then laps 1 to 3.
    pub laps: [Fixed; 1 + TIMED_LAPS],
    /// Each lap's sector times.
    pub splits: [[Fixed; TIMED_SECTORS]; TIMED_LAPS],
}

/// A racer of the info: its car, name and channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Racer {
    /// Its index in the race.
    pub index: i32,
    /// The car's file stem: `av1`.
    pub car: String,
    /// The driver's name.
    pub name: String,
    /// The rest of the name block, kept as read: date, masked total, masked settings.
    pub stamp: [u8; STAMP_SIZE],
    /// The masked total and its check.
    pub masked: [u8; NAME_BLOCK_SIZE - NAME_SIZE - STAMP_SIZE - SETTINGS_SIZE],
    /// The masked car settings.
    pub settings: [u8; SETTINGS_SIZE],
    /// Its channels: kind and place in the frame's channels.
    pub channels: Vec<(ChannelKind, i32)>,
}

/// The sequence's info block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// [`INFO_VERSION`] for a ghost.
    pub version: i32,
    /// The track, as the game numbers it.
    pub track: u32,
    /// From the first frame's time to the last.
    pub duration: Fixed,
    /// −1 in the game's files.
    pub unknown: i32,
    /// The delta channel's place, or [`NO_CHANNEL`].
    pub delta_channel: i32,
    /// The time channel's place.
    pub time_channel: i32,
    /// 1 in the game's files.
    pub skip_globals: i32,
    /// 1 in the game's files.
    pub skip_racers: i32,
    /// The run's times, if kept.
    pub times: Option<Times>,
    /// The channels of no racer: kind and place.
    pub globals: Vec<(ChannelKind, i32)>,
    /// The racers recorded.
    pub racers: Vec<Racer>,
}

/// A whole sequence; the frames kept as their bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sequence {
    /// The channels, in frame order.
    pub channels: Vec<Channel>,
    /// The info block.
    pub info: Info,
    frames: Vec<u8>,
}

/// A car's place: position, X and Y rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransformKey {
    /// The car's position.
    pub position: FixedVec3,
    /// The X row: forward.
    pub x: FixedVec3,
    /// The Y row: left.
    pub y: FixedVec3,
}

/// A car's wheels: one spin angle, the steering, each wheel's suspension travel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WheelsKey {
    /// The wheels' turn.
    pub spin: Fixed,
    /// The front wheels' steering.
    pub steer: Fixed,
    /// Each wheel's suspension travel.
    pub travel: [Fixed; 4],
}

/// A frame's key, for writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// The time channel's.
    Time(Fixed),
    /// A place channel's.
    Transform(TransformKey),
    /// A wheels channel's.
    Wheels(WheelsKey),
}

impl Sequence {
    /// An empty sequence with these channels and info.
    #[must_use]
    pub fn new(channels: Vec<Channel>, info: Info) -> Self {
        Self {
            channels,
            info,
            frames: Vec::new(),
        }
    }

    /// Parses a file.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        if [r.u32()?, r.u32()?] != MAGIC {
            return Err(FormatError::invalid("sequence magic", "not a sequence"));
        }
        let version = r.i32()?;
        if version != FILE_VERSION {
            return Err(FormatError::invalid("sequence version", version));
        }
        let frames_at = usize::try_from(r.i32()?)
            .map_err(|_| FormatError::invalid("sequence frames offset", "negative"))?;
        let _info_at = r.i32()?;
        let count = r.count(8)?;
        let _frame_count = r.i32()?;
        let channels = (0..count)
            .map(|_| {
                let kind = ChannelKind::from_raw(r.i32()?)?;
                let size = r.count(1)?;
                let racer = match size {
                    0 => None,
                    4 => Some(r.i32()?),
                    _ => return Err(FormatError::invalid("sequence channel parameter", size)),
                };
                Ok(Channel { kind, racer })
            })
            .collect::<Result<Vec<_>>>()?;
        let _info_size = r.i32()?;
        let info = info(&mut r)?;
        let frames = data
            .get(frames_at..)
            .ok_or_else(|| FormatError::invalid("sequence frames offset", frames_at))?;
        let mut sequence = Self {
            channels,
            info,
            frames: Vec::new(),
        };
        let size = sequence.frame_size();
        sequence.frames = frames[..frames.len() / size * size].to_vec();
        Ok(sequence)
    }

    /// The file's bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut channels = Writer::new();
        for channel in &self.channels {
            channels.i32(channel.kind.raw());
            match channel.racer {
                Some(racer) => channels.i32(PLAYER_PARAMETER).i32(racer),
                None => channels.i32(0),
            };
        }
        let info = write_info(&self.info);
        let header = 7 * 4;
        let info_at = header + channels.len();
        let frames_at = info_at + 4 + info.len();

        let mut w = Writer::new();
        w.u32(MAGIC[0]).u32(MAGIC[1]).i32(FILE_VERSION);
        w.i32(frames_at as i32).i32(info_at as i32);
        w.i32(self.channels.len() as i32).i32(-1);
        w.bytes(&channels.into_bytes());
        w.i32(info.len() as i32).bytes(&info);
        w.bytes(&self.frames);
        w.into_bytes()
    }

    /// Bytes per frame.
    #[must_use]
    pub fn frame_size(&self) -> usize {
        self.channels
            .iter()
            .map(|c| c.kind.size())
            .sum::<usize>()
            .max(1)
    }

    /// Frames recorded.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.frames.len() / self.frame_size()
    }

    /// Appends a frame: a key per channel, in channel order.
    pub fn push_frame(&mut self, keys: &[Key]) {
        let mut w = Writer::new();
        for key in keys {
            match *key {
                Key::Time(time) => {
                    w.fixed(time);
                }
                Key::Transform(t) => {
                    w.vec3(t.position).vec3(t.x).vec3(t.y);
                }
                Key::Wheels(k) => {
                    w.fixed(k.spin).fixed(k.steer);
                    for travel in k.travel {
                        w.fixed(travel);
                    }
                }
            }
        }
        self.frames.extend(w.into_bytes());
    }

    /// A frame's key of a channel.
    fn key(&self, frame: usize, channel: usize) -> Reader<'_> {
        let at = frame * self.frame_size()
            + self.channels[..channel]
                .iter()
                .map(|c| c.kind.size())
                .sum::<usize>();
        Reader::new(&self.frames[at..at + self.channels[channel].kind.size()])
    }

    /// The first channel of a kind for a racer (`None`: a global one).
    #[must_use]
    pub fn channel(&self, kind: ChannelKind, racer: Option<i32>) -> Option<usize> {
        self.channels
            .iter()
            .position(|c| c.kind == kind && c.racer == racer)
    }

    /// A frame's time.
    pub fn time(&self, frame: usize, channel: usize) -> Result<Fixed> {
        Ok(self.key(frame, channel).fixed()?)
    }

    /// A frame's car place.
    pub fn transform(&self, frame: usize, channel: usize) -> Result<TransformKey> {
        let mut r = self.key(frame, channel);
        Ok(TransformKey {
            position: r.vec3()?,
            x: r.vec3()?,
            y: r.vec3()?,
        })
    }

    /// A frame's wheels.
    pub fn wheels(&self, frame: usize, channel: usize) -> Result<WheelsKey> {
        let mut r = self.key(frame, channel);
        Ok(WheelsKey {
            spin: r.fixed()?,
            steer: r.fixed()?,
            travel: [r.fixed()?, r.fixed()?, r.fixed()?, r.fixed()?],
        })
    }
}

fn channel_list(r: &mut Reader<'_>) -> Result<Vec<(ChannelKind, i32)>> {
    let count = r.count(8)?;
    let kinds = (0..count)
        .map(|_| ChannelKind::from_raw(r.i32()?))
        .collect::<Result<Vec<_>>>()?;
    kinds.into_iter().map(|kind| Ok((kind, r.i32()?))).collect()
}

fn info(r: &mut Reader<'_>) -> Result<Info> {
    let version = r.i32()?;
    let track = r.u32()?;
    let duration = r.fixed()?;
    let unknown = r.i32()?;
    let delta_channel = r.i32()?;
    let time_channel = r.i32()?;
    let skip_globals = r.i32()?;
    let skip_racers = r.i32()?;
    let times_size = r.i32()?;
    let times = if times_size == TIMES_SIZE {
        let _version = r.i32()?;
        let total = r.fixed()?;
        let mut laps = [Fixed::ZERO; 1 + TIMED_LAPS];
        for lap in &mut laps {
            *lap = r.fixed()?;
        }
        let mut splits = [[Fixed::ZERO; TIMED_SECTORS]; TIMED_LAPS];
        for lap in &mut splits {
            for split in lap {
                *split = r.fixed()?;
            }
        }
        Some(Times {
            total,
            laps,
            splits,
        })
    } else {
        r.skip(usize::try_from(times_size).unwrap_or_default())?;
        None
    };
    let globals = channel_list(r)?;
    let count = r.count(1)?;
    let racers = (0..count)
        .map(|_| {
            let index = r.i32()?;
            let _car_size = r.i32()?;
            let car = r.fixed_string(CAR_NAME_SIZE)?;
            let _name_size = r.i32()?;
            let name = r.fixed_string(NAME_SIZE)?;
            Ok(Racer {
                index,
                car,
                name,
                stamp: r.array()?,
                masked: r.array()?,
                settings: r.array()?,
                channels: channel_list(r)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Info {
        version,
        track,
        duration,
        unknown,
        delta_channel,
        time_channel,
        skip_globals,
        skip_racers,
        times,
        globals,
        racers,
    })
}

fn write_list(w: &mut Writer, list: &[(ChannelKind, i32)]) {
    w.i32(list.len() as i32);
    for (kind, _) in list {
        w.i32(kind.raw());
    }
    for (_, place) in list {
        w.i32(*place);
    }
}

fn padded(text: &str, size: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = text
        .chars()
        .map(|c| u8::try_from(c).unwrap_or(b'?'))
        .collect();
    bytes.resize(size, 0);
    bytes
}

fn write_info(info: &Info) -> Vec<u8> {
    let mut w = Writer::new();
    w.i32(info.version)
        .u32(info.track)
        .fixed(info.duration)
        .i32(info.unknown);
    w.i32(info.delta_channel).i32(info.time_channel);
    w.i32(info.skip_globals).i32(info.skip_racers);
    match &info.times {
        Some(times) => {
            w.i32(TIMES_SIZE).i32(INFO_VERSION).fixed(times.total);
            for lap in times.laps {
                w.fixed(lap);
            }
            for split in times.splits.iter().flatten() {
                w.fixed(*split);
            }
        }
        None => {
            w.i32(0);
        }
    }
    write_list(&mut w, &info.globals);
    w.i32(info.racers.len() as i32);
    for racer in &info.racers {
        w.i32(racer.index)
            .i32(CAR_NAME_SIZE as i32)
            .bytes(&padded(&racer.car, CAR_NAME_SIZE));
        w.i32(NAME_BLOCK_SIZE as i32)
            .bytes(&padded(&racer.name, NAME_SIZE));
        w.bytes(&racer.stamp)
            .bytes(&racer.masked)
            .bytes(&racer.settings);
        write_list(&mut w, &racer.channels);
    }
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nuke() -> Option<Vec<u8>> {
        let root = std::path::PathBuf::from(std::env::var_os("OPEN_POD_DATA_DIR")?);
        std::fs::read(root.join("NUKE___1.BCH")).ok()
    }

    /// The shipped benchmark: 857 frames of time, wheels, place and effects; it writes back
    /// to the same bytes.
    #[test]
    fn the_benchmark_reads_and_writes_back() {
        let Some(data) = nuke() else {
            eprintln!("no NUKE___1.BCH: skipped");
            return;
        };
        let sequence = Sequence::parse(&data).expect("sequence");
        let kinds: Vec<ChannelKind> = sequence.channels.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                ChannelKind::Time,
                ChannelKind::Wheels,
                ChannelKind::Transform,
                ChannelKind::Effects
            ]
        );
        assert_eq!(sequence.frame_count(), 857);
        assert_eq!(sequence.info.version, INFO_VERSION);
        assert_eq!(sequence.info.racers[0].car, "bakar");
        let last = sequence.time(856, 0).expect("time");
        assert_eq!(last, sequence.info.duration);
        let place = sequence.transform(0, 2).expect("place");
        assert!(place.x.length() > Fixed::from_f32(0.99));
        assert_eq!(sequence.to_bytes(), data);
    }

    #[test]
    fn frames_written_read_back() {
        let channels = vec![
            Channel {
                kind: ChannelKind::Time,
                racer: None,
            },
            Channel {
                kind: ChannelKind::Wheels,
                racer: Some(0),
            },
            Channel {
                kind: ChannelKind::Transform,
                racer: Some(0),
            },
        ];
        let info = Info {
            version: INFO_VERSION,
            track: 0,
            duration: Fixed::ZERO,
            unknown: -1,
            delta_channel: NO_CHANNEL,
            time_channel: 0,
            skip_globals: 1,
            skip_racers: 1,
            times: Some(Times::default()),
            globals: vec![(ChannelKind::Time, 0)],
            racers: Vec::new(),
        };
        let mut sequence = Sequence::new(channels, info);
        let wheels = WheelsKey {
            spin: Fixed::ONE,
            steer: Fixed::from_raw(-5),
            travel: [Fixed::from_raw(7); 4],
        };
        let place = TransformKey {
            position: FixedVec3::new(Fixed::ONE, Fixed::ZERO, Fixed::from_int(3)),
            ..TransformKey::default()
        };
        sequence.push_frame(&[
            Key::Time(Fixed::ONE),
            Key::Wheels(wheels),
            Key::Transform(place),
        ]);
        let read = Sequence::parse(&sequence.to_bytes()).expect("sequence");
        assert_eq!(read.frame_count(), 1);
        assert_eq!(read.wheels(0, 1).expect("wheels"), wheels);
        assert_eq!(read.transform(0, 2).expect("place"), place);
        assert_eq!(read.time(0, 0).expect("time"), Fixed::ONE);
    }
}
