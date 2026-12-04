// SPDX-License-Identifier: GPL-3.0-or-later
//! `.MEG` sound banks.

use open_pod_math::Fixed;
use open_pod_pbdf::Reader;

use crate::Result;

/// `magic, created, modified, description, project, version`, before an RSV's or ESV's counts.
const RESERVOIR_HEADER: usize = 4 + 6 + 6 + 255 + 81 + 2 + 2;
const RESOURCE_DESCRIPTION: usize = 256;
const FORMAT_FILE_NAME: usize = 21;
const SPLIT_DESCRIPTION: usize = 20;
const EVENT_NAME: usize = 80;
const EVENT_AUTHOR: usize = 14;
/// An event type's description and its three parameter descriptions.
const EVENT_TYPE_SIZE: usize = 80;
/// `magic, count, last id` of the SMM section.
const SPLIT_MAGIC: usize = 4;
/// A flag in the files.
const BOOL_SIZE: usize = 4;
/// A resource's flags: pitchable, volumeable, panable, spatial, reverb, loadable.
const RESOURCE_FLAGS: usize = 6;

/// What a resource is. Only samples are played: the rest needs a CD or the sequence player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    /// PCM in the bank.
    Sample,
    /// Anything else, by its number.
    Other(u16),
}

/// A sound in the bank (RSV). All shipped banks hold one format: 16 bit, 22050 Hz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    /// Its id: what events and engine sounds name it by.
    pub id: u16,
    /// Its name.
    pub description: String,
    /// What it is.
    pub kind: ResourceKind,
    /// Volume, 0 to 127.
    pub volume: u8,
    /// Repeats between the loop points.
    pub looping: bool,
    /// Where its samples start in [`SoundBank::samples`], in samples.
    pub start: usize,
    /// How many samples it has.
    pub length: usize,
    /// Its rate in Hz.
    pub frequency: i32,
    /// Loop start in samples, from [`Self::start`].
    pub loop_start: usize,
    /// Loop length in samples.
    pub loop_length: usize,
}

/// One range of an engine sound (SMM): a sample and where it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitRange {
    /// The resource.
    pub resource: u16,
    /// Volume at the plateau, 0 to 127.
    pub volume_max: u16,
    /// Keys: fades in from A to B, full to C, fades out to D.
    pub keys: [Fixed; 4],
    /// Playback rate = `key · rate_scale + rate_offset`.
    pub rate_scale: Fixed,
    /// See [`Self::rate_scale`].
    pub rate_offset: Fixed,
}

/// An engine sound: its ranges in rising order of key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    /// Its id.
    pub id: i32,
    /// Its name.
    pub description: String,
    /// Its ranges.
    pub ranges: Vec<SplitRange>,
}

/// A sound event (ESV): what the game calls by number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Its id.
    pub id: u16,
    /// Its name.
    pub name: String,
    /// Event type.
    pub kind: i32,
    /// Its parameters: their meaning depends on the type.
    pub params: [i32; 3],
    /// Has a position in the world.
    pub spatial: bool,
    /// Follows its source while it plays.
    pub dynamic: bool,
    /// Can be stopped.
    pub stoppable: bool,
}

/// A parsed `.MEG`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundBank {
    /// Sounds.
    pub resources: Vec<Resource>,
    /// Engine sounds.
    pub splits: Vec<Split>,
    /// Events.
    pub events: Vec<Event>,
    /// All samples of the bank.
    pub samples: Vec<i16>,
}

impl SoundBank {
    /// Parses a whole file.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let mut section = || -> Result<(usize, usize)> {
            let offset = r.i32()? as usize;
            let size = r.i32()? as usize;
            Ok((offset, size))
        };
        let (rsv, _) = section()?;
        let (smm, smm_size) = section()?;
        let (esv, _) = section()?;
        let _bnk = section()?;
        let (bfl, bfl_size) = section()?;

        let samples = data[bfl..bfl + bfl_size]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();

        Ok(Self {
            resources: parse_resources(&mut Reader::new(&data[rsv..]))?,
            splits: parse_splits(&mut Reader::new(&data[smm..smm + smm_size]))?,
            events: parse_events(&mut Reader::new(&data[esv..]))?,
            samples,
        })
    }

    /// The samples of a resource.
    #[must_use]
    pub fn samples_of(&self, resource: &Resource) -> &[i16] {
        &self.samples[resource.start..resource.start + resource.length]
    }
}

