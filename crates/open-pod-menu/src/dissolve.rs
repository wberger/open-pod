// SPDX-License-Identifier: GPL-3.0-or-later
//! The lobby preview's change (PODX3DFX): the picture cut into 3×3 blocks; the old one's blocks
//! fall to the floor, then the new one's rise home.
//!
//! ```text
//!  home ┌───────────┐        ┌───────────┐        ┌───────────┐
//!       │ ▓▓▓▓▓▓▓▓▓ │  out   │ ▓  ▓   ▓  │   in   │ ░░  ░ ░░░ │   … home: still
//!       │ ▓▓▓▓▓▓▓▓▓ │ ─────▶ │  ▓ ▓▓  ▓▓ │ ─────▶ │ ░░░░  ░ ░ │
//! floor └───────────┘        └─▓▓▓▓▓▓▓▓──┘ (gone)  └─░░░░░░░░──┘
//! ```
//!
//! Each block moves by its own speed a frame: out `2·(rand % 20) + 10` rows, in
//! `2·(rand % 30) + 20`; a block on the floor is not drawn. The blocks are drawn in a random order,
//! the first on top.

use open_pod_formats::track::TrackDirection;

use open_pod_frame::{Part, SpriteDraw, SpriteMirror};
use open_pod_math::Rand;

/// The preview: 288×167.
const PICTURE: (i32, i32) = (0x120, 0xA7);
/// The blocks' side, and the grid: 97 columns (the last one empty) by 56 rows.
const BLOCK: i32 = 3;
const COLUMNS: i32 = 0x61;
const ROWS: i32 = 0x38;
/// The floor stands this far above the option's bottom.
const FLOOR_GAP: i32 = 4;
/// The speeds: `2·(rand % spread) + least`.
const OUT_SPEEDS: (usize, i32) = (20, 10);
const IN_SPEEDS: (usize, i32) = (30, 20);

/// A previewed picture: the track's, flipped when mirrored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Preview {
    pub(crate) track: usize,
    pub(crate) direction: TrackDirection,
}

/// How a new preview comes in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Change {
    /// At once, the blocks held where they are: the first preview after the players' rows.
    #[default]
    AtOnce,
    /// The old one's blocks fall, the new one's rise.
    Dissolving,
}

/// The animation's phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Still,
    /// The old picture's blocks fall (1).
    Out,
    /// The new picture's blocks rise (−1).
    In,
}

/// A block: where its pixels come from, and its row on the screen.
#[derive(Clone, Copy, Debug)]
struct Block {
    source: Part,
    y: i32,
    speed: i32,
}

/// The blocks and the pictures.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dissolve {
    /// The option's top-left and the floor.
    left: i32,
    top: i32,
    floor: i32,
    blocks: Vec<Block>,
    /// The drawing order, the first on top.
    order: Vec<usize>,
    phase: Phase,
    /// The picture the blocks show.
    shown: Option<Preview>,
    /// A new picture asked for.
    pending: Option<Preview>,
    /// The picture the rising blocks will show.
    next: Option<Preview>,
    change: Change,
}

