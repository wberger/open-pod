// SPDX-License-Identifier: GPL-3.0-or-later
//! The race music: the CD's track 2, which GOG's release plays from `Track02.mp3`. A thread decodes
//! the file ahead into a queue the device plays; at the file's end it starts again, as the CD
//! sequence loops.
//!
//! ```text
//!  director ─ Music::Play/Stop ─▶ decoder thread ─ frames ─▶ queue ─▶ device (music volume)
//! ```

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use open_pod_audio::Music;
use open_pod_video::Music as MusicFile;

use crate::speakers::OUTPUT_RATE;

/// Interleaved stereo.
const CHANNELS: usize = 2;
/// Decoded ahead of the device: half a second.
const LEAD_FRAMES: usize = OUTPUT_RATE as usize / 2;
/// How long the thread sleeps with the queue full or nothing to play.
const IDLE: Duration = Duration::from_millis(20);

/// Whether the race music plays, when the game folder has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Playback {
    On,
    Off,
}

/// The music's way to the device. Without a file it stays silent.
#[derive(Clone, Default)]
pub(crate) struct MusicSound {
    queue: Arc<Mutex<VecDeque<f32>>>,
    /// To the decoder thread.
    requests: Option<Sender<Music>>,
}

impl MusicSound {
    /// Starts the decoder thread for the file.
    pub(crate) fn decode(&mut self, path: PathBuf) {
        let (requests, incoming) = mpsc::channel();
        let queue = self.queue.clone();
        let spawned = thread::Builder::new()
            .name("music".into())
            .spawn(move || decode(&path, &incoming, &queue));
        match spawned {
            Ok(_) => self.requests = Some(requests),
            Err(error) => log::warn!("no music: {error}"),
        }
    }

    /// There is music to play.
    pub(crate) fn present(&self) -> bool {
        self.requests.is_some()
    }

    /// Plays from the start, or stops. Only fails when the thread has gone: then there is no
    /// music anyway.
    pub(crate) fn request(&self, music: Music) {
        if let Some(requests) = &self.requests {
            let _ = requests.send(music);
        }
    }

    /// The device's side: adds what is queued, up to a block, at `gain`.
    pub(crate) fn play(&self, block: &mut [f32], gain: f32) {
        let mut queue = self.lock();
        let count = block.len().min(queue.len());
        for (out, sample) in block.iter_mut().zip(queue.drain(..count)) {
            *out += sample * gain;
        }
    }

    #[cfg(test)]
    pub(crate) fn queue(&self, frames: &[f32]) {
        self.lock().extend(frames);
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<f32>> {
        lock(&self.queue)
    }
}

fn lock(queue: &Mutex<VecDeque<f32>>) -> MutexGuard<'_, VecDeque<f32>> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The decoder thread: follows the requests, keeps the queue [`LEAD_FRAMES`] ahead, and
/// opens the file again at its end. Ends with the speakers.
fn decode(path: &Path, requests: &Receiver<Music>, queue: &Mutex<VecDeque<f32>>) {
    let mut file: Option<MusicFile> = None;
    loop {
        // Waits for a request only with nothing to decode.
        let busy = file.is_some() && lock(queue).len() / CHANNELS < LEAD_FRAMES;
        let request = if busy {
            match requests.try_recv() {
                Ok(music) => Some(music),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        } else {
            match requests.recv_timeout(IDLE) {
                Ok(music) => Some(music),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        if let Some(music) = request {
            lock(queue).clear();
            file = match music {
                Music::Play => open(path),
                Music::Stop => None,
            };
            continue;
        }

        if busy && let Some(playing) = &mut file {
            match playing.decode() {
                Ok(Some(frames)) => lock(queue).extend(frames),
                Ok(None) => file = open(path),
                Err(error) => {
                    log::warn!("music stopped: {error}");
                    file = None;
                }
            }
        }
    }
}

fn open(path: &Path) -> Option<MusicFile> {
    MusicFile::open(path, OUTPUT_RATE)
        .inspect_err(|error| log::warn!("music {} not played: {error}", path.display()))
        .ok()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use open_pod_data::{DirSource, GameData};

    use super::*;

    /// The GOG release's game folder in this repository.
    const GOG_DATA: &str = "context/POD2_0_GOG/DATA";
    const PATIENCE: Duration = Duration::from_secs(5);

    fn gog_music() -> Option<PathBuf> {
        let cwd = std::env::current_dir().ok()?;
        let found = cwd
            .ancestors()
            .map(|dir| dir.join(GOG_DATA))
            .find(|dir| dir.is_dir())
            .and_then(|dir| GameData::new(DirSource::new(dir)).music_path());
        if found.is_none() {
            eprintln!("GOG data not found; skipping real-data test");
        }
        found
    }

    fn waits_for(sound: &MusicSound, done: impl Fn(usize) -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if done(sound.lock().len()) {
                return true;
            }
            thread::sleep(IDLE);
        }
        false
    }

    /// Played, the thread decodes ahead and no further; stopped, the queue empties.
    #[test]
    fn the_thread_decodes_ahead_and_stops() {
        let Some(path) = gog_music() else { return };
        let mut sound = MusicSound::default();
        sound.decode(path);
        assert!(sound.present());
        thread::sleep(IDLE * 3);
        assert_eq!(sound.lock().len(), 0, "nothing before it is asked");

        sound.request(Music::Play);
        assert!(waits_for(&sound, |queued| queued / CHANNELS >= LEAD_FRAMES));
        thread::sleep(IDLE * 3);
        // Ahead by a lead and the last decoded piece at most.
        assert!(sound.lock().len() / CHANNELS < LEAD_FRAMES * 2);

        sound.request(Music::Stop);
        assert!(waits_for(&sound, |queued| queued == 0));
    }
}
