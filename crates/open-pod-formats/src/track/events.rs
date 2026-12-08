// SPDX-License-Identifier: GPL-3.0-or-later
//! The track's event scripts: event types with their parameters, macros, phases, and the speakers
//! some events play from.

use open_pod_math::FixedVec3;
use open_pod_pbdf::Reader;

use super::direction::TrackEvent;
use crate::Result;
use crate::common::SoundId;

/// Size of one `{int32 type, param, next}` event record.
const EVENT_SIZE: usize = 12;
/// `{int32 exist; vec3 pos; mat33 rot; u16 soundId; u16 pad}` (`.hp`).
const SPEAKER_ROTATION: usize = 36;

/// Event list: `int32 n; {int32 type, param, next}[n]`.
pub(super) fn parse_event_list(r: &mut Reader<'_>) -> Result<Vec<TrackEvent>> {
    let n = r.count(EVENT_SIZE)?;
    (0..n)
        .map(|_| {
            Ok(TrackEvent {
                kind: usize::try_from(r.i32()?).unwrap_or_default(),
                param: r.i32()?,
                next: usize::try_from(r.i32()?).ok(),
            })
        })
        .collect()
}

fn parse_ints(r: &mut Reader<'_>) -> Result<Vec<i32>> {
    let n = r.count(4)?;
    (0..n).map(|_| Ok(r.i32()?)).collect()
}

fn parse_pairs(r: &mut Reader<'_>) -> Result<Vec<(i32, i32)>> {
    let n = r.count(8)?;
    (0..n).map(|_| Ok((r.i32()?, r.i32()?))).collect()
}

/// An event type's parameters: `count` records of `size` bytes, which events pick by index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventParameters {
    /// Bytes per record.
    pub size: usize,
    /// All records.
    pub data: Vec<u8>,
}

impl EventParameters {
    /// The record an event names, if there is one.
    #[must_use]
    pub fn get(&self, index: i32) -> Option<&[u8]> {
        let index = usize::try_from(index).ok()?;
        let start = index.checked_mul(self.size)?;
        self.data.get(start..start + self.size)
    }

    /// The first 16 bits of a record: what the sound events take.
    #[must_use]
    pub fn word(&self, index: i32) -> Option<u16> {
        let bytes = self.get(index)?;
        Some(u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]))
    }

    /// The first 32 bits of a record.
    #[must_use]
    pub fn int(&self, index: i32) -> Option<i32> {
        let bytes = self.get(index)?;
        Some(i32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
    }
}

/// Event types (`.tev`): names, and the parameters of each.
pub(super) fn parse_event_types(r: &mut Reader<'_>) -> Result<(Vec<String>, Vec<EventParameters>)> {
    // pstring (≥ 1 byte) + size + count
    let n = r.count(9)?;
    let _param_bytes_total = r.i32()?;
    let mut names = Vec::with_capacity(n);
    let mut parameters = Vec::with_capacity(n);
    for _ in 0..n {
        names.push(r.pstring()?);
        let size = r.count(0)?;
        let count = r.count(0)?;
        let data = r.bytes(size.saturating_mul(count))?;
        parameters.push(EventParameters { size, data });
    }
    Ok((names, parameters))
}

/// Macros (`.mev`): chains that `Macro` events run by number. The lists after the chains are the
/// parameters of the events that change them: each names macros, by number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Macros {
    /// The events of all macro chains.
    pub events: Vec<TrackEvent>,
    /// Per macro, its first event: the `Macro` events' parameters.
    pub chains: Vec<i32>,
    /// The `Init Macro` events' parameters.
    pub init: Vec<i32>,
    /// The `Active Macro` events' parameters.
    pub enabled: Vec<i32>,
    /// The `Desactive Macro` events' parameters.
    pub disabled: Vec<i32>,
    /// The `Remplace Macro` events' parameters: the second macro takes the first's chain.
    pub replace: Vec<(i32, i32)>,
    /// The `Echange Macros` events' parameters: the two swap chains.
    pub swap: Vec<(i32, i32)>,
}

impl Macros {
    pub(super) fn parse(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            events: parse_event_list(r)?,
            chains: parse_ints(r)?,
            init: parse_ints(r)?,
            enabled: parse_ints(r)?,
            disabled: parse_ints(r)?,
            replace: parse_pairs(r)?,
            swap: parse_pairs(r)?,
        })
    }
}

/// Named chains (`.pha`): `Depart` runs at the start of a race.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Phases {
    /// The events of all phase chains.
    pub events: Vec<TrackEvent>,
    /// Each phase's name and first event.
    pub named: Vec<(String, Option<usize>)>,
}

impl Phases {
    pub(super) fn parse(r: &mut Reader<'_>) -> Result<Self> {
        let events = parse_event_list(r)?;
        let n = r.count(5)?;
        let named = (0..n)
            .map(|_| {
                let name = r.pstring()?;
                Ok((name, usize::try_from(r.i32()?).ok()))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self { events, named })
    }

    /// The first event of a phase.
    #[must_use]
    pub fn first(&self, name: &str) -> Option<usize> {
        self.named
            .iter()
            .find(|(phase, _)| phase == name)
            .and_then(|&(_, first)| first)
    }
}

/// A place sounds can be played from (`.hp`), by `Son Localisé`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speaker {
    /// Whether it is in use: an unused one plays nothing.
    pub exists: bool,
    /// Where it is.
    pub position: FixedVec3,
    /// What it plays.
    pub sound: SoundId,
}

pub(super) fn parse_speakers(r: &mut Reader<'_>) -> Result<Vec<Speaker>> {
    let n = r.count(4 + 12 + SPEAKER_ROTATION + 4)?;
    (0..n)
        .map(|_| {
            let exists = r.i32()? != 0;
            let position = r.vec3()?;
            r.skip(SPEAKER_ROTATION)?;
            let sound = SoundId(r.u16()?);
            r.skip(2)?;
            Ok(Speaker {
                exists,
                position,
                sound,
            })
        })
        .collect()
}
