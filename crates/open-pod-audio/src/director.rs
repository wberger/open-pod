// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use open_pod_formats::sound::{Event, ResourceKind, SoundBank, Split, SplitRange};
use open_pod_math::Fixed;

use crate::mixer::{Command, VoiceId, VoiceParams};
use crate::sample::Sample;
use crate::spatial::{doppler, gain_of, pan_of, rear_of, stereo_gains};

/// Event types with an effect in the shipped banks.
const PLAY: i32 = 0;
const STOP: i32 = 2;
const ENGINE: i32 = 4;
/// As [`PLAY`], at the rate `a · rpm + b`: the throttle's sounds, only in the first release.
const PLAY_PITCHED: i32 = 9;
const EFFECT: i32 = 12;
/// A resource that is a sequence: FIX.MEG's only one plays the CD's track 2.
const SEQUENCE: u16 = 4;
/// Bit of an event id that means the patch bank.
const PATCH_BANK: u16 = 0x8000;
/// `v · volumeMax / 128`.
const VOLUME_MAX_SCALE: f32 = 128.0;

/// Where sounds are heard from: the camera, or the car itself on the bonnet.
#[derive(Clone, Copy, Debug, Default)]
pub struct Listener {
    /// Position.
    pub position: [f32; 3],
    /// Its right axis.
    pub right: [f32; 3],
    /// Its view direction: what is behind feeds the Dolby surround.
    pub forward: [f32; 3],
    /// Velocity: the viewed car's, as in the game.
    pub velocity: [f32; 3],
}

/// What makes a sound.
#[derive(Clone, Copy, Debug, Default)]
pub struct Source {
    /// Position.
    pub position: [f32; 3],
    /// Velocity, for Doppler.
    pub velocity: [f32; 3],
    /// Engine speed, what the engine's key follows.
    pub rpm: f32,
}

/// Who plays a sound: what stopping by source means, and where a moving sound is looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceId {
    /// A human's car, by the human's index from 0.
    Car(usize),
    /// A computer driver's car, by its index from 0.
    Rival(usize),
    /// A track speaker, by its index from 0.
    Speaker(usize),
    /// The screen: sounds without a position, such as the countdown (sources 1 and 2).
    Screen,
    /// The track's beacons: `Son Source` (source 4).
    Beacon,
    /// The track's sounds without a position: `Son Statique` (source 5).
    Static,
}

impl SourceId {
    /// Heard without a position: centred, at full volume.
    fn placeless(self) -> bool {
        matches!(self, Self::Screen | Self::Static)
    }
}

/// What the music should do: the CD sequence played or stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Music {
    /// From the start, looping.
    Play,
    /// Silence.
    Stop,
}

/// A sound the director keeps track of: to stop it, and to move it with its source.
struct Tracked {
    id: VoiceId,
    sample: Arc<Sample>,
    follows: bool,
}

/// One bank's events and sounds, ready to play.
struct Bank {
    samples: HashMap<u16, Arc<Sample>>,
    /// The sequences' ids: the music.
    sequences: HashSet<u16>,
    events: HashMap<u16, Event>,
    splits: HashMap<i32, Split>,
}

impl Bank {
    fn new(bank: &SoundBank) -> Self {
        Self {
            samples: bank
                .resources
                .iter()
                .filter_map(|resource| {
                    let sample = Sample::from_resource(bank, resource)?;
                    Some((resource.id, Arc::new(sample)))
                })
                .collect(),
            sequences: bank
                .resources
                .iter()
                .filter(|resource| resource.kind == ResourceKind::Other(SEQUENCE))
                .map(|resource| resource.id)
                .collect(),
            events: bank
                .events
                .iter()
                .map(|event| (event.id, event.clone()))
                .collect(),
            splits: bank
                .splits
                .iter()
                .map(|split| (split.id, split.clone()))
                .collect(),
        }
    }
}

/// An engine range's voice: it runs on, silent, while the key is outside the range. The game stops
/// and restarts it from the top, which puts a new attack into the sound at each crossing.
struct RangeVoice {
    id: VoiceId,
    range: SplitRange,
    sample: Arc<Sample>,
    /// The rate it last had: a silent range keeps it, so nothing jumps when it comes back.
    rate: f32,
}

struct EngineSound {
    /// `key = a · rpm + b`, from the event.
    a: f32,
    b: f32,
    ranges: Vec<RangeVoice>,
}

