// SPDX-License-Identifier: GPL-3.0-or-later
//! The decoded pictures waiting for their time. The player shows the picture at the clock, as the
//! original reads the frame at the clock's sample (`AVIStreamTimeToSample`): a late player skips
//! pictures rather than slowing the film.

use std::collections::VecDeque;

/// A decoded picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// When it shows, from the film's start.
    pub milliseconds: u32,
    /// RGBA pixels, top row first.
    pub rgba: Vec<u8>,
}

/// Pictures in time order.
#[derive(Debug, Default)]
pub struct Reel {
    pictures: VecDeque<Picture>,
}

impl Reel {
    /// Adds the next decoded picture.
    pub fn push(&mut self, picture: Picture) {
        self.pictures.push_back(picture);
    }

    /// Nothing waits beyond the clock: decode on.
    pub fn wants(&self, clock: u32) -> bool {
        self.pictures
            .back()
            .is_none_or(|last| last.milliseconds <= clock)
    }

    /// The picture to show at the clock, if a new one is due: the latest due; the others are
    /// dropped.
    pub fn due(&mut self, clock: u32) -> Option<Picture> {
        let mut due = None;
        while self
            .pictures
            .front()
            .is_some_and(|next| next.milliseconds <= clock)
        {
            due = self.pictures.pop_front();
        }
        due
    }

    /// All shown.
    pub fn is_empty(&self) -> bool {
        self.pictures.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: u32) -> Picture {
        Picture {
            milliseconds,
            rgba: Vec::new(),
        }
    }

    /// At 25 frames a second: a clock at 90 ms shows the picture of 80, skipping 40.
    #[test]
    fn the_latest_due_picture_shows() {
        let mut reel = Reel::default();
        assert!(reel.wants(0));
        for ms in [0, 40, 80, 120] {
            reel.push(at(ms));
        }
        assert!(!reel.wants(90));

        assert_eq!(reel.due(0), Some(at(0)));
        assert_eq!(reel.due(30), None);
        assert_eq!(reel.due(90), Some(at(80)));
        assert!(!reel.is_empty());
        assert_eq!(reel.due(200), Some(at(120)));
        assert!(reel.is_empty() && reel.wants(200));
    }
}
