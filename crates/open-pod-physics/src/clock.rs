// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;

use crate::{AnalogControls, Input};

/// The simulation step, the game's own 1/60 s. The game ties a tick to a rendered frame and its
/// smallest time step is 10.7 ms, so above 93 FPS it runs too fast. Here ticks are independent of
/// rendering.
pub const TICK_DT: Fixed = Fixed::from_raw(1092);
/// The game's clock: 65 time units per millisecond.
const UNITS_PER_MS: u64 = 65;
/// Microseconds in a millisecond.
const MICROS_PER_MS: u64 = 1000;
/// Longest time step the game accepts; a longer frame slows the game down.
const MAX_FRAME_UNITS: u64 = 30_000;

/// Turns frame times into simulation ticks, in integers so nothing drifts.
#[derive(Clone, Debug, Default)]
pub struct FrameClock {
    /// Pending time, in thousandths of a time unit.
    pending: u64,
}

impl FrameClock {
    /// Adds a frame's duration; returns how many ticks are due.
    pub fn advance(&mut self, frame_micros: u64) -> u32 {
        let units = (frame_micros * UNITS_PER_MS).min(MAX_FRAME_UNITS * MICROS_PER_MS);
        self.pending += units;
        let tick = u64::from(TICK_DT.raw() as u32) * MICROS_PER_MS;
        let due = self.pending / tick;
        self.pending %= tick;
        due as u32
    }

    /// How far rendering is between the last two ticks, 0 to 1.
    #[must_use]
    pub fn interpolation_alpha(&self) -> f32 {
        let tick = u64::from(TICK_DT.raw() as u32) * MICROS_PER_MS;
        self.pending as f32 / tick as f32
    }
}

/// How far the frame times' average may be from a whole number of refreshes, in 1/x: 5 %.
const GRID_SLACK: u64 = 20;
/// The average's weight of a new frame time, in 1/x: about half a second at 60 FPS.
const AVERAGE_WEIGHT: u64 = 16;
/// Frame times count towards the average up to this many refreshes, so one long frame (a
/// loading stall) does not take the snapping off for long.
const AVERAGE_CAP: u64 = 4;
/// The refresh period's weight of a new frame, in 1/x: about 4 s at 60 FPS.
const PERIOD_WEIGHT: u64 = 256;
/// The refresh period's fraction of a microsecond, in 1/x: the slow average needs it.
const PERIOD_SCALE: u64 = 256;

/// Delta-time snapping: with V-Sync, frames are shown a whole number of refreshes apart, but
/// measured on the CPU, where the driver lets the loop go a little earlier or later each frame.
/// Taken as it is, that jitter moves the picture unevenly (1.4 ticks a frame, then 0.6); snapped
/// to the refreshes, each picture moves as long as it is shown. What snapping rounds off is kept
/// as a debt and paid back, so the game's time keeps to real time.
///
/// ```text
/// measured   23.1  20.0   9.9  19.4  14.4 ms
/// snapped    16.7  16.7  16.7  16.7  16.7 ms   (60 Hz)
/// ```
///
/// Only while the frames' average lies on the refreshes: variable refresh (`G-Sync`, `FreeSync`)
/// shows frames as they come, 10 ms apart at 100 FPS on 144 Hz, which snapping would turn to
/// 1, 2, 1, 1, 2 refreshes.
///
/// The refresh period is learnt from the frames: displays report whole rates (59.94 Hz as 59),
/// which snapped to would run the game fast.
#[derive(Clone, Debug)]
pub struct FrameSnap {
    /// The refresh period, in 1/[`PERIOD_SCALE`] microseconds.
    period: u64,
    /// The frame times' moving average, in microseconds.
    average: u64,
    /// Measured time not yet given out (positive) or given out ahead (negative), in
    /// microseconds; within one refresh.
    debt: i64,
}

impl FrameSnap {
    /// Snapping to a display's reported `refresh_micros`.
    #[must_use]
    pub const fn new(refresh_micros: u64) -> Self {
        Self {
            period: refresh_micros * PERIOD_SCALE,
            average: refresh_micros,
            debt: 0,
        }
    }

    /// The frame time to run: `measured_micros` snapped to whole refreshes, or as it is while
    /// the frames are off the refreshes.
    pub fn snap(&mut self, measured_micros: u64) -> u64 {
        // On the refreshes judged by the frames before: one missed refresh changes nothing.
        let on_grid = self.on_grid();
        let refresh = self.refresh();
        let sample = measured_micros.min(AVERAGE_CAP * refresh);
        self.average = (self.average * (AVERAGE_WEIGHT - 1) + sample) / AVERAGE_WEIGHT;
        if !on_grid {
            self.debt = 0;
            return measured_micros;
        }

        // Each shown frame at least one refresh: a picture never stands still.
        let mut refreshes = self.nearest(measured_micros).max(1);
        let per_refresh = measured_micros * PERIOD_SCALE / refreshes;
        self.period = (self.period * (PERIOD_WEIGHT - 1) + per_refresh) / PERIOD_WEIGHT;

        // The debt is paid a whole refresh at a time, once it reaches one.
        let whole = refresh as i64;
        self.debt += measured_micros as i64 - (refreshes * refresh) as i64;
        if self.debt >= whole {
            refreshes += 1;
            self.debt -= whole;
        } else if self.debt <= -whole && refreshes > 1 {
            refreshes -= 1;
            self.debt += whole;
        }
        self.debt = self.debt.clamp(-whole, whole);
        refreshes * refresh
    }

