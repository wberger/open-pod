// SPDX-License-Identifier: GPL-3.0-or-later
//! *Port:* what the benchmarks need of the front end: options found by what they do, and the same
//! random numbers every run.

use crate::front_end::{FrontEnd, MenuInput};
use crate::{handlers, lobby};

/// An option a benchmark clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestOption {
    /// The car menu's next car.
    NextCar,
    /// The track menu's box of a page's track, from 0.
    TrackBox(usize),
    /// The lobby's box of a page's track, from 0.
    LobbyBox(usize),
}

impl TestOption {
    fn index(self) -> usize {
        match self {
            Self::NextCar => handlers::cars::NEXT,
            Self::TrackBox(track) => handlers::tracks::BOXES[track],
            Self::LobbyBox(track) => lobby::options::BOXES + track,
        }
    }
}

impl FrontEnd {
    /// Testing: a click on `option` of the current menu.
    #[must_use]
    pub fn click_on(&self, option: TestOption) -> MenuInput {
        let frame = self.option(option.index()).frame;
        MenuInput {
            pointer: Some((
                i32::midpoint(frame.left, frame.right),
                i32::midpoint(frame.top, frame.bottom),
            )),
            click: true,
            ..MenuInput::default()
        }
    }

    /// Testing: draws the same random numbers every run.
    pub fn seed(&mut self, seed: u32) {
        self.random = open_pod_math::Rand::seeded(seed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MenuId;

    /// The pictures drawn in the frames after clicking each of two options in `menu`: more than
    /// at rest, in the squeeze's strips or the dissolve's blocks.
    fn moves(menu: MenuId, clicks: [TestOption; 2]) -> Option<bool> {
        let mut fe = crate::navigation::tests::front_end()?;
        fe.seed(1);
        fe.open(menu);
        let mut moved = true;
        for click in clicks {
            for _ in 0..60 {
                fe.update(&MenuInput {
                    elapsed_ms: 16,
                    ..MenuInput::default()
                });
            }
            let resting = fe.frame().sprites.len();
            let mut input = fe.click_on(click);
            input.elapsed_ms = 16;
            fe.update(&input);
            let mut most = 0;
            for _ in 0..30 {
                fe.update(&MenuInput {
                    elapsed_ms: 16,
                    ..MenuInput::default()
                });
                most = most.max(fe.frame().sprites.len());
            }
            assert_eq!(fe.menu_id(), menu);
            moved = most > resting;
        }
        Some(moved)
    }

    /// A benchmark's clicks start what it measures. The lobby's first preview comes at once.
    #[test]
    fn another_track_moves_its_preview() {
        let boxes = [TestOption::TrackBox(2), TestOption::TrackBox(1)];
        let Some(tracks) = moves(MenuId::Tracks, boxes) else {
            eprintln!("no game data: skipped");
            return;
        };
        assert!(tracks, "the track menu's squeeze");
        let boxes = [TestOption::LobbyBox(0), TestOption::LobbyBox(1)];
        assert_eq!(moves(MenuId::Lobby, boxes), Some(true), "the dissolve");
    }

    #[test]
    fn the_next_car_shows() {
        let Some(mut fe) = crate::navigation::tests::front_end() else {
            eprintln!("no game data: skipped");
            return;
        };
        fe.open(MenuId::Cars);
        fe.update(&MenuInput::default());
        let before = fe.car;
        fe.update(&fe.click_on(TestOption::NextCar));
        assert_ne!(fe.car, before);
    }
}
