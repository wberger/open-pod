// SPDX-License-Identifier: GPL-3.0-or-later
//! The track menu preview's change (PODX3DFX): the old picture squeezed to a strip, the strip to
//! its middle; the new one's strip widened, then the picture grown back, as a set switching
//! channel.
//!
//! ```text
//!  ┌──────────┐   rows −15   ──────────   columns −50     ──      columns +50   rows +15
//!  │   old    │ ──────────▶  ══════════  ─────────────▶  ════ ──▶ ═════════ ──▶ ┌──────┐
//!  └──────────┘   to 5 high  ──────────   to under 50    (new)                 │ new  │
//! ```
//!
//! A frame each: the rows' height steps by 15 (the picture sampled to it), the strip's width by 50;
//! the picture stands centred in its 288×167 place.

use open_pod_formats::track::TrackDirection;

use crate::dissolve::Preview;
use open_pod_frame::{Part, SpriteDraw, SpriteMirror};

/// The preview.
const WIDTH: i32 = 0x120;
const HEIGHT: i32 = 0xA7;
/// The steps: rows, columns.
const ROW_STEP: i32 = 0xF;
const COLUMN_STEP: i32 = 0x32;
/// The strip's rows.
const STRIP: i32 = 5;
/// The new picture's strip samples its rows over 50 (`k·167/50`).
const NEW_STRIP_SPREAD: i32 = 0x32;

/// Squeezing the old picture or growing the new one (1, −1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Way {
    #[default]
    Still,
    Squeezing,
    Growing,
}

/// The rows or the strip's columns (0, else).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Axis {
    #[default]
    Rows,
    Columns,
}

/// The change's state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Squeeze {
    way: Way,
    axis: Axis,
    /// The picture's size.
    width: i32,
    height: i32,
    /// The picture the rows show, and the next one.
    shown: Option<Preview>,
    next: Option<Preview>,
    /// The source rows of the drawing's first rows, which the strip keeps.
    first_rows: [i32; STRIP as usize],
}

/// A row of a picture sampled to `height` (16.16 steps).
fn sampled(row: i32, height: i32) -> i32 {
    ((i64::from(row) * ((i64::from(HEIGHT) << 16) / i64::from(height))) >> 16) as i32
}

impl Squeeze {
    /// The picture at once (the menu's init).
    pub(crate) fn at_once(preview: Preview) -> Self {
        Self {
            width: WIDTH,
            height: HEIGHT,
            shown: Some(preview),
            ..Self::default()
        }
    }

    /// The picture asked for: a change starts when it differs.
    pub(crate) fn show(&mut self, preview: Preview) {
        let target = self.next.or(self.shown);
        if target != Some(preview) {
            self.next = Some(preview);
            self.way = Way::Squeezing;
        }
    }

    /// A frame.
    pub(crate) fn step(&mut self) {
        match (self.way, self.axis) {
            (Way::Still, _) => {}
            (Way::Squeezing, Axis::Rows) => {
                if self.height > ROW_STEP {
                    self.height -= ROW_STEP;
                    for (row, source) in self.first_rows.iter_mut().enumerate() {
                        if (row as i32) < self.height {
                            *source = sampled(row as i32, self.height);
                        }
                    }
                } else {
                    self.height = STRIP;
                    self.axis = Axis::Columns;
                }
            }
            (Way::Squeezing, Axis::Columns) => {
                if self.width - COLUMN_STEP > 0 {
                    self.width -= COLUMN_STEP;
                } else {
                    // The new picture's strip.
                    self.way = Way::Growing;
                    self.shown = self.next.take().or(self.shown);
                    for (row, source) in self.first_rows.iter_mut().enumerate() {
                        *source = row as i32 * HEIGHT / NEW_STRIP_SPREAD;
                    }
                }
            }
            (Way::Growing, Axis::Columns) => {
                if self.width + COLUMN_STEP <= WIDTH {
                    self.width += COLUMN_STEP;
                } else {
                    self.axis = Axis::Rows;
                }
            }
            (Way::Growing, Axis::Rows) => {
                if self.height + ROW_STEP <= HEIGHT {
                    self.height += ROW_STEP;
                } else {
                    self.height = HEIGHT;
                    self.way = Way::Still;
                }
            }
        }
    }

