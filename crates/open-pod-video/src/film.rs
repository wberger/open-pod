// SPDX-License-Identifier: GPL-3.0-or-later
//! An AVI film decoded with `FFmpeg`: Indeo 4.1 pictures to RGBA, one sound track to stereo float
//! at the output's rate.
//!
//! The original opens one sound track per film. With several, the k-th stands for the k-th language
//! of its table: `INTROPOD.AVI` carries English, French, German, Italian and Spanish.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use ffmpeg::{codec, decoder, frame, media};
use ffmpeg_next as ffmpeg;
use open_pod_music::Sound;

use crate::reorder::{Reorder, Slot};
use crate::{Picture, VideoError};

const MILLISECONDS: i64 = 1000;
const MICROSECONDS_PER_MS: i64 = 1000;
/// How far before the held picture decoding starts: a key picture lies within.
const SEEK_LEAD_MS: u32 = 2000;

/// What the film gives next.
#[derive(Debug)]
pub enum Decoded {
    /// A picture.
    Picture(Picture),
    /// Sound: interleaved stereo frames.
    Sound(Vec<f32>),
}

/// A film being decoded.
pub struct Film {
    input: ffmpeg::format::context::Input,
    pictures: Pictures,
    sound: Option<Sound>,
    decoded: VecDeque<Decoded>,
    ended: bool,
}

struct Pictures {
    stream: usize,
    decoder: decoder::Video,
    /// Made for the first decoded picture's format, which the decoder knows only then.
    scaler: Option<scaling::Context>,
    /// Seconds per timestamp unit, as a fraction.
    time_base: (i64, i64),
    /// The stream's length in its units: a still film is one picture shown that long.
    duration: i64,
    /// Indeo 4's display order, and each sent packet's slot by timestamp.
    reorder: Option<(Reorder, HashMap<i64, Slot>)>,
}

impl Film {
    /// Opens a film; `track` picks its sound track, the first when there are fewer.
    pub fn open(path: &Path, track: usize, rate: u32) -> Result<Self, VideoError> {
        ffmpeg::init()?;
        ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Error);
        let input = ffmpeg::format::input(path)?;

        let video = input
            .streams()
            .best(media::Type::Video)
            .ok_or(VideoError::NoPictures)?;
        let decoder = codec::Context::from_parameters(video.parameters())?
            .decoder()
            .video()?;
        let time_base = video.time_base();
        let pictures = Pictures {
            stream: video.index(),
            decoder,
            scaler: None,
            time_base: (
                i64::from(time_base.numerator()),
                i64::from(time_base.denominator()),
            ),
            duration: video.duration(),
            reorder: (video.parameters().id() == codec::Id::INDEO4)
                .then(|| (Reorder::default(), HashMap::new())),
        };

        let tracks: Vec<_> = input
            .streams()
            .filter(|s| s.parameters().medium() == media::Type::Audio)
            .collect();
        let sound = match tracks.get(track).or(tracks.first()) {
            Some(stream) => Some(Sound::open(stream, rate)?),
            None => None,
        };

