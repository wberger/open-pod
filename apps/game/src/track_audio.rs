// SPDX-License-Identifier: GPL-3.0-or-later
//! What a track's event scripts do with sound. Read once from the track: no shipped track puts a
//! sound event behind a condition or into a macro, so a chain's sound events are simply all those
//! in it.

use std::collections::HashMap;

use open_pod_formats::common::SoundId;
use open_pod_formats::track::{EventParameters, Track, TrackEvent};
use open_pod_physics::{BeaconCrossing, CrossingDirection};

/// Event types, by the names the tracks give them.
const PLAY_AT_SPEAKER: &str = "Son Localisé";
/// "Tue Sons Localisés", as the track files store it: type names are cut to 14 characters.
const STOP_SPEAKER: &str = "Tue Sons Local";
const CAR_EFFECT: &str = "Reverb Voiture";
/// The phase run when the race starts.
const START_PHASE: &str = "Depart";
/// A chain longer than this loops; the game would hang.
const LONGEST_CHAIN: usize = 256;

/// A sound event of a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptSound {
    /// A speaker starts its sound, by its index from 0.
    Speaker(usize),
    /// A speaker's sounds stop.
    StopSpeaker(usize),
    /// An effect event on the viewed car: the tunnel echo.
    CarEffect(u16),
}

/// A place sounds come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrackSpeaker {
    pub(crate) position: [f32; 3],
    pub(crate) sound: SoundId,
}

/// The sound side of a track's scripts.
#[derive(Clone, Debug, Default)]
pub(crate) struct TrackSounds {
    /// By index; `None` where the game would play nothing: unused, or without a sound.
    pub(crate) speakers: Vec<Option<TrackSpeaker>>,
    /// What runs when the race starts.
    pub(crate) start: Vec<ScriptSound>,
    beacons: HashMap<(usize, CrossingDirection), Vec<ScriptSound>>,
}

impl TrackSounds {
    pub(crate) fn new(track: &Track) -> Self {
        let speakers = track
            .speakers
            .iter()
            .map(|speaker| {
                (speaker.exists && !speaker.sound.is_none()).then(|| TrackSpeaker {
                    position: speaker.position.to_f32_array(),
                    sound: speaker.sound,
                })
            })
            .collect();
        let sounds =
            |events: &[TrackEvent], first: Option<usize>| chain_sounds(track, events, first);

        let direction = &track.forward;
        let start = sounds(
            &direction.phases.events,
            direction.phases.first(START_PHASE),
        );
        let mut beacons = HashMap::new();
        if let Some(file) = &direction.beacons {
            for (index, beacon) in file.beacons.iter().enumerate() {
                for (direction, first) in [
                    (CrossingDirection::Forward, beacon.event_forward),
                    (CrossingDirection::Backward, beacon.event_backward),
                ] {
                    let list = sounds(&file.events, first);
                    if !list.is_empty() {
                        beacons.insert((index, direction), list);
                    }
                }
            }
        }
        Self {
            speakers,
            start,
            beacons,
        }
    }

    /// What a crossing does.
    pub(crate) fn of(&self, crossing: BeaconCrossing) -> &[ScriptSound] {
        self.beacons
            .get(&(crossing.beacon, crossing.direction))
            .map_or(&[], Vec::as_slice)
    }

    /// A speaker, if it plays anything.
    pub(crate) fn speaker(&self, index: usize) -> Option<TrackSpeaker> {
        self.speakers.get(index).copied().flatten()
    }
}

fn chain_sounds(track: &Track, events: &[TrackEvent], first: Option<usize>) -> Vec<ScriptSound> {
    let mut out = Vec::new();
    let mut at = first;
    for _ in 0..LONGEST_CHAIN {
        let Some(event) = at.and_then(|index| events.get(index)) else {
            break;
        };
        let name = track.event_types.get(event.kind).map(String::as_str);
        let parameters = track.event_parameters.get(event.kind);
        if let (Some(name), Some(parameters)) = (name, parameters) {
            out.extend(script_sound(name, parameters, event.param));
        }
        at = event.next;
    }
    out
}

fn script_sound(name: &str, parameters: &EventParameters, index: i32) -> Option<ScriptSound> {
    let value = parameters.int(index)?;
    // Speakers count from 1.
    let speaker = || usize::try_from(value).ok()?.checked_sub(1);
    match name {
        PLAY_AT_SPEAKER => Some(ScriptSound::Speaker(speaker()?)),
        STOP_SPEAKER => Some(ScriptSound::StopSpeaker(speaker()?)),
        CAR_EFFECT => Some(ScriptSound::CarEffect(value as u16)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::AssetVariant;

    fn load(id: &str) -> Option<Track> {
        let data = GameData::new(DirSource::new(locate_data_dir(None)?));
        let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
        data.load_track(tracks.iter().find(|t| t.id == id)?).ok()
    }

    fn beltane() -> Option<Track> {
        load("BELTANE")
    }

    /// The files cut the stop event's name to 14 characters ("Tue Sons Local").
    #[test]
    fn loon_tunnel_exit_stops_its_speaker() {
        const NO_EFFECT: u16 = 8;
        let Some(track) = load("LOON") else {
            return;
        };
        let sounds = TrackSounds::new(&track);
        let crossing = BeaconCrossing {
            beacon: 1,
            direction: CrossingDirection::Forward,
        };
        assert_eq!(
            sounds.of(crossing),
            [
                ScriptSound::StopSpeaker(0),
                ScriptSound::CarEffect(NO_EFFECT)
            ]
        );
    }

    #[test]
    fn beltane_starts_its_speakers_with_the_race() {
        let Some(track) = beltane() else {
            eprintln!("no game data: skipped");
            return;
        };
        let sounds = TrackSounds::new(&track);
        assert_eq!(
            sounds.start,
            (0..4).map(ScriptSound::Speaker).collect::<Vec<_>>()
        );
        // Speakers 5 to 7 are not in use.
        assert!(sounds.speaker(4).is_none());
        assert!(sounds.speaker(1).is_some());
    }

    /// Into the tunnel the echo starts, out of it it stops: both ways round.
    #[test]
    fn beltane_tunnel_beacons_set_the_echo() {
        const LONG_ECHO: u16 = 9;
        const NO_EFFECT: u16 = 8;
        let Some(track) = beltane() else {
            return;
        };
        let sounds = TrackSounds::new(&track);
        let crossing = |direction| BeaconCrossing {
            beacon: 0,
            direction,
        };
        assert_eq!(
            sounds.of(crossing(CrossingDirection::Forward)),
            [ScriptSound::CarEffect(LONG_ECHO)]
        );
        assert_eq!(
            sounds.of(crossing(CrossingDirection::Backward)),
            [ScriptSound::CarEffect(NO_EFFECT)]
        );
    }
}
