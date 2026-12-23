// SPDX-License-Identifier: GPL-3.0-or-later
//! CD audio encoded to FLAC with `FFmpeg`: lossless, about two thirds of the raw size.
//!
//! ```text
//!  16-bit stereo PCM, 44.1 kHz ─ frames of the encoder's size ─▶ FLAC encoder ─ packets ─▶ .flac
//! ```

use std::io::{ErrorKind, Read};
use std::ops::ControlFlow;
use std::path::Path;

use ffmpeg::format::{Sample, sample};
use ffmpeg::{ChannelLayout, codec, encoder, frame};
use ffmpeg_next as ffmpeg;

/// Errors raised while encoding.
#[derive(Debug, thiserror::Error)]
pub enum FlacError {
    /// `FFmpeg` failed.
    #[error("FFmpeg: {0}")]
    Ffmpeg(#[from] ffmpeg::Error),
    /// Reading the input failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// CD audio: samples a second per channel.
pub const CD_RATE: u32 = 44_100;
/// CD audio: bytes of one stereo sample frame (two 16-bit samples).
const CD_FRAME_BYTES: usize = 4;
/// Sample frames a FLAC frame takes when the encoder names no size: its default block size.
const DEFAULT_BLOCK: usize = 4608;

/// Encodes CD audio from `pcm` into the FLAC file `out`. `progress` hears each count of PCM bytes
/// taken and may stop the encoding: then the file is incomplete.
pub fn encode_flac(
    pcm: &mut impl Read,
    out: &Path,
    progress: &mut impl FnMut(u64) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, FlacError> {
    ffmpeg::init()?;
    let codec = encoder::find(codec::Id::FLAC).ok_or(ffmpeg::Error::EncoderNotFound)?;
    let mut output = ffmpeg::format::output(out)?;
    let format = Sample::I16(sample::Type::Packed);
    let time_base = ffmpeg::Rational::new(1, CD_RATE as i32);

    let mut settings = codec::context::Context::new_with_codec(codec)
        .encoder()
        .audio()?;
    settings.set_rate(CD_RATE as i32);
    settings.set_format(format);
    settings.set_channel_layout(ChannelLayout::STEREO);
    settings.set_time_base(time_base);
    let mut encoder = settings.open_as(codec)?;
    output.add_stream(codec)?.set_parameters(&encoder);
    output.write_header()?;
    let stream_time_base = output
        .stream(0)
        .ok_or(ffmpeg::Error::StreamNotFound)?
        .time_base();

    let block = match encoder.frame_size() as usize {
        0 => DEFAULT_BLOCK,
        size => size,
    };
    let mut bytes = vec![0; block * CD_FRAME_BYTES];
    let mut pts = 0;
    loop {
        let taken = fill(pcm, &mut bytes)? / CD_FRAME_BYTES * CD_FRAME_BYTES;
        if taken == 0 {
            break;
        }

        let samples = taken / CD_FRAME_BYTES;
        let mut frame = frame::Audio::new(format, samples, ChannelLayout::STEREO);
        frame.set_rate(CD_RATE);
        frame.set_pts(Some(pts));
        // The PCM is little-endian, as the machines the game runs on.
        frame.data_mut(0)[..taken].copy_from_slice(&bytes[..taken]);
        pts += samples as i64;

        encoder.send_frame(&frame)?;
        write_packets(&mut encoder, &mut output, time_base, stream_time_base)?;
        if progress(taken as u64).is_break() {
            return Ok(ControlFlow::Break(()));
        }
    }

    encoder.send_eof()?;
    write_packets(&mut encoder, &mut output, time_base, stream_time_base)?;
    output.write_trailer()?;
    Ok(ControlFlow::Continue(()))
}

/// Reads until `buffer` is full or the input ends; the count read.
fn fill(input: &mut impl Read, buffer: &mut [u8]) -> Result<usize, FlacError> {
    let mut filled = 0;
    while filled < buffer.len() {
        match input.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(FlacError::Io(error)),
        }
    }
    Ok(filled)
}

/// Writes the packets the encoder has ready.
fn write_packets(
    encoder: &mut encoder::Audio,
    output: &mut ffmpeg::format::context::Output,
    time_base: ffmpeg::Rational,
    stream_time_base: ffmpeg::Rational,
) -> Result<(), FlacError> {
    let mut packet = ffmpeg::Packet::empty();
    while encoder.receive_packet(&mut packet).is_ok() {
        packet.set_stream(0);
        packet.rescale_ts(time_base, stream_time_base);
        packet.write_interleaved(output)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_video::Music;

    /// Two seconds and a bit (not a whole number of blocks) of a stereo sweep.
    fn pcm() -> Vec<i16> {
        (0..CD_RATE as usize * 2 + 1234)
            .flat_map(|i| {
                let t = i as f32 / CD_RATE as f32;
                let left = (t * 440.0 * std::f32::consts::TAU).sin() * 20_000.0;
                let right = (t * t * 3000.0).sin() * 30_000.0;
                [left as i16, right as i16]
            })
            .collect()
    }

    /// The FLAC file decodes to the very samples it was made from.
    #[test]
    fn lossless() {
        let samples = pcm();
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let path = std::env::temp_dir().join(format!("open-pod-flac-{}.flac", std::process::id()));

        let mut total = 0;
        let flow = encode_flac(&mut bytes.as_slice(), &path, &mut |count| {
            total += count;
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(
            (flow, total),
            (ControlFlow::Continue(()), bytes.len() as u64)
        );

        let mut music = Music::open(&path, CD_RATE).unwrap();
        let mut decoded = Vec::new();
        while let Some(frames) = music.decode().unwrap() {
            decoded.extend(frames);
        }
        let expected: Vec<f32> = samples.iter().map(|&s| f32::from(s) / 32_768.0).collect();
        assert_eq!(decoded, expected);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn stops_when_told() {
        let bytes = vec![0; DEFAULT_BLOCK * CD_FRAME_BYTES * 3];
        let path =
            std::env::temp_dir().join(format!("open-pod-flac-{}-stop.flac", std::process::id()));
        let flow = encode_flac(
            &mut bytes.as_slice(),
            &path,
            &mut |_| ControlFlow::Break(()),
        )
        .unwrap();
        assert_eq!(flow, ControlFlow::Break(()));
        std::fs::remove_file(path).unwrap();
    }
}
