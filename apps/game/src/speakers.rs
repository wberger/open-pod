// SPDX-License-Identifier: GPL-3.0-or-later
//! The one sound output of the game (raylib has one device): the menus' sounds, a race's, a film's
//! and the music, mixed. The pause holds the race's sounds and the music where they stand while the
//! pause menu's clicks play.
//!
//! ```text
//!  menus ── Command ──▶ menu mixer ──┐
//!  race ─── Feed ─────▶ race mixer ──┼─ + ─▶ device
//!  film ─── frames ───▶ queue ───────┘  (held: the race left out, standing still)
//!  music ── decoder thread ─▶ queue ──── + ─▶ device   (at the music's volume; held too)
//! ```
//!
//! The effects' volume scales the game's sounds and the films, as the original sets the device's;
//! the music has its own (the CD's line); normal stereo swaps the game's sounds' sides, not a
//! film's; Dolby mixes the game's sounds with a surround track.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use open_pod_audio::{Command, Mixer, Music, Surround};
use open_pod_menu::{Dolby, MAX_VOLUME, SoundSettings, Stereo};
use open_pod_render::AudioOutput;

use crate::music::MusicSound;

/// The device's rate.
pub(crate) const OUTPUT_RATE: u32 = 48_000;

/// Whether the race is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RaceSound {
    Playing,
    /// Silent, its sounds standing still: the pause.
    Held,
}

/// What a race sends.
enum Feed {
    Command(Command),
    /// A new race: the last one's sounds and effect go.
    Restart,
}

/// Interleaved stereo.
const CHANNELS: usize = 2;
const MILLISECONDS: u64 = 1000;

/// A film's sound: the player queues it, the device plays it and counts what it played, which is
/// the film's clock, as the original's is its sound's position.
#[derive(Clone, Default)]
pub(crate) struct FilmSound {
    queue: Arc<Mutex<VecDeque<f32>>>,
    /// Frames played.
    played: Arc<AtomicU64>,
}

impl FilmSound {
    /// Queues interleaved stereo frames.
    pub(crate) fn queue(&self, frames: &[f32]) {
        self.lock().extend(frames);
    }

    /// Played so far.
    pub(crate) fn played_ms(&self) -> u32 {
        (self.played.load(Ordering::Relaxed) * MILLISECONDS / u64::from(OUTPUT_RATE)) as u32
    }

    /// Queued, not yet played.
    pub(crate) fn queued_ms(&self) -> u32 {
        let frames = (self.lock().len() / CHANNELS) as u64;
        (frames * MILLISECONDS / u64::from(OUTPUT_RATE)) as u32
    }

    /// Silence, the clock back at 0: for the next film.
    pub(crate) fn stop(&self) {
        self.lock().clear();
        self.played.store(0, Ordering::Relaxed);
    }

