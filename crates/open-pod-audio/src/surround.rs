// SPDX-License-Identifier: GPL-3.0-or-later
//! The Dolby Surround encode of the game's Dolby mixer: the voices' rear parts are summed into a
//! mono surround track, which is shifted by 90° and band-limited to 100–7000 Hz by a FIR, then
//! added to left and taken from right.
//!
//! ```text
//!  voices ─ front ─────────────────────────────▶ L, R
//!         └ rear ─▶ S ─▶ Hilbert band-pass ─▶ S' ─▶ L + S', R − S'
//! ```
//!
//! A Pro Logic decoder hears the left-minus-right part as the rear channel.

/// Whether the game's sounds are mixed with a surround track (`Dolby`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surround {
    /// Plain stereo.
    #[default]
    Off,
    /// Dolby Surround.
    On,
}

/// The filter's taps at the game's rate, which it designs for (32 taps, 22050 Hz).
const GAME_TAPS: f32 = 32.0;
const GAME_RATE: f32 = 22050.0;
/// The band.
const LOW_HZ: f32 = 100.0;
const HIGH_HZ: f32 = 7000.0;
/// The game's π, cut short as it has it.
#[allow(clippy::approx_constant, reason = "the original's constant")]
const PI: f64 = 3.1415;
/// The band-pass's terms on either side, summed per tap.
const BAND_TERMS: i32 = 128;
/// The coefficients' absolute values sum to this, and the sum is shifted by 13: a gain of 4 at
/// most.
const COEFFICIENT_SUM: f64 = 32768.0;
const SUM_SHIFT: f32 = 8192.0;

/// The game's filter design: the ideal band-pass `B` convolved with the
/// Hilbert kernel `−4/(π m)` (odd `m`), normalised so the taps' absolute values make 32768, cut to
/// integers as the game's truncating `frndint`, then read at its `>> 13`.
///
/// The taps keep the game's length in time at another rate *(port: the game runs at 22050 Hz)*.
pub(crate) fn hilbert_band_pass(rate: f32) -> Vec<f32> {
    let half = (GAME_TAPS / 2.0 * rate / GAME_RATE).round() as i32;
    let nyquist = f64::from(rate) / 2.0;
    let (low, high) = (f64::from(LOW_HZ) / nyquist, f64::from(HIGH_HZ) / nyquist);
    let band = |j: i32| {
        if j == 0 {
            high - low
        } else {
            let j = f64::from(j);
            ((high * PI * j).sin() - (low * PI * j).sin()) / (j * PI)
        }
    };

    let taps: Vec<f64> = (-half..half)
        .map(|k| {
            (-BAND_TERMS..BAND_TERMS)
                .filter(|j| (j - k) % 2 != 0)
                .map(|j| -4.0 / (f64::from(j - k) * PI) * band(j))
                .sum()
        })
        .collect();
    let scale = COEFFICIENT_SUM / taps.iter().map(|t| t.abs()).sum::<f64>();
    taps.iter()
        .map(|t| (t * scale).trunc() as f32 / SUM_SHIFT)
        .collect()
}

/// Folds a surround track into stereo. Each frame's surround is the filter over the taps' frames
/// before it, carried from block to block.
pub(crate) struct Encoder {
    taps: Vec<f32>,
    /// The track's last frames, then the block's.
    track: Vec<f32>,
}

impl Encoder {
    pub(crate) fn new(rate: f32) -> Self {
        let taps = hilbert_band_pass(rate);
        Self {
            track: vec![0.0; taps.len()],
            taps,
        }
    }

    /// Adds `surround`, a frame per value, to `out`'s left and takes it from its right.
    pub(crate) fn fold(&mut self, surround: &[f32], out: &mut [f32]) {
        let history = self.taps.len();
        self.track.truncate(history);
        self.track.extend_from_slice(surround);

        for (at, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let window = &self.track[at..at + history];
            let folded: f32 = window.iter().zip(&self.taps).map(|(s, c)| s * c).sum();
            frame[0] += folded;
            frame[1] -= folded;
        }
        self.track.drain(..self.track.len() - history);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// A band-pass passes no constant; the taps sum to the game's 4.
    #[test]
    fn the_filter_passes_no_constant_and_sums_to_four() {
        let taps = hilbert_band_pass(GAME_RATE);
        assert_eq!(taps.len(), 32);
        let total: f32 = taps.iter().map(|t| t.abs()).sum();
        assert!((total - 4.0).abs() < 0.01, "{total}");
        assert!(taps.iter().sum::<f32>().abs() < 0.05);
        assert_eq!(hilbert_band_pass(RATE).len(), 70);
    }

    fn sine(hz: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (std::f32::consts::TAU * hz * i as f32 / RATE).sin())
            .collect()
    }

    /// A tone in the band comes out in antiphase, a quarter turn on; blocks join up.
    #[test]
    fn the_surround_goes_to_left_and_against_right() {
        let mut encoder = Encoder::new(RATE);
        let tone = sine(1000.0, 4800);
        let mut out = vec![0.0; tone.len() * 2];
        let (first, second) = out.split_at_mut(2400);
        encoder.fold(&tone[..1200], first);
        encoder.fold(&tone[1200..], second);

        let frames: Vec<[f32; 2]> = out.as_chunks::<2>().0.to_vec();
        assert!(frames.iter().all(|[l, r]| (l + r).abs() < 1e-6));
        let peak = frames[200..].iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(peak > 0.5, "{peak}");

        // Unbroken across the blocks' edge, as one long block would give.
        let mut whole = Encoder::new(RATE);
        let mut one = vec![0.0; tone.len() * 2];
        whole.fold(&tone, &mut one);
        assert!(one.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
