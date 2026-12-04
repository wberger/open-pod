// SPDX-License-Identifier: GPL-3.0-or-later
//! The race music: a sound file decoded with `FFmpeg` to stereo float at the output's rate. GOG's
//! release plays `Track02.mp3` for the CD's track 2.

use std::collections::VecDeque;
use std::path::Path;

use ffmpeg::media;
use ffmpeg_next as ffmpeg;

use crate::VideoError;
use crate::film::{Decoded, Sound};

/// A sound file being decoded.
pub struct Music {
    input: ffmpeg::format::context::Input,
    sound: Sound,
    decoded: VecDeque<Decoded>,
    ended: bool,
}

impl Music {
    /// Opens the file's first sound stream, decoded to `rate`.
    pub fn open(path: &Path, rate: u32) -> Result<Self, VideoError> {
        ffmpeg::init()?;
        ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Error);
        let input = ffmpeg::format::input(path)?;
        let stream = input
            .streams()
            .best(media::Type::Audio)
            .ok_or(VideoError::NoSound)?;
        let sound = Sound::open(&stream, rate)?;
        Ok(Self {
            input,
            sound,
            decoded: VecDeque::new(),
            ended: false,
        })
    }

    /// The next interleaved stereo frames; `None` at the end.
    pub fn decode(&mut self) -> Result<Option<Vec<f32>>, VideoError> {
        loop {
            if let Some(Decoded::Sound(frames)) = self.decoded.pop_front() {
                return Ok(Some(frames));
            }
            if self.ended {
                return Ok(None);
            }
            let mut packet = ffmpeg::Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) if packet.stream() == self.sound.stream => {
                    self.sound.send(Some(&packet), &mut self.decoded)?;
                }
                Ok(()) => {}
                Err(ffmpeg::Error::Eof) => {
                    self.ended = true;
                    self.sound.send(None, &mut self.decoded)?;
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}
