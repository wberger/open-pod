// SPDX-License-Identifier: GPL-3.0-or-later
//! The film's clock: the wall clock, steered towards the sound's position. The sound alone moves in
//! the device's blocks (21.3 ms at 48 kHz), so pictures due every 40 ms would change after 21 or 43
//! ms: one screen refresh or three at 60 Hz. The original's clock is its sound's position; this
//! keeps it on average and moves it smoothly.

/// How much of the gap to the sound's position each reading closes.
const STEER: f64 = 0.05;

/// The film's clock in milliseconds.
#[derive(Debug, Default)]
pub struct Clock {
    /// The sound's position less the wall clock, smoothed; `None` before the first reading.
    offset: Option<f64>,
    /// The last reading: the clock never goes back.
    last: u32,
}

impl Clock {
    /// The time at `wall` milliseconds since the film began, with the sound at `sound`
    /// milliseconds, or on the wall clock alone for a silent film.
    pub fn at(&mut self, wall: f64, sound: Option<u32>) -> u32 {
        let time = match sound {
            Some(sound) => {
                let gap = f64::from(sound) - wall;
                let offset = self
                    .offset
                    .map_or(gap, |offset| offset + (gap - offset) * STEER);
                self.offset = Some(offset);
                wall + offset
            }
            None => wall,
        };
        self.last = self.last.max(time.max(0.0) as u32);
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK_MS: f64 = 1024.0 / 48.0;
    const REFRESH_MS: f64 = 1000.0 / 60.0;

    /// The sound advancing a block at a time, the screen at 60 Hz: after a second to settle, the
    /// clock moves a refresh per frame, give or take 2 ms, and stays within a block of the sound.
    #[test]
    fn the_clock_runs_smoothly_with_the_sound() {
        let mut clock = Clock::default();
        let mut last = 0;
        for frame in 0..600 {
            let wall = f64::from(frame) * REFRESH_MS;
            let sound = ((wall / BLOCK_MS).floor() * BLOCK_MS) as u32;
            let time = clock.at(wall, Some(sound));
            if frame > 60 {
                let step = f64::from(time - last);
                assert!((step - REFRESH_MS).abs() <= 2.0, "frame {frame}: {step} ms");
                assert!((f64::from(time) - f64::from(sound)).abs() <= BLOCK_MS);
            }
            last = time;
        }
    }

    /// Silent films run on the wall clock.
    #[test]
    fn a_silent_film_runs_on_the_wall_clock() {
        assert_eq!(Clock::default().at(1234.5, None), 1234);
    }
}
