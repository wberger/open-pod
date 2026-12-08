// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a track's sounds come from: its speakers and its beacons. What plays when is up to the
//! track's event chains ([`open_pod_physics::Script`]).

use open_pod_formats::common::SoundId;
use open_pod_formats::track::Track;
use open_pod_physics::TrackSound;

/// A place sounds come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrackSpeaker {
    pub(crate) position: [f32; 3],
    pub(crate) sound: SoundId,
}

/// The places of a track's sounds, and what plays as the race starts.
#[derive(Clone, Debug, Default)]
pub(crate) struct TrackSounds {
    /// By index; `None` where the game would play nothing: unused, or without a sound.
    pub(crate) speakers: Vec<Option<TrackSpeaker>>,
    /// Per beacon of the forward direction, its first corner: where `Son Source` plays.
    beacons: Vec<[f32; 3]>,
    /// The start phase's sounds ([`crate::session::Session::start_sounds`]).
    pub(crate) start: Vec<TrackSound>,
}

impl TrackSounds {
    /// The places of the simulated track, whose beacons and speakers the sound events name.
    pub(crate) fn new(track: &Track, start: &[TrackSound]) -> Self {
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
        let beacons = (track.forward.beacons.iter())
            .flat_map(|file| &file.beacons)
            .map(|beacon| beacon.corners[0].to_f32_array())
            .collect();
        Self {
            speakers,
            beacons,
            start: start.to_vec(),
        }
    }

    /// A speaker, if it plays anything.
    pub(crate) fn speaker(&self, index: usize) -> Option<TrackSpeaker> {
        self.speakers.get(index).copied().flatten()
    }

    /// Where a beacon's sounds play.
    pub(crate) fn beacon(&self, index: usize) -> [f32; 3] {
        self.beacons.get(index).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::AssetVariant;
    use open_pod_physics::{
        Action, BeaconCrossing, CrossingDirection, Racer, RacerKind, START_PHASE, Script,
        ScriptState, TrackSound,
    };

    const RACER: Racer = Racer {
        kind: RacerKind::Human,
        lap: 1,
    };

    fn load(id: &str) -> Option<Track> {
        let data = GameData::new(DirSource::new(locate_data_dir(None)?));
        let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
        data.load_track(tracks.iter().find(|t| t.id == id)?).ok()
    }

    fn sounds(actions: Vec<Action>) -> Vec<TrackSound> {
        (actions.into_iter())
            .filter_map(|action| match action {
                Action::Sound(sound) => Some(sound),
                _ => None,
            })
            .collect()
    }

    /// The sounds of crossing one of the track's beacons.
    fn crossing(track: &Track, beacon: usize, direction: CrossingDirection) -> Vec<TrackSound> {
        let script = Script::new(track);
        let mut state = ScriptState::new(&script);
        let crossing = BeaconCrossing { beacon, direction };
        sounds(script.crossing(crossing, RACER, &mut state))
    }

    /// The files cut the stop event's name to 14 characters ("Tue Sons Local").
    #[test]
    fn loon_tunnel_exit_stops_its_speaker() {
        const NO_EFFECT: u16 = 8;
        let Some(track) = load("LOON") else {
            return;
        };
        assert_eq!(
            crossing(&track, 1, CrossingDirection::Forward),
            [TrackSound::StopSpeaker(0), TrackSound::CarEffect(NO_EFFECT)]
        );
    }

    #[test]
    fn beltane_starts_its_speakers_with_the_race() {
        let Some(track) = load("BELTANE") else {
            eprintln!("no game data: skipped");
            return;
        };
        let script = Script::new(&track);
        let mut state = ScriptState::new(&script);
        assert_eq!(
            sounds(script.phase(START_PHASE, RACER, &mut state)),
            (0..4).map(TrackSound::Speaker).collect::<Vec<_>>()
        );
        // Speakers 5 to 7 are not in use.
        let places = TrackSounds::new(&track, &[]);
        assert!(places.speaker(4).is_none());
        assert!(places.speaker(1).is_some());
    }

    /// Into the tunnel the echo starts, out of it it stops: both ways round.
    #[test]
    fn beltane_tunnel_beacons_set_the_echo() {
        const LONG_ECHO: u16 = 9;
        const NO_EFFECT: u16 = 8;
        let Some(track) = load("BELTANE") else {
            return;
        };
        assert_eq!(
            crossing(&track, 0, CrossingDirection::Forward),
            [TrackSound::CarEffect(LONG_ECHO)]
        );
        assert_eq!(
            crossing(&track, 0, CrossingDirection::Backward),
            [TrackSound::CarEffect(NO_EFFECT)]
        );
    }
}