/// Decides what plays: turns the game's events into commands for the mixer.
pub struct Director {
    fixed: Bank,
    patch: Option<Bank>,
    /// The latest voice of each stoppable or moving event, by source.
    tracked: HashMap<(SourceId, u16), Tracked>,
    /// Every car's engine, by its source.
    engines: HashMap<SourceId, EngineSound>,
    next_voice: u64,
    commands: Vec<Command>,
    /// What the music should do, not yet taken.
    music: Option<Music>,
    /// The source and event playing the music, to stop it by.
    music_from: Option<(SourceId, u16)>,
}

impl Director {
    /// Reads the fixed bank and the track's or car's own.
    #[must_use]
    pub fn new(fixed: &SoundBank, patch: Option<&SoundBank>) -> Self {
        Self {
            fixed: Bank::new(fixed),
            patch: patch.map(Bank::new),
            tracked: HashMap::new(),
            engines: HashMap::new(),
            next_voice: 0,
            commands: Vec::new(),
            music: None,
            music_from: None,
        }
    }

    fn bank(&self, event: u16) -> (Option<&Bank>, u16) {
        if event & PATCH_BANK != 0 {
            (self.patch.as_ref(), event & !PATCH_BANK)
        } else {
            (Some(&self.fixed), event)
        }
    }

    fn new_voice(&mut self) -> VoiceId {
        self.next_voice += 1;
        VoiceId(self.next_voice)
    }

    /// Registers a car's engine sound. Events of another type are ignored.
    pub fn set_engine(&mut self, from: SourceId, event: u16) {
        let (bank, number) = self.bank(event);
        let Some(bank) = bank else { return };
        let Some(found) = bank.events.get(&number).filter(|e| e.kind == ENGINE) else {
            return;
        };
        let (a, b) = (
            Fixed::from_raw(found.params[1]).to_f32(),
            Fixed::from_raw(found.params[2]).to_f32(),
        );
        let Some(split) = bank.splits.get(&found.params[0]).cloned() else {
            return;
        };
        let samples: Vec<_> = split
            .ranges
            .iter()
            .filter_map(|range| Some((*range, bank.samples.get(&range.resource)?.clone())))
            .collect();

        let ranges = samples
            .into_iter()
            .map(|(range, sample)| RangeVoice {
                id: self.new_voice(),
                range,
                sample,
                rate: range.rate_scale.to_f32().max(0.0) + range.rate_offset.to_f32().max(0.0),
            })
            .collect();
        self.engines.insert(from, EngineSound { a, b, ranges });
    }

    /// Plays an event of the source. Events without an effect do nothing.
    pub fn play(&mut self, event: u16, from: SourceId, source: Source, listeners: &[Listener]) {
        let (bank, number) = self.bank(event);
        let Some(bank) = bank else { return };
        let Some(found) = bank.events.get(&number) else {
            return;
        };
        let (kind, parameter) = (found.kind, found.params[0]);
        let (stoppable, spatial, dynamic) = (found.stoppable, found.spatial, found.dynamic);
        let rate = if kind == PLAY_PITCHED {
            let [_, a, b] = found.params.map(|raw| Fixed::from_raw(raw).to_f32());
            a * source.rpm + b
        } else {
            1.0
        };

        match kind {
            PLAY if bank.sequences.contains(&(parameter as u16)) => {
                self.music = Some(Music::Play);
                self.music_from = Some((from, event));
            }
            PLAY | PLAY_PITCHED => {
                let Some(sample) = bank.samples.get(&(parameter as u16)).cloned() else {
                    return;
                };
                // The game starts a looping sound again on top of itself, and only the newer one
                // can then be stopped: the other plays on for the rest of the race.
                let looping = sample.loop_range.is_some();
                if looping && self.tracked.contains_key(&(from, event)) {
                    return;
                }
                let id = self.new_voice();
                let params = if spatial && !from.placeless() {
                    voice_params(&sample, source, listeners, 1.0, rate)
                } else {
                    let (left, right) = stereo_gains(MAX_EVENT_VOLUME * sample.volume, PAN_MIDDLE);
                    VoiceParams {
                        left,
                        right,
                        rate,
                        rear: 0.0,
                    }
                };
                self.commands.push(Command::Start {
                    id,
                    sample: sample.clone(),
                    params,
                });
                if stoppable || dynamic {
                    let follows = spatial && dynamic && !from.placeless();
                    self.tracked.insert(
                        (from, event),
                        Tracked {
                            id,
                            sample,
                            follows,
                        },
                    );
                }
            }
            STOP => {
                let target = (event & PATCH_BANK) | parameter as u16;
                if self.music_from == Some((from, target)) {
                    self.stop_music();
                }
                if let Some(tracked) = self.tracked.remove(&(from, target)) {
                    self.stop_voice(tracked.id);
                }
            }
            EFFECT => self.commands.push(Command::Effect(parameter as u8)),
            _ => {}
        }
    }