fn bool32(r: &mut Reader<'_>) -> Result<bool> {
    Ok(r.i32()? != 0)
}

fn parse_resources(r: &mut Reader<'_>) -> Result<Vec<Resource>> {
    /// Bytes per sample: all shipped banks are 16 bit.
    const SAMPLE_BYTES: usize = 2;

    r.skip(RESERVOIR_HEADER)?;
    let count = r.u16()?;
    r.skip(2)?;
    let formats = r.u16()?;
    r.skip(usize::from(formats) * 4)?;

    let mut out = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let description = r.fixed_string(RESOURCE_DESCRIPTION)?;
        let id = r.u16()?;
        let kind = match r.u16()? {
            1 => ResourceKind::Sample,
            other => ResourceKind::Other(other),
        };
        r.skip(BOOL_SIZE * RESOURCE_FLAGS)?;

        // Only the first format counts: there is only one.
        let mut first = None;
        for format in 0..formats {
            r.skip(FORMAT_FILE_NAME)?;
            let volume = r.u8()?;
            r.skip(2)?;
            let looping = bool32(r)?;
            let (start, length) = (r.i32()? as usize, r.i32()? as usize);
            let frequency = r.i32()?;
            let (loop_start, loop_length) = (r.i32()? as usize, r.i32()? as usize);
            if format == 0 {
                first = Some((
                    volume,
                    looping,
                    start,
                    length,
                    frequency,
                    loop_start,
                    loop_length,
                ));
            }
        }
        let (volume, looping, start, length, frequency, loop_start, loop_length) =
            first.unwrap_or_default();
        out.push(Resource {
            id,
            description,
            kind,
            volume,
            looping,
            start: start / SAMPLE_BYTES,
            length: length / SAMPLE_BYTES,
            frequency,
            loop_start: loop_start / SAMPLE_BYTES,
            loop_length: loop_length / SAMPLE_BYTES,
        });
    }
    Ok(out)
}

fn parse_splits(r: &mut Reader<'_>) -> Result<Vec<Split>> {
    if r.remaining() == 0 {
        return Ok(Vec::new());
    }
    r.skip(SPLIT_MAGIC)?;
    let count = r.u16()?;
    r.skip(2)?;

    let mut out = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let id = r.i32()?;
        let ranges = r.i32()?;
        let description = r.fixed_string(SPLIT_DESCRIPTION)?;
        let mut list = Vec::with_capacity(ranges.max(0) as usize);
        for _ in 0..ranges {
            let resource = r.u16()?;
            let volume_max = r.u16()?;
            let keys = [r.fixed()?, r.fixed()?, r.fixed()?, r.fixed()?];
            let rate_scale = r.fixed()?;
            let rate_offset = r.fixed()?;
            r.skip(4)?;
            list.push(SplitRange {
                resource,
                volume_max,
                keys,
                rate_scale,
                rate_offset,
            });
        }
        out.push(Split {
            id,
            description,
            ranges: list,
        });
    }
    Ok(out)
}

fn parse_events(r: &mut Reader<'_>) -> Result<Vec<Event>> {
    r.skip(RESERVOIR_HEADER)?;
    let count = r.u16()?;
    r.skip(2)?;
    let types = r.u8()?;
    r.skip(1)?;
    r.skip(usize::from(types) * EVENT_TYPE_SIZE)?;

    let mut out = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let id = r.u16()?;
        let name = r.fixed_string(EVENT_NAME)?;
        r.skip(EVENT_AUTHOR)?;
        let kind = r.i32()?;
        let params = [r.i32()?, r.i32()?, r.i32()?];
        r.skip(BOOL_SIZE)?;
        let spatial = bool32(r)?;
        r.skip(BOOL_SIZE)?;
        let dynamic = bool32(r)?;
        r.skip(BOOL_SIZE)?;
        let stoppable = bool32(r)?;
        out.push(Event {
            id,
            name,
            kind,
            params,
            spatial,
            dynamic,
            stoppable,
        });
    }
    Ok(out)
}
