// SPDX-License-Identifier: GPL-3.0-or-later
//! Timed messages: a text that flickers for a while.
//!
//! The phase counts up by the frame's time while the text shows, then down while it hides:
//!
//! ```text
//! phase  1 ──▶ on      shown
//!       −1 ──▶ −off    hidden, then 1 again
//! ```

use open_pod_math::Fixed;

/// How long a message lasts and flickers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Timing {
    pub(crate) duration: Fixed,
    pub(crate) on: Fixed,
    pub(crate) off: Fixed,
}

/// The lap counter's message: 4 s, shown 0.1 s, hidden 0.01 s, about a frame.
pub(crate) const LAP: Timing = Timing {
    duration: Fixed::from_raw(0x4_0000),
    on: Fixed::from_raw(0x199A),
    off: Fixed::from_raw(0x28F),
};

/// The gap messages: 4 s, shown 0.25 s, hidden 0.01 s.
pub(crate) const GAP: Timing = Timing {
    duration: Fixed::from_raw(0x4_0000),
    on: Fixed::from_raw(0x4000),
    off: Fixed::from_raw(0x28F),
};

/// The race-over message: as good as for ever, shown 0.25 s, hidden 0.1 s.
pub(crate) const RACE_OVER: Timing = Timing {
    duration: Fixed::from_raw(0x5F5_E100),
    on: Fixed::from_raw(0x4000),
    off: Fixed::from_raw(0x199A),
};

/// A network race's notice, who left or arrived: 3 s, shown 0.25 s, hidden 0.1 s.
pub(crate) const NOTICE: Timing = Timing {
    duration: Fixed::from_raw(0x3_0000),
    on: Fixed::from_raw(0x4000),
    off: Fixed::from_raw(0x199A),
};

/// A new lap record's holder: 3 s, shown 0.1 s, hidden 0.1 s.
pub(crate) const LAP_RECORD: Timing = Timing {
    duration: Fixed::from_raw(0x3_0000),
    on: Fixed::from_raw(0x199A),
    off: Fixed::from_raw(0x199A),
};

/// A message running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TimedMessage {
    pub(crate) text: Vec<u8>,
    start: Fixed,
    timing: Timing,
    phase: Fixed,
}

/// What a tick says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tick {
    /// Over: the message is gone.
    Over,
    /// Running, hidden this frame.
    Hidden,
    /// Running, shown this frame.
    Shown,
}

impl TimedMessage {
    pub(crate) fn new(text: Vec<u8>, start: Fixed, timing: Timing) -> Self {
        Self {
            text,
            start,
            timing,
            phase: Fixed::ZERO,
        }
    }

    /// One frame at race time `now`, `dt` after the last.
    pub(crate) fn tick(&mut self, now: Fixed, dt: Fixed) -> Tick {
        if (now - self.start).abs() >= self.timing.duration {
            self.phase = Fixed::ZERO;
            return Tick::Over;
        }
        if self.phase < Fixed::ZERO {
            self.phase -= dt;
            if self.phase < -self.timing.off {
                self.phase = Fixed::from_raw(1);
                return Tick::Shown;
            }
        } else {
            self.phase += dt;
            if self.phase > self.timing.on {
                self.phase = Fixed::from_raw(-1);
                return Tick::Hidden;
            }
        }
        if self.phase < Fixed::from_raw(1) {
            Tick::Hidden
        } else {
            Tick::Shown
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1/60 s.
    const FRAME: Fixed = Fixed::from_raw(0x444);

    #[test]
    fn the_lap_message_hides_a_frame_every_tenth_of_a_second_for_four_seconds() {
        let mut message = TimedMessage::new(b"Lap 2".to_vec(), Fixed::ZERO, LAP);
        let mut now = Fixed::ZERO;
        let mut hidden = Vec::new();
        for frame in 0..15 {
            if message.tick(now, FRAME) == Tick::Hidden {
                hidden.push(frame);
            }
            now += FRAME;
        }
        // Past 0.1 s shown: hidden; the phase restarts at 1, so later cycles are a frame longer.
        assert_eq!(hidden, [6, 14]);
        assert_eq!(message.tick(Fixed::from_int(4), FRAME), Tick::Over);
    }
}
