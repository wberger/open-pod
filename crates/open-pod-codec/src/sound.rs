// SPDX-License-Identifier: GPL-3.0-or-later
//! One sound stream's decoder: packets in, interleaved stereo float at the output's rate out,
//! whatever the stream's format, channels and rate (a film's MS-ADPCM, the music's MP3).

use ffmpeg::format::{Sample, sample};
use ffmpeg::software::resampling;
use ffmpeg::{ChannelLayout, codec, decoder, frame};
use ffmpeg_next as ffmpeg;

use crate::CodecError;

/// Interleaved stereo.
const CHANNELS: usize = 2;
/// The metadata key of a stream's title.
const TITLE: &str = "title";
/// A resampled frame's room: the converted count this many times over, plus the samples the
/// resampler may hold back from earlier frames.
const ROOM_FACTOR: usize = 2;
const HELD_BACK: usize = 64;

/// A sound stream's decoder.
pub struct Sound {
    stream: usize,
    name: Option<String>,
    decoder: decoder::Audio,
    rate: u32,
    /// Made for the first decoded frame's format.
    resampler: Option<resampling::Context>,
}

impl Sound {
    /// A sound stream's decoder, to stereo float at `rate`.
    pub fn open(stream: &ffmpeg::Stream<'_>, rate: u32) -> Result<Self, CodecError> {
        Ok(Self {
            stream: stream.index(),
            name: stream.metadata().get(TITLE).map(str::to_owned),
            decoder: codec::Context::from_parameters(stream.parameters())?
                .decoder()
                .audio()?,
            rate,
            resampler: None,
        })
    }

    /// The stream's index in its file: its packets are this decoder's.
    pub fn stream(&self) -> usize {
        self.stream
    }

    /// The stream's title, such as `FRENCH.AVI Audio #1`.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Feeds the decoder a packet, or the end with `None`; the frames it gives go to `out`.
    pub fn send(
        &mut self,
        packet: Option<&ffmpeg::Packet>,
        out: &mut impl Extend<Vec<f32>>,
    ) -> Result<(), CodecError> {
        match packet {
            Some(packet) => self.decoder.send_packet(packet)?,
            None => self.decoder.send_eof()?,
        }
        self.receive(out)
    }

    fn receive(&mut self, out: &mut impl Extend<Vec<f32>>) -> Result<(), CodecError> {
        let mut decoded = frame::Audio::empty();
        loop {
            match self.decoder.receive_frame(&mut decoded) {
                Ok(()) => {}
                Err(error) if drained(error) => return Ok(()),
                Err(error) => return Err(error.into()),
            }
            // MS-ADPCM frames name no layout, which the resampler would take for a change:
            // the count's usual layout stands for it.
            let channels = ChannelLayout::default(i32::from(decoded.channels()));
            decoded.set_channel_layout(channels);
            let resampler = match &mut self.resampler {
                Some(resampler) => resampler,
                None => self.resampler.insert(resampling::Context::get(
                    decoded.format(),
                    channels,
                    decoded.rate(),
                    Sample::F32(sample::Type::Packed),
                    ChannelLayout::STEREO,
                    self.rate,
                )?),
            };
            let converted = decoded.samples() * self.rate as usize / decoded.rate() as usize;
            let room = converted * ROOM_FACTOR + HELD_BACK;
            let mut stereo = frame::Audio::new(
                Sample::F32(sample::Type::Packed),
                room,
                ChannelLayout::STEREO,
            );
            resampler.run(&decoded, &mut stereo)?;
            let samples = stereo.samples() * CHANNELS;
            let floats = stereo.plane::<(f32, f32)>(0);
            let mut sound = Vec::with_capacity(samples);
            for &(left, right) in floats.iter().take(stereo.samples()) {
                sound.extend([left, right]);
            }
            out.extend([sound]);
        }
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