    /// The device's side: adds what is queued, up to a block.
    fn play(&self, block: &mut [f32]) {
        let mut queue = self.lock();
        let count = block.len().min(queue.len());
        for (out, sample) in block.iter_mut().zip(queue.drain(..count)) {
            *out += sample;
        }
        self.played
            .fetch_add((count / CHANNELS) as u64, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<f32>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The options' volume and sides, as the device thread reads them.
#[derive(Clone)]
pub(crate) struct SoundOutput {
    volume: Arc<AtomicU8>,
    music_volume: Arc<AtomicU8>,
    swapped: Arc<AtomicBool>,
    dolby: Arc<AtomicBool>,
}

impl Default for SoundOutput {
    fn default() -> Self {
        Self::new(SoundSettings::default())
    }
}

impl SoundOutput {
    fn new(sound: SoundSettings) -> Self {
        let output = Self {
            volume: Arc::default(),
            music_volume: Arc::default(),
            swapped: Arc::default(),
            dolby: Arc::default(),
        };
        output.set(sound);
        output
    }

    pub(crate) fn set(&self, sound: SoundSettings) {
        self.volume.store(sound.effects_volume, Ordering::Relaxed);
        self.music_volume
            .store(sound.music_volume, Ordering::Relaxed);
        self.swapped
            .store(sound.stereo == Stereo::Normal, Ordering::Relaxed);
        self.dolby
            .store(sound.dolby == Dolby::On, Ordering::Relaxed);
    }

    fn gain(&self) -> f32 {
        f32::from(self.volume.load(Ordering::Relaxed)) / f32::from(MAX_VOLUME)
    }

    fn music_gain(&self) -> f32 {
        f32::from(self.music_volume.load(Ordering::Relaxed)) / f32::from(MAX_VOLUME)
    }

    fn swapped(&self) -> bool {
        self.swapped.load(Ordering::Relaxed)
    }

    fn surround(&self) -> Surround {
        if self.dolby.load(Ordering::Relaxed) {
            Surround::On
        } else {
            Surround::Off
        }
    }
}

/// The device and the ways to it. Without a device everything is dropped silently.
pub(crate) struct Speakers {
    output: Option<AudioOutput>,
    race: Sender<Feed>,
    menu: Sender<Command>,
    film: FilmSound,
    held: Arc<AtomicBool>,
    output_settings: SoundOutput,
    music: MusicSound,
}

impl Speakers {
    /// Opens the device, if there is one, and the music's file, if given.
    pub(crate) fn start(music: Option<std::path::PathBuf>) -> Self {
        let (race, race_feed) = mpsc::channel();
        let (menu, menu_feed) = mpsc::channel();
        let held = Arc::new(AtomicBool::new(false));
        let film = FilmSound::default();
        let output_settings = SoundOutput::default();
        let mut sound = MusicSound::default();
        let mut mix = Mix::new(
            race_feed,
            menu_feed,
            film.clone(),
            held.clone(),
            output_settings.clone(),
        )
        .with_music(sound.clone());
        let output = AudioOutput::start(OUTPUT_RATE, move |block| mix.render(block));
        // Without a device the music would only fill its queue.
        if let Some(path) = music.filter(|_| output.is_some()) {
            sound.decode(path);
        }
        Self {
            output,
            race,
            menu,
            film,
            held,
            output_settings,
            music: sound,
        }
    }

    /// There is music to play.
    pub(crate) fn music_present(&self) -> bool {
        self.music.present()
    }

    /// The race music plays or stops.
    pub(crate) fn music(&self, music: Music) {
        self.music.request(music);
    }

    /// Where the options' sound settings go.
    pub(crate) fn output_settings(&self) -> &SoundOutput {
        &self.output_settings
    }

    /// A film's way to the device.
    pub(crate) fn film(&self) -> &FilmSound {
        &self.film
    }

    /// A device is there: sounds are worth loading.
    pub(crate) fn on(&self) -> bool {
        self.output.is_some()
    }

    /// The menus' way to the device.
    pub(crate) fn menu(&self) -> Sender<Command> {
        self.menu.clone()
    }

    /// One of the race's sounds. Only fails when the device's thread has gone, and then nothing
    /// can be heard anyway.
    pub(crate) fn race(&self, command: Command) {
        let _ = self.race.send(Feed::Command(command));
    }

    /// The race's sounds so far end, its effect with them.
    pub(crate) fn new_race(&self) {
        let _ = self.race.send(Feed::Restart);
        self.music.request(Music::Stop);
        self.held.store(false, Ordering::Relaxed);
    }

    pub(crate) fn set_race(&self, sound: RaceSound) {
        self.held.store(sound == RaceSound::Held, Ordering::Relaxed);
    }

    /// Blocks that came too late so far: gaps in the sound, if not 0.
    pub(crate) fn late_blocks(&self) -> u64 {
        self.output.as_ref().map_or(0, AudioOutput::late_blocks)
    }
}

/// The device thread's side.
struct Mix {
    race: Mixer,
    menu: Mixer,
    race_feed: Receiver<Feed>,
    menu_feed: Receiver<Command>,
    film: FilmSound,
    held: Arc<AtomicBool>,
    output: SoundOutput,
    music: MusicSound,
    /// The race's block before it is added.
    scratch: Vec<f32>,
}

impl Mix {
    fn new(
        race_feed: Receiver<Feed>,
        menu_feed: Receiver<Command>,
        film: FilmSound,
        held: Arc<AtomicBool>,
        output: SoundOutput,
    ) -> Self {
        Self {
            race: Mixer::new(OUTPUT_RATE),
            menu: Mixer::new(OUTPUT_RATE),
            race_feed,
            menu_feed,
            film,
            held,
            output,
            music: MusicSound::default(),
            scratch: Vec::new(),
        }
    }

    /// Where the music comes from.
    fn with_music(mut self, music: MusicSound) -> Self {
        self.music = music;
        self
    }

    fn render(&mut self, block: &mut [f32]) {
        while let Ok(feed) = self.race_feed.try_recv() {
            match feed {
                Feed::Command(command) => self.race.apply(command),
                Feed::Restart => self.race = Mixer::new(OUTPUT_RATE),
            }
        }
        while let Ok(command) = self.menu_feed.try_recv() {
            self.menu.apply(command);
        }

        let surround = self.output.surround();
        self.race.set_surround(surround);
        self.menu.set_surround(surround);

        self.menu.mix(block);
        if !self.held.load(Ordering::Relaxed) {
            self.scratch.resize(block.len(), 0.0);
            self.race.mix(&mut self.scratch);
            for (out, race) in block.iter_mut().zip(&self.scratch) {
                *out += race;
            }
        }
        if self.output.swapped() {
            for frame in block.as_chunks_mut::<CHANNELS>().0 {
                frame.swap(0, 1);
            }
        }
        self.film.play(block);

        let gain = self.output.gain();
        for sample in block.iter_mut() {
            *sample *= gain;
        }
        // The pause holds the music where it is, as the game pauses the CD.
        if !self.held.load(Ordering::Relaxed) {
            self.music.play(block, self.output.music_gain());
        }
    }
}

#[cfg(test)]
mod tests {
    use open_pod_audio::{Sample, VoiceId, VoiceParams};

    use super::*;

    /// A second of a constant level.
    fn tone(level: f32) -> Command {
        Command::Start {
            id: VoiceId(1),
            sample: Arc::new(Sample {
                resource: 0,
                frames: vec![level; OUTPUT_RATE as usize],
                loop_range: None,
                rate: OUTPUT_RATE as f32,
                volume: 1.0,
            }),
            params: VoiceParams {
                left: 1.0,
                right: 1.0,
                rate: 1.0,
                rear: 0.0,
            },
        }
    }

    fn level(block: &[f32]) -> f32 {
        block.iter().copied().fold(0.0, f32::max)
    }

    /// Held, the race is silent and the menus' click still plays; a new race starts silent.
    #[test]
    fn the_pause_holds_the_race_not_the_menus() {
        let (race, race_feed) = mpsc::channel();
        let (menu, menu_feed) = mpsc::channel();
        let held = Arc::new(AtomicBool::new(false));
        let mut mix = Mix::new(
            race_feed,
            menu_feed,
            FilmSound::default(),
            held.clone(),
            SoundOutput::default(),
        );
        let mut block = vec![0.0; 256];

        race.send(Feed::Command(tone(0.25))).unwrap();
        mix.render(&mut block);
        let race_only = level(&block);
        assert!(race_only > 0.0);

        held.store(true, Ordering::Relaxed);
        mix.render(&mut block);
        assert_eq!(level(&block), 0.0);
        menu.send(tone(0.5)).unwrap();
        mix.render(&mut block);
        assert!(level(&block) > 0.0);

        race.send(Feed::Restart).unwrap();
        held.store(false, Ordering::Relaxed);
        menu.send(Command::Stop(VoiceId(1))).unwrap();
        for _ in 0..50 {
            mix.render(&mut block);
        }
        assert_eq!(level(&block), 0.0);
    }

    /// The options' volume scales everything; normal stereo swaps the game's sounds' sides,
    /// not a film's.
    #[test]
    fn the_options_set_the_volume_and_the_sides() {
        let (race, race_feed) = mpsc::channel();
        let (_menu, menu_feed) = mpsc::channel();
        let film = FilmSound::default();
        let output = SoundOutput::default();
        let mut mix = Mix::new(
            race_feed,
            menu_feed,
            film.clone(),
            Arc::default(),
            output.clone(),
        );
        let mut block = vec![0.0; 256];

        let mut left_only = tone(0.5);
        if let Command::Start { params, .. } = &mut left_only {
            params.right = 0.0;
        }
        race.send(Feed::Command(left_only)).unwrap();
        output.set(SoundSettings {
            effects_volume: 50,
            stereo: Stereo::Normal,
            ..SoundSettings::default()
        });
        for _ in 0..50 {
            mix.render(&mut block);
        }
        let (left, right) = (block[block.len() - 2], block[block.len() - 1]);
        assert_eq!(left, 0.0);
        assert!((right - 0.25).abs() < 1e-3, "{right}");

        race.send(Feed::Restart).unwrap();
        film.queue(&[0.5, 0.0]);
        mix.render(&mut block);
        assert_eq!(block[..2], [0.25, 0.0]);
    }

    /// The music plays at its own volume, on its sides; the pause holds it where it is, as the game
    /// pauses the CD, and it goes on from there.
    #[test]
    fn the_music_has_its_own_volume_and_pauses() {
        let (_race, race_feed) = mpsc::channel();
        let (_menu, menu_feed) = mpsc::channel();
        let output = SoundOutput::default();
        let music = MusicSound::default();
        let held = Arc::new(AtomicBool::new(true));
        let mut mix = Mix::new(
            race_feed,
            menu_feed,
            FilmSound::default(),
            held.clone(),
            output.clone(),
        )
        .with_music(music.clone());
        output.set(SoundSettings {
            music_volume: 50,
            effects_volume: 0,
            stereo: Stereo::Normal,
            ..SoundSettings::default()
        });

        music.queue(&[0.5, 0.0]);
        let mut block = vec![0.0; 4];
        mix.render(&mut block);
        assert_eq!(block, [0.0; 4], "held");
        held.store(false, Ordering::Relaxed);
        mix.render(&mut block);
        assert_eq!(block, [0.25, 0.0, 0.0, 0.0]);
    }

    /// A film's sound plays as queued; its clock counts the frames played and stops when they
    /// run out.
    #[test]
    fn a_film_plays_its_queue_and_counts_it() {
        let (_race, race_feed) = mpsc::channel();
        let (_menu, menu_feed) = mpsc::channel();
        let film = FilmSound::default();
        let mut mix = Mix::new(
            race_feed,
            menu_feed,
            film.clone(),
            Arc::default(),
            SoundOutput::default(),
        );

        // 60 ms of stereo, played in 40 ms blocks.
        let frames = OUTPUT_RATE as usize * 60 / 1000;
        film.queue(&vec![0.5; frames * CHANNELS]);
        assert_eq!(film.queued_ms(), 60);
        let mut block = vec![0.0; OUTPUT_RATE as usize * 40 / 1000 * CHANNELS];
        mix.render(&mut block);
        assert_eq!(film.played_ms(), 40);
        assert_eq!(block, vec![0.5; block.len()]);

        mix.render(&mut block);
        assert_eq!(film.played_ms(), 60);
        assert_eq!(block[block.len() / 2..], [0.0; 1920][..]);
        mix.render(&mut block);
        assert_eq!(film.played_ms(), 60);

        film.stop();
        assert_eq!((film.played_ms(), film.queued_ms()), (0, 0));
    }
}
