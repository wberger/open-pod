// SPDX-License-Identifier: GPL-3.0-or-later
use std::f32::consts::FRAC_PI_2;
use std::ops::Range;

use open_pod_formats::sound::{Resource, ResourceKind, SoundBank};

/// Whether a voice has come round its loop yet: before the loop start, the first pass reads
/// silence, a later one the loop's end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LoopPass {
    /// Not wrapped yet.
    #[default]
    First,
    /// Wrapped at least once.
    Again,
}

/// Full scale of the bank's 16-bit samples.
const FULL_SCALE: f32 = 32768.0;
/// Frames over which a loop's end blends into its start, at most. The shipped loops do not join up
/// (`Amb Mine` jumps by 9 times its usual step), which would click on every pass.
const LOOP_BLEND: usize = 1024;
/// Least of the sound before a loop that is worth blending from.
const LEAST_LEAD_IN: usize = 64;
/// Frames at the end of a one-shot that fade out: some stop far from zero.
const END_FADE: usize = 64;
/// The largest share of a loop that may be blended.
const LOOP_BLEND_SHARE: usize = 4;

/// A sound ready to play: seams and ends made clean once, when loaded.
#[derive(Clone, Debug)]
pub struct Sample {
    /// The bank's id for it.
    pub resource: u16,
    /// The frames, -1 to 1.
    pub frames: Vec<f32>,
    /// The part that repeats, if any.
    pub loop_range: Option<Range<usize>>,
    /// Its rate in Hz.
    pub rate: f32,
    /// Its own volume, 0 to 1 of the event's.
    pub volume: f32,
}

impl Sample {
    /// Prepares a resource, or `None` if it holds no samples.
    #[must_use]
    pub fn from_resource(bank: &SoundBank, resource: &Resource) -> Option<Self> {
        /// `eventVolume · resourceVolume >> 7`.
        const VOLUME_SCALE: f32 = 128.0;

        if resource.kind != ResourceKind::Sample || resource.length == 0 {
            return None;
        }
        let mut frames: Vec<f32> = bank
            .samples_of(resource)
            .iter()
            .map(|&sample| f32::from(sample) / FULL_SCALE)
            .collect();

        let end = resource.loop_start + resource.loop_length;
        let loop_range = if resource.looping && resource.loop_length > 0 && end <= frames.len() {
            Some(blend_loop(&mut frames, resource.loop_start..end))
        } else {
            fade_end(&mut frames);
            None
        };
        Some(Self {
            resource: resource.id,
            frames,
            loop_range,
            rate: resource.frequency as f32,
            volume: f32::from(resource.volume) / VOLUME_SCALE,
        })
    }

    /// The frame at an index that may lie past the end or before a wrapped loop: what interpolating
    /// across a seam needs.
    #[must_use]
    pub(crate) fn at(&self, index: isize, pass: LoopPass) -> f32 {
        let last = self.frames.len() as isize;
        let index = match &self.loop_range {
            Some(range) => {
                let (start, end) = (range.start as isize, range.end as isize);
                let length = end - start;
                if index >= end {
                    start + (index - start) % length
                } else if pass == LoopPass::Again && index < start {
                    end - (start - index) % length
                } else {
                    index
                }
            }
            None => index,
        };
        if (0..last).contains(&index) {
            self.frames[index as usize]
        } else {
            0.0
        }
    }
}

/// Makes a loop join up. Blends its end into what leads to its start, which leaves the first pass
/// into the loop alone. A loop with too little before it has its start blended instead, from a
/// part of its end that then no longer plays: no fade-in is lost, as a voice fades in anyway.
fn blend_loop(frames: &mut [f32], range: Range<usize>) -> Range<usize> {
    let wanted = LOOP_BLEND.min(range.len() / LOOP_BLEND_SHARE);
    let lead_in = wanted.min(range.start);

    if lead_in >= LEAST_LEAD_IN {
        let n = lead_in;
        for i in 0..n {
            let (out, into) = blend_gains(i, n);
            let at = range.end - n + i;
            frames[at] = frames[at] * out + frames[range.start - n + i] * into;
        }
        return range;
    }

    let n = wanted;
    let end = range.end - n;
    for i in 0..n {
        let (out, into) = blend_gains(i, n);
        let at = range.start + i;
        frames[at] = frames[end + i] * out + frames[at] * into;
    }
    range.start..end
}