        Ok(Self {
            input,
            pictures,
            sound,
            decoded: VecDeque::new(),
            ended: false,
        })
    }

    /// Picture width.
    pub fn width(&self) -> usize {
        self.pictures.decoder.width() as usize
    }

    /// Picture height.
    pub fn height(&self) -> usize {
        self.pictures.decoder.height() as usize
    }

    /// Its length: the original plays to the stream's last sample.
    pub fn milliseconds(&self) -> u32 {
        self.pictures.milliseconds(self.pictures.duration)
    }

    /// It has a sound track.
    pub fn has_sound(&self) -> bool {
        self.sound.is_some()
    }

    /// The sound track's title, such as `FRENCH.AVI Audio #1`.
    pub fn sound_name(&self) -> Option<&str> {
        self.sound.as_ref()?.name()
    }

    /// The next picture or sound in file order; `None` at the end.
    pub fn decode(&mut self) -> Result<Option<Decoded>, VideoError> {
        loop {
            if let Some(decoded) = self.decoded.pop_front() {
                return Ok(Some(decoded));
            }
            if self.ended {
                return Ok(None);
            }
            self.read()?;
        }
    }

    /// The picture a stopped film holds: its last frame but one (`AVIStreamGetFrame` at start +
    /// length − 2).
    pub fn closing_picture(&mut self) -> Result<Option<Picture>, VideoError> {
        let at = self
            .pictures
            .milliseconds((self.pictures.duration - 2).max(0));

        // From a key picture a little before (`FFmpeg` seeks in microseconds), pictures only.
        let from = i64::from(at.saturating_sub(SEEK_LEAD_MS)) * MICROSECONDS_PER_MS;
        self.input.seek(from, ..from)?;
        self.pictures.decoder.flush();
        if let Some(reorder) = &mut self.pictures.reorder {
            *reorder = (Reorder::default(), HashMap::new());
        }
        self.sound = None;
        self.decoded.clear();
        self.ended = false;

        let mut held = None;
        while let Some(decoded) = self.decode()? {
            match decoded {
                Decoded::Picture(picture) if picture.milliseconds <= at => held = Some(picture),
                Decoded::Picture(_) => break,
                Decoded::Sound(_) => {}
            }
        }
        Ok(held)
    }

    /// Feeds the decoders one packet, or the end.
    fn read(&mut self) -> Result<(), VideoError> {
        let mut packet = ffmpeg::Packet::empty();
        match packet.read(&mut self.input) {
            Ok(()) => {
                if packet.stream() == self.pictures.stream {
                    if let (Some((_, slots)), Some(stamp), Some(data)) =
                        (&mut self.pictures.reorder, packet.pts(), packet.data())
                    {
                        slots.insert(stamp, Slot::of(data));
                    }
                    self.pictures.decoder.send_packet(&packet)?;
                    self.pictures.receive(&mut self.decoded)?;
                } else if let Some(sound) = self
                    .sound
                    .as_mut()
                    .filter(|s| s.stream() == packet.stream())
                {
                    let mut frames = Vec::new();
                    sound.send(Some(&packet), &mut frames)?;
                    self.decoded.extend(frames.into_iter().map(Decoded::Sound));
                }
            }
            Err(ffmpeg::Error::Eof) => {
                self.ended = true;
                self.pictures.decoder.send_eof()?;
                self.pictures.receive(&mut self.decoded)?;
                if let Some((reorder, _)) = &mut self.pictures.reorder {
                    self.decoded
                        .extend(reorder.flush().into_iter().map(Decoded::Picture));
                }
                if let Some(sound) = &mut self.sound {
                    let mut frames = Vec::new();
                    sound.send(None, &mut frames)?;
                    self.decoded.extend(frames.into_iter().map(Decoded::Sound));
                }
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

/// Decoders say "nothing yet" and "done" with errors.
fn drained(error: ffmpeg::Error) -> bool {
    matches!(
        error,
        ffmpeg::Error::Eof
            | ffmpeg::Error::Other {
                errno: ffmpeg::error::EAGAIN
            }
    )
}

impl Pictures {
    fn milliseconds(&self, stamp: i64) -> u32 {
        let (num, den) = self.time_base;
        (stamp * num * MILLISECONDS / den) as u32
    }

    fn receive(&mut self, out: &mut VecDeque<Decoded>) -> Result<(), VideoError> {
        let mut decoded = frame::Video::empty();
        loop {
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {}
                Err(error) if drained(error) => return Ok(()),
                Err(error) => return Err(error.into()),
            }
            let scaler = match &mut self.scaler {
                Some(scaler) => scaler,
                None => self.scaler.insert(scaling::Context::get(
                    decoded.format(),
                    decoded.width(),
                    decoded.height(),
                    Pixel::RGBA,
                    decoded.width(),
                    decoded.height(),
                    scaling::Flags::BILINEAR,
                )?),
            };
            let mut rgba = frame::Video::empty();
            scaler.run(&decoded, &mut rgba)?;
            let stamp = decoded.timestamp().unwrap_or(0);
            let picture = Picture {
                milliseconds: self.milliseconds(stamp),
                rgba: tight_rows(&rgba),
            };
            let shown = match &mut self.reorder {
                Some((reorder, slots)) => {
                    let slot = slots.remove(&stamp).unwrap_or(Slot::Shown);
                    reorder.place(slot, picture)
                }
                None => vec![picture],
            };
            out.extend(shown.into_iter().map(Decoded::Picture));
        }
    }
}

/// The frame's rows without their padding.
fn tight_rows(rgba: &frame::Video) -> Vec<u8> {
    let row = rgba.width() as usize * 4;
    let stride = rgba.stride(0);
    rgba.data(0)
        .chunks(stride)
        .take(rgba.height() as usize)
        .flat_map(|line| &line[..row])
        .copied()
        .collect()
}
