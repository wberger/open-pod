// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's global effect for tunnels: a feedback echo over the whole mix,
//! `out = in + k · out[n − D]`.
//!
//! In the game, switching it off cuts the echo dead, and its ring is never cleared, so the next
//! tunnel replays what the last one left in it. Here the input fades in and out of the echo and the
//! echo itself runs on: the tail dies away by its own feedback, and nothing old is left to replay.

use crate::ramp::Ramp;

/// The game's delays at its rate, in frames: 0x4000 and 0x2000 bytes of 16-bit stereo.
const LONG_DELAY: f32 = 4096.0;
const SHORT_DELAY: f32 = 2048.0;
const GAME_RATE: f32 = 22050.0;
/// How long the input takes to fade into or out of the echo.
const FEED_FADE: f32 = 0.010;
const CHANNELS: usize = 2;

/// One delay line with its feedback.
struct Comb {
    ring: Vec<[f32; CHANNELS]>,
    at: usize,
    feed: Ramp,
    feedback: f32,
}

impl Comb {
    fn new(frames: usize) -> Self {
        Self {
            ring: vec![[0.0; CHANNELS]; frames.max(1)],
            at: 0,
            feed: Ramp::at(0.0),
            feedback: 0.0,
        }
    }

    fn process(&mut self, frame: &mut [f32; CHANNELS]) {
        let feed = self.feed.advance();
        let delayed = self.ring[self.at];
        for (channel, sample) in frame.iter_mut().enumerate() {
            let input = *sample;
            *sample = input + delayed[channel];
            self.ring[self.at][channel] = (input * feed + delayed[channel]) * self.feedback;
        }
        self.at = (self.at + 1) % self.ring.len();
    }
}

/// The two echoes the levels choose between.
pub(crate) struct Echo {
    long: Comb,
    short: Comb,
    fade: u32,
}

impl Echo {
    pub(crate) fn new(output_rate: u32) -> Self {
        let frames = |delay: f32| (delay * output_rate as f32 / GAME_RATE).round() as usize;
        Self {
            long: Comb::new(frames(LONG_DELAY)),
            short: Comb::new(frames(SHORT_DELAY)),
            fade: (FEED_FADE * output_rate as f32) as u32,
        }
    }

    /// Sets the effect level the game names: 1 to 3 the long echo with less and less feedback, 4
    /// the short one. Others switch it off: 5 and 6 are effects no track uses.
    pub(crate) fn set(&mut self, level: u8) {
        let (long, short) = match level {
            1 => (Some(0.75), None),
            2 => (Some(0.5), None),
            3 => (Some(0.25), None),
            4 => (None, Some(0.5)),
            _ => (None, None),
        };
        for (comb, feedback) in [(&mut self.long, long), (&mut self.short, short)] {
            match feedback {
                Some(feedback) => {
                    comb.feedback = feedback;
                    comb.feed.to(1.0, self.fade);
                }
                // The feedback stays, so the tail dies away at the rate it had.
                None => comb.feed.to(0.0, self.fade),
            }
        }
    }

    pub(crate) fn process(&mut self, out: &mut [f32]) {
        for frame in out.as_chunks_mut::<CHANNELS>().0 {
            self.long.process(frame);
            self.short.process(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;
    const DELAY: usize = 4096;

    /// One loud frame, then silence.
    fn click(frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * CHANNELS];
        out[0] = 1.0;
        out[1] = 1.0;
        out
    }

    fn left(out: &[f32], frame: usize) -> f32 {
        out[frame * CHANNELS]
    }

    fn settled(echo: &mut Echo) {
        let mut silence = vec![0.0; 1000 * CHANNELS];
        echo.process(&mut silence);
    }

    #[test]
    fn the_long_echo_repeats_after_its_delay_at_its_feedback() {
        let mut echo = Echo::new(RATE);
        echo.set(2);
        settled(&mut echo);

        let mut out = click(3 * DELAY);
        echo.process(&mut out);

        assert_eq!(left(&out, 0), 1.0);
        assert_eq!(left(&out, DELAY - 1), 0.0);
        assert!((left(&out, DELAY) - 0.5).abs() < 1e-6);
        assert!((left(&out, 2 * DELAY) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn level_four_is_the_short_echo() {
        let mut echo = Echo::new(RATE);
        echo.set(4);
        settled(&mut echo);

        let mut out = click(2 * DELAY);
        echo.process(&mut out);

        assert!((left(&out, DELAY / 2) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn switched_off_the_tail_dies_away_instead_of_stopping() {
        let mut echo = Echo::new(RATE);
        echo.set(2);
        settled(&mut echo);
        let mut out = click(10);
        echo.process(&mut out);

        echo.set(0);
        let mut after = vec![0.0; 2 * DELAY * CHANNELS];
        echo.process(&mut after);

        // The repeat of the click still comes, after the effect was switched off.
        assert!(
            left(&after, DELAY - 10) > 0.4,
            "{}",
            left(&after, DELAY - 10)
        );
    }

    #[test]
    fn off_the_input_no_longer_feeds_the_echo() {
        let mut echo = Echo::new(RATE);
        echo.set(0);
        settled(&mut echo);

        let mut out = click(2 * DELAY);
        echo.process(&mut out);

        assert_eq!(left(&out, DELAY), 0.0);
    }

    /// The game leaves its ring as it was, and the next tunnel hears the last one.
    #[test]
    fn a_new_tunnel_hears_nothing_of_the_last() {
        let mut echo = Echo::new(RATE);
        echo.set(1);
        settled(&mut echo);
        let mut loud = vec![0.8; 4 * DELAY * CHANNELS];
        echo.process(&mut loud);
        echo.set(0);
        // Six seconds out of the tunnel, in silence: the tail has died away by then.
        let mut gap = vec![0.0; 6 * RATE as usize * CHANNELS];
        echo.process(&mut gap);

        echo.set(1);
        let mut out = vec![0.0; DELAY * CHANNELS];
        echo.process(&mut out);

        let largest = out.iter().fold(0.0_f32, |a, b| a.max(b.abs()));
        assert!(largest < 0.01, "{largest}");
    }
}