/// Equal power, for sounds that are alike but not in phase.
fn blend_gains(i: usize, n: usize) -> (f32, f32) {
    let angle = (i as f32 + 0.5) / n as f32 * FRAC_PI_2;
    (angle.cos(), angle.sin())
}

fn fade_end(frames: &mut [f32]) {
    let n = END_FADE.min(frames.len());
    let tail = frames.len() - n;
    for (i, frame) in frames[tail..].iter_mut().enumerate() {
        *frame *= 1.0 - (i as f32 + 1.0) / n as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A loop of a pure tone with a jump at its seam.
    fn tone(length: usize) -> Vec<f32> {
        (0..length).map(|i| (i as f32 * 0.05).sin() * 0.5).collect()
    }

    fn largest_step(frames: &[f32]) -> f32 {
        frames
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    fn seam(frames: &[f32], range: &Range<usize>) -> f32 {
        (frames[range.end - 1] - frames[range.start]).abs()
    }

    #[test]
    fn a_loop_with_lead_in_joins_up_and_keeps_its_length() {
        let mut frames = tone(20_000);
        let range = 4000..17_003;
        let before = seam(&frames, &range);

        let joined = blend_loop(&mut frames, range.clone());

        assert_eq!(joined, range);
        let usual = largest_step(&tone(20_000));
        assert!(before > usual * 5.0, "the test needs a bad seam: {before}");
        assert!(seam(&frames, &joined) <= usual * 1.5);
    }

    #[test]
    fn a_loop_from_the_start_joins_up_by_getting_shorter() {
        let mut frames = tone(20_000);
        let range = 0..17_003;

        let joined = blend_loop(&mut frames, range.clone());

        assert!(joined.end < range.end);
        assert!(seam(&frames, &joined) <= largest_step(&tone(20_000)) * 1.5);
    }

    #[test]
    fn the_first_pass_into_a_loop_stays_as_it_was() {
        let mut frames = tone(20_000);
        let original = frames.clone();
        let range = 4000..17_003;
        blend_loop(&mut frames, range.clone());
        let blended_from = range.end - LOOP_BLEND;
        assert_eq!(frames[..blended_from], original[..blended_from]);
    }

    #[test]
    fn a_one_shot_ends_at_zero() {
        let mut frames = vec![0.5; 1000];
        fade_end(&mut frames);
        assert_eq!(frames[0], 0.5);
        assert!(frames[999].abs() < 1e-6);
        assert!(largest_step(&frames) < 0.01);
    }

    #[test]
    fn reading_past_a_seam_finds_the_other_side() {
        let sample = Sample {
            resource: 0,
            frames: (0..10).map(|i| i as f32).collect(),
            loop_range: Some(2..8),
            rate: 22050.0,
            volume: 1.0,
        };
        assert_eq!(sample.at(8, LoopPass::First), 2.0);
        assert_eq!(sample.at(9, LoopPass::First), 3.0);
        assert_eq!(sample.at(1, LoopPass::Again), 7.0);
        assert_eq!(sample.at(1, LoopPass::First), 1.0);
    }

    #[test]
    fn reading_past_a_one_shot_finds_silence() {
        let sample = Sample {
            resource: 0,
            frames: vec![1.0; 4],
            loop_range: None,
            rate: 22050.0,
            volume: 1.0,
        };
        assert_eq!(sample.at(4, LoopPass::First), 0.0);
        assert_eq!(sample.at(-1, LoopPass::First), 0.0);
    }
}