    /// The refresh period, in microseconds.
    const fn refresh(&self) -> u64 {
        self.period / PERIOD_SCALE
    }

    /// Whether the frames' average lies on a whole number of refreshes.
    const fn on_grid(&self) -> bool {
        let refreshes = self.nearest(self.average);
        refreshes > 0
            && self.average.abs_diff(refreshes * self.refresh()) * GRID_SLACK
                <= refreshes * self.refresh()
    }

    /// The whole number of refreshes nearest to `micros`.
    const fn nearest(&self, micros: u64) -> u64 {
        let refresh = self.refresh();
        (micros + refresh / 2) / refresh
    }
}

/// Collects input polled once per rendered frame for the ticks that follow.
///
/// Held keys count as they are at the tick. A gear press is kept until a tick has seen it,
/// exactly once, whether frames are much shorter or much longer than ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputLatch {
    held: Input,
    presses: Input,
    analog: AnalogControls,
}

impl InputLatch {
    /// Records this frame's held controls and new gear presses.
    pub fn poll(&mut self, held: Input, presses: Input) {
        self.held = held;
        self.presses |= presses;
    }

    /// Records this frame's analog controls: as they are at the tick, as held keys.
    pub fn hold_analog(&mut self, analog: AnalogControls) {
        self.analog = analog;
    }

    /// The analog controls of the next tick.
    #[must_use]
    pub const fn analog(&self) -> AnalogControls {
        self.analog
    }

    /// The input of the next tick.
    pub fn take(&mut self) -> Input {
        let input = self.held | self.presses;
        self.presses = Input::NONE;
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 60 Hz.
    const REFRESH: u64 = 16_667;
    /// How far a snapped frame may be from whole refreshes while the period is learnt.
    const LEARNING: u64 = 100;

    fn near(micros: u64, refreshes: u64) -> bool {
        micros.abs_diff(refreshes * REFRESH) <= LEARNING
    }

    /// The frames in the log of a stutter: shown at 60 Hz, measured 9 to 23 ms apart.
    const JITTER: [u64; 10] = [
        23_085, 19_977, 9_887, 19_376, 14_426, 18_977, 17_705, 8_790, 22_513, 14_805,
    ];

    #[test]
    fn jittered_frames_snap_to_the_refresh() {
        let mut snap = FrameSnap::new(REFRESH);
        let snapped: Vec<u64> = JITTER.iter().map(|&micros| snap.snap(micros)).collect();
        assert!(snapped.iter().all(|&micros| near(micros, 1)), "{snapped:?}");
    }

    /// What snapping rounds off is paid back: the game's time keeps to real time.
    #[test]
    fn the_snapped_time_keeps_to_real_time() {
        let mut snap = FrameSnap::new(REFRESH);
        let measured: Vec<u64> = (0..300).map(|k| JITTER[k % JITTER.len()]).collect();
        let snapped: u64 = measured.iter().map(|&micros| snap.snap(micros)).sum();
        let real: u64 = measured.iter().sum();
        assert!(
            snapped.abs_diff(real) <= REFRESH,
            "{snapped} against {real}"
        );
    }

    /// 59.94 Hz reported as 59: the period is learnt, the game's time keeps to real time.
    #[test]
    fn the_refresh_period_is_learnt() {
        let true_refresh = 16_683;
        let mut snap = FrameSnap::new(1_000_000 / 59);
        // Jitter of up to 6 ms, centred.
        let offsets: [i64; 9] = [
            6_000, -6_000, 2_000, -4_000, 4_000, -2_000, 0, 5_000, -5_000,
        ];
        let measured: Vec<u64> = (0..3600)
            .map(|k| (true_refresh as i64 + offsets[k % offsets.len()]) as u64)
            .collect();
        let snapped: Vec<u64> = measured.iter().map(|&micros| snap.snap(micros)).collect();
        let late = &snapped[1800..];
        let off: Vec<_> = late
            .iter()
            .enumerate()
            .filter(|(_, micros)| micros.abs_diff(true_refresh) > 50)
            .collect();
        assert!(off.is_empty(), "{:?}", &off[..off.len().min(20)]);
        let (real, run): (u64, u64) = (measured[1800..].iter().sum(), late.iter().sum());
        assert!(real.abs_diff(run) <= true_refresh, "{run} against {real}");
    }

    /// 30 FPS at 60 Hz: two refreshes a frame.
    #[test]
    fn a_steady_half_rate_snaps_to_two_refreshes() {
        let mut snap = FrameSnap::new(REFRESH);
        let snapped: Vec<u64> = (0..90)
            .map(|k| snap.snap(if k % 2 == 0 { 29_000 } else { 37_700 }))
            .collect();
        // Once the average has moved there, about half a second.
        assert!(
            snapped[45..].iter().all(|&micros| near(micros, 2)),
            "{snapped:?}"
        );
    }

    /// A missed refresh is shown twice as long and runs so.
    #[test]
    fn a_missed_refresh_counts_twice() {
        let mut snap = FrameSnap::new(REFRESH);
        for _ in 0..30 {
            snap.snap(REFRESH);
        }
        assert!(near(snap.snap(33_100), 2));
    }

    /// Variable refresh: 100 FPS on 144 Hz runs as measured, evenly.
    #[test]
    fn frames_off_the_refreshes_run_as_measured() {
        let mut snap = FrameSnap::new(1_000_000 / 144);
        let snapped: Vec<u64> = (0..60).map(|_| snap.snap(10_000)).collect();
        assert!(
            snapped[30..].iter().all(|&micros| micros == 10_000),
            "{snapped:?}"
        );
    }
}