    /// The drawing, its top-left at `(left, top)`, centred in the place.
    pub(crate) fn sprites(
        &self,
        (left, top): (i32, i32),
        picture: impl Fn(usize) -> i32,
    ) -> Vec<SpriteDraw> {
        let Some(Preview { track, direction }) = self.shown else {
            return Vec::new();
        };
        let id = picture(track);
        let mirror = match direction {
            TrackDirection::Forward => SpriteMirror::None,
            TrackDirection::Mirrored => SpriteMirror::Horizontal,
        };
        let x = left + (WIDTH - self.width) / 2;
        let y = top + (HEIGHT - self.height) / 2;
        let whole = Part {
            x: 0,
            y: 0,
            width: WIDTH,
            height: HEIGHT,
        };
        match (self.way, self.axis) {
            (Way::Still, _) => vec![SpriteDraw {
                id,
                x: left,
                y: top,
                mirror,
                part: None,
                size: None,
            }],
            // The picture sampled to its rows.
            (_, Axis::Rows) => vec![SpriteDraw {
                id,
                x,
                y,
                mirror,
                part: Some(whole),
                size: Some((self.width, self.height)),
            }],
            // The strip: a row of the picture each, to the width.
            (_, Axis::Columns) => (self.first_rows.iter().enumerate())
                .map(|(row, &source)| SpriteDraw {
                    id,
                    x,
                    y: y + row as i32,
                    mirror,
                    part: Some(Part {
                        y: source,
                        height: 1,
                        ..whole
                    }),
                    size: Some((self.width, 1)),
                })
                .collect(),
        }
    }

    /// The change runs.
    #[cfg(test)]
    fn moving(&self) -> bool {
        self.way != Way::Still
    }
}

impl crate::front_end::FrontEnd {
    /// The track menu's preview, one frame per 60 Hz frame passed: the chosen track and direction
    /// at once on entering (the init), a change squeezed (a box, a page, MIRROR).
    pub(crate) fn step_track_menu_preview(&mut self, elapsed_ms: u32) {
        if self.menu_id() != crate::handlers::TRACKS {
            self.track_menu.preview = None;
            self.track_menu.ms = 0;
            return;
        }
        let preview = Preview {
            track: self.track,
            direction: self.direction,
        };
        let squeeze = (self.track_menu.preview).get_or_insert_with(|| Squeeze::at_once(preview));
        squeeze.show(preview);
        self.track_menu.ms += elapsed_ms;
        while self.track_menu.ms >= crate::focus::STEP_MS {
            self.track_menu.ms -= crate::focus::STEP_MS;
            squeeze.step();
        }
    }

    /// The track menu's preview in option 42's place (mode 2).
    pub(crate) fn track_menu_preview(&self, menu: i32) -> Vec<SpriteDraw> {
        if menu != crate::handlers::TRACKS {
            return Vec::new();
        }
        let frame = self.option(crate::handlers::tracks::PREVIEW).frame;
        let preview = Preview {
            track: self.track,
            direction: self.direction,
        };
        let at_once = Squeeze::at_once(preview);
        let squeeze = self.track_menu.preview.as_ref().unwrap_or(&at_once);
        squeeze.sprites((frame.left, frame.top), crate::handlers::track_preview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(track: usize) -> Preview {
        Preview {
            track,
            direction: TrackDirection::Forward,
        }
    }

    /// Rows down by 15 to under 16, a strip of 5; columns down by 50; the new picture's strip
    /// out again, then its rows: 35 frames, the new picture still and whole.
    #[test]
    fn a_change_squeezes_out_and_grows_in() {
        let mut squeeze = Squeeze::at_once(preview(1));
        squeeze.show(preview(1));
        assert!(!squeeze.moving(), "the same picture");
        squeeze.show(preview(4));
        let mut sizes = Vec::new();
        while squeeze.moving() {
            squeeze.step();
            sizes.push((squeeze.width, squeeze.height));
            assert!(sizes.len() < 60, "stuck");
        }
        assert_eq!(&sizes[..3], [(288, 152), (288, 137), (288, 122)]);
        assert!(sizes.contains(&(38, 5)));
        assert_eq!(sizes.len(), 35);
        let sprites = squeeze.sprites((0, 0), |t| t as i32);
        assert_eq!(sprites.len(), 1);
        assert_eq!((sprites[0].id, sprites[0].part), (4, None));
    }

    /// The old strip keeps the last two squeezes' rows; the new one samples over 50.
    #[test]
    fn the_strips_keep_their_rows() {
        let mut squeeze = Squeeze::at_once(preview(1));
        squeeze.show(preview(2));
        while squeeze.axis == Axis::Rows {
            squeeze.step();
        }
        assert_eq!(squeeze.first_rows, [0, 83, 19, 29, 39]);
        let strip = squeeze.sprites((100, 50), |t| t as i32);
        assert_eq!(strip.len(), 5);
        assert_eq!((strip[0].x, strip[0].y, strip[0].id), (100, 50 + 81, 1));
        while squeeze.way == Way::Squeezing {
            squeeze.step();
        }
        assert_eq!(squeeze.first_rows, [0, 3, 6, 10, 13]);
        assert_eq!(squeeze.sprites((0, 0), |t| t as i32)[0].id, 2);
    }
}