    /// Stops a voice; one the mixer has not been given yet never starts.
    fn stop_voice(&mut self, voice: VoiceId) {
        let waiting = self
            .commands
            .iter()
            .position(|command| matches!(command, Command::Start { id, .. } if *id == voice));
        match waiting {
            Some(at) => {
                self.commands.remove(at);
            }
            None => self.commands.push(Command::Stop(voice)),
        }
    }

    /// Stops what a source plays (`Tue Sons …`).
    pub fn stop_source(&mut self, from: SourceId) {
        let ids: Vec<VoiceId> = self
            .tracked
            .iter()
            .filter(|((source, _), _)| *source == from)
            .map(|(_, tracked)| tracked.id)
            .collect();
        self.tracked.retain(|(source, _), _| *source != from);
        self.commands.extend(ids.into_iter().map(Command::Stop));
        if self.music_from.is_some_and(|(source, _)| source == from) {
            self.stop_music();
        }
    }

    fn stop_music(&mut self) {
        self.music = Some(Music::Stop);
        self.music_from = None;
    }

    /// What the music should do since last asked, if anything changed.
    pub fn take_music(&mut self) -> Option<Music> {
        self.music.take()
    }

    /// One tick of the sounds that move with their source: the game sets their level each frame,
    /// here the mixer glides to it.
    pub fn update_sounds(&mut self, source: impl Fn(SourceId) -> Source, listeners: &[Listener]) {
        for ((from, _), tracked) in &self.tracked {
            if tracked.follows {
                let params = voice_params(&tracked.sample, source(*from), listeners, 1.0, 1.0);
                self.commands.push(Command::Update {
                    id: tracked.id,
                    params,
                });
            }
        }
    }

    /// One tick of a car's engine: its voices follow the car.
    pub fn update_engine(&mut self, from: SourceId, source: Source, listeners: &[Listener]) {
        let Some(engine) = self.engines.get_mut(&from) else {
            return;
        };
        let key = engine.a * source.rpm + engine.b;
        for voice in &mut engine.ranges {
            let (share, rate) = envelope(&voice.range, key);
            if let Some(rate) = rate {
                voice.rate = rate;
            }
            let level = f32::from(voice.range.volume_max) / VOLUME_MAX_SCALE * share;
            let params = voice_params(&voice.sample, source, listeners, level, voice.rate);
            self.commands.push(Command::Update {
                id: voice.id,
                params,
            });
        }
    }

    /// Starts a car's engine voices. Call once, when the race starts.
    pub fn start_engine(&mut self, from: SourceId, source: Source, listeners: &[Listener]) {
        let Some(engine) = self.engines.get_mut(&from) else {
            return;
        };
        let key = engine.a * source.rpm + engine.b;
        for voice in &mut engine.ranges {
            let (share, rate) = envelope(&voice.range, key);
            if let Some(rate) = rate {
                voice.rate = rate;
            }
            let level = f32::from(voice.range.volume_max) / VOLUME_MAX_SCALE * share;
            let params = voice_params(&voice.sample, source, listeners, level, voice.rate);
            self.commands.push(Command::Start {
                id: voice.id,
                sample: voice.sample.clone(),
                params,
            });
        }
    }

    /// Takes the commands so far.
    pub fn drain(&mut self) -> impl Iterator<Item = Command> + '_ {
        self.commands.drain(..)
    }
}

/// The listener nearest to a position, or one at the origin if there is none. Split screen
/// hears each sound from the nearer view's camera; a sound changing sides glides like any
/// other change.
fn nearest(listeners: &[Listener], position: [f32; 3]) -> Listener {
    let distance = |listener: &&Listener| -> f32 {
        (0..3)
            .map(|i| (position[i] - listener.position[i]).powi(2))
            .sum()
    };
    listeners
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .copied()
        .unwrap_or_default()
}

/// Volume of a sound with no position, and its pan.
const MAX_EVENT_VOLUME: f32 = 127.0;
const PAN_MIDDLE: f32 = 64.0;