impl Dissolve {
    /// The blocks home in the option's frame.
    pub(crate) fn new(frame: open_pod_formats::menu::Frame) -> Self {
        let mut blocks = Vec::new();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let (x, y) = (BLOCK * column, BLOCK * row);
                blocks.push(Block {
                    source: Part {
                        x,
                        y,
                        width: BLOCK.min(PICTURE.0 - x),
                        height: BLOCK.min(PICTURE.1 - y),
                    },
                    y: frame.top + y,
                    speed: 0,
                });
            }
        }
        Self {
            left: frame.left,
            top: frame.top,
            floor: frame.bottom - FLOOR_GAP,
            order: (0..blocks.len()).collect(),
            blocks,
            ..Self::default()
        }
    }

    /// A new picture to show; the way stays for the next ones. At once it shows now *(the
    /// original's, at its next frame)*.
    pub(crate) fn show(&mut self, preview: Preview, change: Change) {
        self.change = change;
        match change {
            Change::AtOnce => self.shown = Some(preview),
            Change::Dissolving => self.pending = Some(preview),
        }
    }

    /// The picture again, the way kept: REVERSE's turn.
    pub(crate) fn show_again(&mut self, preview: Preview) {
        self.show(preview, self.change);
    }

    /// The next preview comes at once: the players' rows shown.
    pub(crate) fn hold(&mut self) {
        self.change = Change::AtOnce;
    }

    /// The preview's frame callback, once a frame.
    pub(crate) fn step(&mut self, random: &mut Rand) {
        if self.change == Change::AtOnce {
            if let Some(preview) = self.pending.take() {
                self.shown = Some(preview);
            }
            return;
        }
        if let Some(preview) = self.pending.take() {
            self.next = Some(preview);
            self.phase = Phase::Out;
            self.speeds(random, OUT_SPEEDS);
            self.shuffle(random);
            self.advance();
        }
        match self.phase {
            Phase::Still => {}
            Phase::Out if self.arrived() => {
                self.phase = Phase::In;
                self.speeds(random, IN_SPEEDS);
                self.shown = self.next.take();
                self.advance();
            }
            Phase::In if self.arrived() => {
                self.phase = Phase::Still;
            }
            Phase::Out | Phase::In => self.advance(),
        }
    }

    /// Each block's speed.
    fn speeds(&mut self, random: &mut Rand, (spread, least): (usize, i32)) {
        for block in &mut self.blocks {
            block.speed = 2 * random.below(spread) as i32 + least;
        }
    }

    /// A random drawing order: each place drawn until free.
    fn shuffle(&mut self, random: &mut Rand) {
        let count = self.blocks.len();
        let mut taken = vec![false; count];
        for place in &mut self.order {
            let mut block = random.below(count);
            while taken[block] {
                block = random.below(count);
            }
            taken[block] = true;
            *place = block;
        }
    }

    /// Every block on the floor, or every one home.
    fn arrived(&self) -> bool {
        match self.phase {
            Phase::Out => self.blocks.iter().all(|b| b.y >= self.floor),
            Phase::In => self.blocks.iter().all(|b| b.y <= self.top + b.source.y),
            Phase::Still => true,
        }
    }

    /// The blocks a frame on: down to the floor, or up home.
    fn advance(&mut self) {
        for block in &mut self.blocks {
            let home = self.top + block.source.y;
            block.y = match self.phase {
                Phase::Out => (block.y + block.speed).min(self.floor),
                Phase::In => (block.y - block.speed).max(home),
                Phase::Still => home,
            };
        }
    }

    /// The picture's pieces: whole when still; else each block off the floor, the first in the
    /// order on top.
    pub(crate) fn sprites(&self, picture: impl Fn(usize) -> i32) -> Vec<SpriteDraw> {
        let Some(Preview { track, direction }) = self.shown else {
            return Vec::new();
        };
        let id = picture(track);
        let mirror = match direction {
            TrackDirection::Forward => SpriteMirror::None,
            TrackDirection::Mirrored => SpriteMirror::Horizontal,
        };
        if self.phase == Phase::Still {
            return vec![SpriteDraw {
                id,
                x: self.left,
                y: self.top,
                mirror,
                part: None,
                size: None,
            }];
        }
        self.order
            .iter()
            .rev()
            .map(|&k| self.blocks[k])
            .filter(|b| b.y < self.floor && b.source.width > 0)
            .map(|b| {
                // A flipped picture's block comes from the mirrored place.
                let x = match direction {
                    TrackDirection::Forward => b.source.x,
                    TrackDirection::Mirrored => PICTURE.0 - b.source.x - b.source.width,
                };
                SpriteDraw {
                    id,
                    x: self.left + b.source.x,
                    y: b.y,
                    mirror,
                    part: Some(Part { x, ..b.source }),
                    size: None,
                }
            })
            .collect()
    }

    /// The animation runs.
    #[cfg(test)]
    fn moving(&self) -> bool {
        self.phase != Phase::Still
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_formats::menu::Frame;

    /// The lobby's option 77.
    const FRAME: Frame = Frame {
        top: 70,
        bottom: 324,
        left: 188,
        right: 474,
    };

    fn preview(track: usize) -> Preview {
        Preview {
            track,
            direction: TrackDirection::Forward,
        }
    }

    /// 97 × 56 blocks; the first preview at once, whole.
    #[test]
    fn the_first_preview_comes_at_once() {
        let mut dissolve = Dissolve::new(FRAME);
        assert_eq!(dissolve.blocks.len(), 0x1538);
        assert_eq!(dissolve.floor, 320);
        dissolve.show(preview(2), Change::AtOnce);
        let sprites = dissolve.sprites(|t| t as i32);
        assert_eq!(
            sprites,
            [SpriteDraw {
                id: 2,
                x: 188,
                y: 70,
                mirror: SpriteMirror::None,
                part: None,
                size: None,
            }]
        );
    }

    /// The old picture's blocks fall and go, then the new one's rise home; still again.
    #[test]
    fn a_change_falls_out_then_rises_in() {
        let mut random = Rand::seeded(1);
        let mut dissolve = Dissolve::new(FRAME);
        dissolve.show(preview(1), Change::AtOnce);
        dissolve.step(&mut random);
        dissolve.show(preview(5), Change::Dissolving);
        dissolve.step(&mut random);
        let first = dissolve.sprites(|t| t as i32);
        assert!(first.iter().all(|s| s.id == 1 && s.part.is_some()));
        assert!(first.len() < 0x1538, "the fastest are gone");

        let mut frames = 1;
        let mut saw_new = false;
        while dissolve.moving() {
            dissolve.step(&mut random);
            saw_new |= dissolve.sprites(|t| t as i32).iter().any(|s| s.id == 5);
            frames += 1;
            assert!(frames < 120, "stuck");
        }
        assert!(saw_new);
        // Out: 250 rows at 10 a frame at worst; in at 20.
        assert!(frames <= 25 + 13 + 2, "{frames} frames");
        assert_eq!(dissolve.sprites(|t| t as i32).len(), 1);
    }

    /// A mirrored picture's block comes from the other side, flipped.
    #[test]
    fn a_mirrored_block_comes_from_the_other_side() {
        let mut random = Rand::seeded(1);
        let mut dissolve = Dissolve::new(FRAME);
        dissolve.show(preview(1), Change::AtOnce);
        dissolve.step(&mut random);
        dissolve.show(
            Preview {
                track: 1,
                direction: TrackDirection::Mirrored,
            },
            Change::Dissolving,
        );
        while dissolve.phase != Phase::In {
            dissolve.step(&mut random);
        }
        let sprites = dissolve.sprites(|t| t as i32);
        let left = sprites
            .iter()
            .find(|s| s.x == 188)
            .expect("a block of the first column");
        assert_eq!(left.mirror, SpriteMirror::Horizontal);
        assert_eq!(left.part.map(|p| p.x), Some(0x120 - BLOCK));
    }
}
