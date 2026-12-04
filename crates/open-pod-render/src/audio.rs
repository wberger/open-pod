// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use raylib::ffi;

/// Frames per block. The device holds two blocks: about 43 ms from a command to the speakers, where
/// the game queues 100 blocks of 10 ms, a full second.
const BLOCK_FRAMES: u32 = 1024;
/// Bits per sample, for float.
const SAMPLE_BITS: u32 = 32;
const CHANNELS: u32 = 2;
/// How often the thread looks for an empty block: well below a block's length.
const POLL: Duration = Duration::from_millis(2);

/// Plays what a function renders, on a thread of its own: a slow frame of the game cannot starve
/// the sound, and the sound cannot hold up the game. Stops when dropped.
pub struct AudioOutput {
    stop: Arc<AtomicBool>,
    late_blocks: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

/// raylib's stream: its calls take the device's own lock, so it may move to the audio thread.
struct Stream(ffi::AudioStream);

// SAFETY: see above; only the audio thread uses it until `AudioOutput::drop` has joined that thread.
#[allow(unsafe_code)]
unsafe impl Send for Stream {}

impl AudioOutput {
    /// Opens the default device at this rate, or returns `None` if there is none: the game then
    /// runs silent.
    pub fn start(rate: u32, mut render: impl FnMut(&mut [f32]) + Send + 'static) -> Option<Self> {
        // SAFETY: called once from the main thread; the stream is only used while the device is open.
        #[allow(unsafe_code)]
        let stream = unsafe {
            ffi::InitAudioDevice();
            if !ffi::IsAudioDeviceReady() {
                log::warn!("no audio device: running silent");
                return None;
            }
            ffi::SetAudioStreamBufferSizeDefault(BLOCK_FRAMES as i32);
            let stream = ffi::LoadAudioStream(rate, SAMPLE_BITS, CHANNELS);
            ffi::PlayAudioStream(stream);
            Stream(stream)
        };

        let stop = Arc::new(AtomicBool::new(false));
        let late_blocks = Arc::new(AtomicU64::new(0));
        let (thread_stop, thread_late) = (stop.clone(), late_blocks.clone());
        let thread = thread::spawn(move || {
            let stream = stream;
            let mut block = vec![0.0_f32; (BLOCK_FRAMES * CHANNELS) as usize];
            let mut first_blocks = 2;

            while !thread_stop.load(Ordering::Relaxed) {
                // SAFETY: the device stays open until this thread is joined.
                #[allow(unsafe_code)]
                let empty = unsafe { ffi::IsAudioStreamProcessed(stream.0) };
                if !empty {
                    thread::sleep(POLL);
                    continue;
                }

                render(&mut block);
                // SAFETY: as above; the block holds `BLOCK_FRAMES` frames of float samples.
                #[allow(unsafe_code)]
                unsafe {
                    ffi::UpdateAudioStream(stream.0, block.as_ptr().cast(), BLOCK_FRAMES as i32);
                }

                // Another empty block right after filling one: the device got ahead of us.
                #[allow(unsafe_code)]
                let behind = unsafe { ffi::IsAudioStreamProcessed(stream.0) };
                if first_blocks > 0 {
                    first_blocks -= 1;
                } else if behind {
                    thread_late.fetch_add(1, Ordering::Relaxed);
                }
            }

            // SAFETY: as above, and nothing uses the stream after this.
            #[allow(unsafe_code)]
            unsafe {
                ffi::UnloadAudioStream(stream.0);
            }
        });

        Some(Self {
            stop,
            late_blocks,
            thread: Some(thread),
        })
    }

    /// How many blocks came too late so far: gaps in the sound, if not 0.
    #[must_use]
    pub fn late_blocks(&self) -> u64 {
        self.late_blocks.load(Ordering::Relaxed)
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: the stream is gone with its thread; the device was opened in `start`.
        #[allow(unsafe_code)]
        unsafe {
            ffi::CloseAudioDevice();
        }
    }
}