fn voice_params(
    sample: &Sample,
    source: Source,
    listeners: &[Listener],
    level: f32,
    rate: f32,
) -> VoiceParams {
    let listener = nearest(listeners, source.position);
    let offset = std::array::from_fn(|i| source.position[i] - listener.position[i]);
    let volume = gain_of(offset) * sample.volume * level;
    let (left, right) = stereo_gains(volume, pan_of(offset, listener.right));
    let rate = rate * doppler(offset, source.velocity, listener.velocity);
    let rear = rear_of(offset, listener.forward);
    VoiceParams {
        left,
        right,
        rate,
        rear,
    }
}

/// A range's share of its volume at a key, and its rate. The rate is `None` where the formula gives
/// none: the game then jumps to 1 and silences the voice, here it just goes silent.
fn envelope(range: &SplitRange, key: f32) -> (f32, Option<f32>) {
    let [a, b, c, d] = range.keys.map(Fixed::to_f32);
    let share = if key < a || key > d {
        0.0
    } else if key < b {
        (key - a) / (b - a)
    } else if key <= c {
        1.0
    } else {
        (d - key) / (d - c)
    };
    let rate = key * range.rate_scale.to_f32() + range.rate_offset.to_f32();
    if rate > 0.0 {
        (share, Some(rate))
    } else {
        (0.0, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_formats::sound::{Resource, ResourceKind};
    use open_pod_math::Fixed;

    const SAMPLE_ID: u16 = 7;
    const PLAY_EVENT: u16 = 3;
    const LOOP_ID: u16 = 8;
    const LOOP_EVENT: u16 = 9;
    const EFFECT_EVENT: u16 = 10;
    const STOP_EVENT: u16 = 4;
    const SILENT_EVENT: u16 = 5;
    const ENGINE_EVENT: u16 = 6;
    const SEQUENCE_ID: u16 = 11;
    const MUSIC_EVENT: u16 = 20;
    const STOP_MUSIC_EVENT: u16 = 27;
    const PITCHED_EVENT: u16 = 22;

    fn event(id: u16, kind: i32, params: [i32; 3]) -> Event {
        Event {
            id,
            name: String::new(),
            kind,
            params,
            spatial: true,
            dynamic: true,
            stoppable: true,
        }
    }

    fn range() -> SplitRange {
        SplitRange {
            resource: SAMPLE_ID,
            volume_max: 127,
            keys: [1.0, 2.0, 4.0, 8.0].map(Fixed::from_f32),
            rate_scale: Fixed::from_f32(0.5),
            rate_offset: Fixed::ZERO,
        }
    }

    /// A bank with one sound, and holes between its event ids, like FIX.MEG.
    fn bank() -> SoundBank {
        SoundBank {
            resources: vec![
                Resource {
                    id: SAMPLE_ID,
                    description: String::new(),
                    kind: ResourceKind::Sample,
                    volume: 127,
                    looping: false,
                    start: 0,
                    length: 4,
                    frequency: 22050,
                    loop_start: 0,
                    loop_length: 0,
                },
                Resource {
                    id: SEQUENCE_ID,
                    description: String::new(),
                    kind: ResourceKind::Other(SEQUENCE),
                    volume: 127,
                    looping: false,
                    start: 0,
                    length: 0,
                    frequency: 0,
                    loop_start: 0,
                    loop_length: 0,
                },
                Resource {
                    id: LOOP_ID,
                    description: String::new(),
                    kind: ResourceKind::Sample,
                    volume: 127,
                    looping: true,
                    start: 0,
                    length: 4,
                    frequency: 22050,
                    loop_start: 0,
                    loop_length: 4,
                },
            ],
            splits: vec![Split {
                id: 0,
                description: String::new(),
                ranges: vec![range()],
            }],
            events: vec![
                event(PLAY_EVENT, PLAY, [i32::from(SAMPLE_ID), 0, 0]),
                event(STOP_EVENT, STOP, [i32::from(PLAY_EVENT), 0, 0]),
                event(ENGINE_EVENT, ENGINE, [0, 65536, 65536]),
                event(LOOP_EVENT, PLAY, [i32::from(LOOP_ID), 0, 0]),
                event(EFFECT_EVENT, EFFECT, [2, 0, 0]),
                event(MUSIC_EVENT, PLAY, [i32::from(SEQUENCE_ID), 0, 0]),
                event(STOP_MUSIC_EVENT, STOP, [i32::from(MUSIC_EVENT), 0, 0]),
                // a = 0.5, b = 0.25.
                event(
                    PITCHED_EVENT,
                    PLAY_PITCHED,
                    [i32::from(SAMPLE_ID), 0x8000, 0x4000],
                ),
            ],
            samples: vec![1, 2, 3, 4],
        }
    }

    fn director() -> Director {
        Director::new(&bank(), None)
    }

    fn commands(director: &mut Director) -> Vec<Command> {
        director.drain().collect()
    }

    /// FIX.MEG's "lance sequence CD" (20) asks for the music, as a speaker plays it; stopping the
    /// speaker or "Stop CD" (27) ends it. Nothing goes to the mixer.
    #[test]
    fn the_cd_sequence_asks_for_the_music() {
        let mut d = director();
        let speaker = SourceId::Speaker(0);
        d.play(
            MUSIC_EVENT,
            speaker,
            Source::default(),
            &[Listener::default()],
        );
        assert_eq!(d.take_music(), Some(Music::Play));
        assert_eq!(d.take_music(), None);
        assert!(commands(&mut d).is_empty());

        d.stop_source(SourceId::Speaker(1));
        assert_eq!(d.take_music(), None);
        d.stop_source(speaker);
        assert_eq!(d.take_music(), Some(Music::Stop));

        d.play(
            MUSIC_EVENT,
            speaker,
            Source::default(),
            &[Listener::default()],
        );
        d.play(
            STOP_MUSIC_EVENT,
            speaker,
            Source::default(),
            &[Listener::default()],
        );
        assert_eq!(d.take_music(), Some(Music::Stop));
    }

    #[test]
    fn an_event_starts_its_sample() {
        let mut d = director();
        d.play(
            PLAY_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        assert!(matches!(commands(&mut d)[..], [Command::Start { .. }]));
    }

    #[test]
    fn a_stop_event_ends_the_sound_of_its_event() {
        let mut d = director();
        d.play(
            PLAY_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        let started = commands(&mut d);
        let Command::Start { id, .. } = started[0] else {
            panic!("{started:?}");
        };

        d.play(
            STOP_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );

        assert!(matches!(commands(&mut d)[..], [Command::Stop(stopped)] if stopped == id));
    }

    #[test]
    fn a_stop_without_a_running_sound_does_nothing() {
        let mut d = director();
        d.play(
            STOP_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        assert!(commands(&mut d).is_empty());
    }

    /// The first release's throttle sounds: the rate is `a · rpm + b` as they start.
    #[test]
    fn a_pitched_event_starts_at_the_engine_s_rate() {
        let mut d = director();
        let source = Source {
            rpm: 3.0,
            ..Source::default()
        };
        d.play(
            PITCHED_EVENT,
            SourceId::Car(0),
            source,
            &[Listener::default()],
        );

        let list = commands(&mut d);
        assert!(
            matches!(list[..], [Command::Start { params, .. }] if (params.rate - 1.75).abs() < f32::EPSILON),
            "{list:?}"
        );
    }

    /// In neutral the game starts the release's sound and stops it in the same tick, for as long
    /// as the revs fall: none of it is heard.
    #[test]
    fn a_sound_stopped_in_the_tick_it_starts_is_not_heard() {
        let mut d = director();
        for event in [PLAY_EVENT, STOP_EVENT] {
            d.play(
                event,
                SourceId::Car(0),
                Source::default(),
                &[Listener::default()],
            );
        }
        assert!(commands(&mut d).is_empty());
    }

    /// Gold's FIX.MEG has no events 21 and 22, which all cars name for their throttle: the game
    /// ignores them.
    #[test]
    fn an_event_missing_from_the_bank_does_nothing() {
        let mut d = director();
        d.play(
            SILENT_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        assert!(commands(&mut d).is_empty());
    }

    #[test]
    fn each_sound_gets_a_new_number() {
        let mut d = director();
        d.play(
            PLAY_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        d.play(
            PLAY_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        let ids: Vec<_> = commands(&mut d)
            .into_iter()
            .map(|command| match command {
                Command::Start { id, .. } => id,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn the_engine_key_follows_the_rpm_and_sets_the_rate() {
        let mut d = director();
        d.set_engine(SourceId::Car(0), ENGINE_EVENT);
        d.start_engine(SourceId::Car(0), Source::default(), &[Listener::default()]);
        commands(&mut d);

        // key = 1 · 3 + 1 = 4, so rate = 2.
        let source = Source {
            rpm: 3.0,
            ..Source::default()
        };
        d.update_engine(SourceId::Car(0), source, &[Listener::default()]);

        let list = commands(&mut d);
        assert!(
            matches!(list[..], [Command::Update { params, .. }] if (params.rate - 2.0).abs() < f32::EPSILON)
        );
    }

    #[test]
    fn the_engine_voice_runs_on_silently_outside_its_range() {
        let mut d = director();
        d.set_engine(SourceId::Car(0), ENGINE_EVENT);
        d.start_engine(SourceId::Car(0), Source::default(), &[Listener::default()]);
        commands(&mut d);

        let source = Source {
            rpm: 100.0,
            ..Source::default()
        };
        d.update_engine(SourceId::Car(0), source, &[Listener::default()]);

        // An update to silence, not a stop: coming back does not restart it from the top.
        assert!(matches!(
            commands(&mut d)[..],
            [Command::Update { params, .. }] if params.left == 0.0 && params.right == 0.0
        ));
    }

    #[test]
    fn an_effect_event_sets_the_effect() {
        let mut d = director();
        d.play(
            EFFECT_EVENT,
            SourceId::Car(0),
            Source::default(),
            &[Listener::default()],
        );
        assert!(matches!(commands(&mut d)[..], [Command::Effect(2)]));
    }

    #[test]
    fn a_loop_already_playing_is_not_started_again() {
        let mut d = director();
        let speaker = SourceId::Speaker(1);
        d.play(
            LOOP_EVENT,
            speaker,
            Source::default(),
            &[Listener::default()],
        );
        d.play(
            LOOP_EVENT,
            speaker,
            Source::default(),
            &[Listener::default()],
        );
        assert_eq!(commands(&mut d).len(), 1);
    }

    #[test]
    fn stopping_a_source_stops_its_sounds_only() {
        let mut d = director();
        d.play(
            LOOP_EVENT,
            SourceId::Speaker(1),
            Source::default(),
            &[Listener::default()],
        );
        d.play(
            LOOP_EVENT,
            SourceId::Speaker(2),
            Source::default(),
            &[Listener::default()],
        );
        commands(&mut d);

        d.stop_source(SourceId::Speaker(1));

        assert!(matches!(commands(&mut d)[..], [Command::Stop(_)]));
        // Stopped, it may start again.
        d.play(
            LOOP_EVENT,
            SourceId::Speaker(1),
            Source::default(),
            &[Listener::default()],
        );
        assert!(matches!(commands(&mut d)[..], [Command::Start { .. }]));
    }

    #[test]
    fn a_moving_sound_follows_its_source() {
        let mut d = director();
        let far = Source {
            position: [200.0, 0.0, 0.0],
            ..Source::default()
        };
        d.play(
            LOOP_EVENT,
            SourceId::Speaker(0),
            far,
            &[Listener::default()],
        );
        let Command::Start { params: before, .. } = commands(&mut d)[0].clone() else {
            panic!();
        };

        d.update_sounds(|_| Source::default(), &[Listener::default()]);

        let Command::Update { params: after, .. } = commands(&mut d)[0].clone() else {
            panic!();
        };
        assert!(after.left > before.left * 5.0, "{before:?} {after:?}");
    }

    /// Split screen: a sound is heard from the nearer camera, at that camera's distance.
    #[test]
    fn a_sound_is_heard_from_the_nearest_listener() {
        let at = |x: f32| Listener {
            position: [x, 0.0, 0.0],
            ..Listener::default()
        };
        let source = Source {
            position: [100.0, 0.0, 0.0],
            ..Source::default()
        };
        let level = |listeners: &[Listener]| {
            let mut d = director();
            d.play(PLAY_EVENT, SourceId::Car(1), source, listeners);
            match commands(&mut d)[..] {
                [Command::Start { params, .. }] => params.left + params.right,
                ref other => panic!("{other:?}"),
            }
        };
        let (near, far) = (level(&[at(95.0)]), level(&[at(0.0)]));
        assert!(near > far, "{near} {far}");
        assert_eq!(level(&[at(0.0), at(95.0)]), near);
        assert_eq!(level(&[at(95.0), at(0.0)]), near);
    }

    #[test]
    fn the_envelope_fades_in_and_out() {
        let range = range();
        assert_eq!(envelope(&range, 0.5).0, 0.0);
        assert_eq!(envelope(&range, 1.5).0, 0.5);
        assert_eq!(envelope(&range, 3.0).0, 1.0);
        assert_eq!(envelope(&range, 6.0).0, 0.5);
        assert_eq!(envelope(&range, 9.0).0, 0.0);
    }
}
