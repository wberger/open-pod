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
/// Bytes of an `int32` field in a parameter record.
const INT_SIZE: usize = 4;
/// Where the animation file's name starts in an animation event's record, and its room.
const TARGET_FILE: usize = 12;
const TARGET_FILE_SIZE: usize = 32;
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
        self.ints::<1>(index).map(|[value]| value)
    }

    /// `Deplace Anim`'s record.
    #[must_use]
    pub fn shuttle(&self, index: i32) -> Option<ShuttleParameters> {
        let [dx, dy, calls] = self.ints(index)?;
        Some(ShuttleParameters { dx, dy, calls })
    }

    /// The record of `Lance Anim`, `Fige Anim` and `Arret Anim`.
    #[must_use]
    pub fn animation_target(&self, index: i32) -> Option<AnimationTargetParameters> {
        let [enabled, index_in_list, sector] = self.ints(index)?;
        let file = self
            .get(index)?
            .get(TARGET_FILE..TARGET_FILE + TARGET_FILE_SIZE)?;
        Some(AnimationTargetParameters {
            enabled: enabled != 0,
            index: index_in_list,
            sector,
            file: open_pod_pbdf::c_string(file),
        })
    }

    /// The first `N` 32-bit fields of a record.
    fn ints<const N: usize>(&self, index: i32) -> Option<[i32; N]> {
        let bytes = self.get(index)?.get(..N * INT_SIZE)?;
        let mut out = [0; N];
        let (fields, _) = bytes.as_chunks::<INT_SIZE>();
        for (value, field) in out.iter_mut().zip(fields) {
            *value = i32::from_le_bytes(*field);
        }
        Some(out)
    }
}

/// `Deplace Anim`'s parameters: `{int32 dx, dy, calls}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShuttleParameters {
    /// The step along X, in whole units.
    pub dx: i32,
    /// The step along Y, in whole units.
    pub dy: i32,
    /// Calls of one round: back for the first half, forth for the second.
    pub calls: i32,
}

/// The parameters of an event that names an animation placement:
/// `{int32 enabled, index, sector; char file[32]}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationTargetParameters {
    /// Whether the event acts at all.
    pub enabled: bool,
    /// The placement in its list, from 1.
    pub index: i32,
    /// The list: −1 the global one, else the sector's.
    pub sector: i32,
    /// The animation file (`.anc`) the placement belongs to.
    pub file: String,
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

/// The OEM edition's event types, which its files do not list: name and parameter record size.
/// The files hold only each type's records: `int32 count; record[count]`.
const OEM_EVENT_TYPES: [(&str, usize); 43] = [
    ("...Sinon...", 0),
    ("Active Macro", 4),
    ("Aff Env OFF", 0),
    ("Aff Env ON", 0),
    ("All Macros OFF", 0),
    ("All Macros ON", 0),
    ("Arret Anim", 44),
    ("Bloque Anim", 0),
    ("Contrainte", 0),
    ("Debug balise", 0),
    ("DEBUT-COND", 0),
    ("Decision PIT", 0),
    ("Deplace Anim", 12),
    ("Desactive Macro", 4),
    ("Echange Macros", 8),
    ("Fige Anim", 44),
    ("Fin Course", 0),
    ("Fin Dep L", 0),
    ("FIN-COND", 0),
    ("Init Macro", 4),
    ("Lance Anim", 44),
    ("Macro", 8),
    ("N-Chrono Inter", 0),
    ("N-Chrono Tour", 0),
    ("P-Chrono Inter", 0),
    ("P-Chrono Tour", 0),
    ("Pistes cachees", 0),
    ("Reinit Anim", 0),
    ("Relance Anim", 0),
    ("Remplace Macro", 8),
    ("Reset Reverb Voit", 4),
    ("Reverb Voiture", 4),
    ("Son Localisé", 4),
    ("Son Source", 4),
    ("Son Statique", 4),
    ("Stop Anim", 0),
    ("Troncon", 0),
    ("Tue Sons Localisés", 4),
    ("Tue Sons Source", 0),
    ("Tue Sons Statiques", 0),
    ("Wrong-Way OFF", 0),
    ("Wrong-Way ON", 0),
    ("}}} (Rupture)", 0),
];

/// The OEM event types: [`OEM_EVENT_TYPES`] with the file's records.
pub(super) fn parse_oem_event_types(
    r: &mut Reader<'_>,
) -> Result<(Vec<String>, Vec<EventParameters>)> {
    let mut names = Vec::with_capacity(OEM_EVENT_TYPES.len());
    let mut parameters = Vec::with_capacity(OEM_EVENT_TYPES.len());
    for (name, size) in OEM_EVENT_TYPES {
        let count = r.count(size)?;
        names.push(name.to_owned());
        parameters.push(EventParameters {
            size,
            data: r.bytes(size * count)?,
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    fn record(fields: &[i32], file: &[u8], size: usize) -> EventParameters {
        let mut data: Vec<u8> = fields.iter().flat_map(|f| f.to_le_bytes()).collect();
        data.extend_from_slice(file);
        data.resize(size, 0);
        EventParameters { size, data }
    }

    #[test]
    fn records_read_as_their_events_take_them() {
        let shuttle = record(&[3, -2, 8], &[], 12);
        assert_eq!(
            shuttle.shuttle(0),
            Some(ShuttleParameters {
                dx: 3,
                dy: -2,
                calls: 8
            })
        );
        assert_eq!(shuttle.int(0), Some(3));
        assert_eq!(shuttle.shuttle(1), None);

        let target = record(&[1, 2, -1], b"MEGAPOL.anc\0junk", 0x2C);
        assert_eq!(
            target.animation_target(0),
            Some(AnimationTargetParameters {
                enabled: true,
                index: 2,
                sector: -1,
                file: "MEGAPOL.anc".to_owned(),
            })
        );
        // Too short for a name.
        assert_eq!(record(&[1, 2, -1], &[], 12).animation_target(0), None);
    }
}
