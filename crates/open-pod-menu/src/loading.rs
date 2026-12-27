// SPDX-License-Identifier: GPL-3.0-or-later
//! The loading screen: `MIMG\62.IMG`, a red bar filling its slot and, in a session, `AFFICH/WAITOP`
//! blinking while the others load.
//!
//! ```text
//! ┌──────────────────────────────┐
//! │          WAITOP (y 110)      │  half size, blinking, 250 ms on, 250 ms off
//! │             pod              │
//! │  ██████████░░░░░░░░░░░░░░░   │  x 90, y 420, 5 rows, 456 px when full
//! └──────────────────────────────┘
//! ```
//!
//! The bar advances a step after each loaded part, as the original's (12 steps of 38 px); the
//! port's loading has its own parts, so its steps are the full width shared among them.

use open_pod_formats::image::rgb555;
use open_pod_hud::{FontId, HudFonts, TextSize};

use open_pod_frame::{MenuFrame, Span, SpriteDraw, SpriteMirror, TextDraw, UNTINTED};

/// The image's file, `MIMG\62.IMG`, and its one image.
pub const LOADING_SCREEN: i32 = 62;
const IMAGE: i32 = 0;

/// The bar when full: the original's 12 steps of `38` px.
const FULL_WIDTH: u32 = 12 * 38;
const BAR_LEFT: i32 = 90;
const BAR_TOP: i32 = 420;
const BAR_ROWS: i32 = 5;
/// Written raw to the 16-bit screen; red as RGB555.
const BAR_COLOR: u16 = 30_720;

/// The waiting text: the menu font at half size, centred on x 320 and on y 110.
const WAIT_FONT: FontId = FontId(0);
const WAIT_SIZE: TextSize = TextSize::Half;
const WAIT_CENTRE: i32 = 320;
const WAIT_Y: i32 = 110;
const BLINK_MS: u32 = 250;

/// The bar's width with `done` of `parts` loaded.
fn bar_width(done: u32, parts: u32) -> u32 {
    (FULL_WIDTH * done.min(parts))
        .checked_div(parts)
        .unwrap_or(FULL_WIDTH)
}

/// The bar: empty while a session's machines meet before loading, else as far as loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadingBar {
    /// Nothing loaded yet.
    Empty,
    /// Some of the race's parts loaded.
    Loaded {
        /// Parts loaded.
        done: u32,
        /// The race's parts.
        parts: u32,
    },
}

/// The loading screen after `elapsed_ms`, with `waiting` blinking over it when given.
#[must_use]
pub fn loading_frame(
    elapsed_ms: u32,
    bar: LoadingBar,
    waiting: Option<&str>,
    fonts: &HudFonts,
) -> MenuFrame {
    let mut frame = MenuFrame {
        menu: LOADING_SCREEN,
        sprites: vec![SpriteDraw {
            id: IMAGE,
            x: 0,
            y: 0,
            mirror: SpriteMirror::None,
            part: None,
            size: None,
        }],
        ..MenuFrame::default()
    };

    let width = match bar {
        LoadingBar::Empty => 0,
        LoadingBar::Loaded { done, parts } => bar_width(done, parts) as i32,
    };
    if width > 0 {
        frame.spans = (BAR_TOP..BAR_TOP + BAR_ROWS)
            .map(|y| Span {
                y,
                left: BAR_LEFT,
                right: BAR_LEFT + width - 1,
                color: rgb555(BAR_COLOR),
            })
            .collect();
    }

    // Shown first, then hidden, by turns.
    let shown = (elapsed_ms / BLINK_MS).is_multiple_of(2);
    if let Some(text) = waiting.filter(|_| shown) {
        let (text_width, _) = fonts.get(WAIT_FONT).measure(text.as_bytes(), WAIT_SIZE);
        frame.texts.push(TextDraw {
            font: WAIT_FONT,
            size: WAIT_SIZE,
            x: WAIT_CENTRE - text_width / 4 * 2,
            y: WAIT_Y,
            text: text.to_owned(),
            tint: UNTINTED,
        });
    }
    frame
}

#[cfg(test)]
mod tests {
    use open_pod_data::{DirSource, GameData, locate_data_dir};

    use super::*;

    fn fonts() -> Option<HudFonts> {
        let data = GameData::new(DirSource::new(locate_data_dir(None)?));
        Some(HudFonts::new(&data.load_menu_fonts().ok()?))
    }

    fn drawn_width(frame: &MenuFrame) -> i32 {
        frame
            .spans
            .first()
            .map_or(0, |span| span.right - span.left + 1)
    }

    /// The bar shows the parts loaded, however long they took: a slow machine sees it fill.
    #[test]
    fn the_bar_follows_the_loaded_parts() {
        let Some(fonts) = fonts() else { return };
        let late = 10_000;
        let width = |done| {
            let bar = LoadingBar::Loaded { done, parts: 7 };
            drawn_width(&loading_frame(late, bar, None, &fonts))
        };
        assert_eq!(width(0), 0);
        assert_eq!(width(3), 456 * 3 / 7);
        assert_eq!(width(7), 456);
        // A part too many fills no further.
        assert_eq!(width(8), 456);

        let bar = LoadingBar::Loaded { done: 1, parts: 2 };
        let half = loading_frame(late, bar, None, &fonts);
        assert_eq!(half.spans.len(), BAR_ROWS as usize);
        assert!(half.spans.iter().all(|span| span.left == BAR_LEFT));
        assert_eq!(half.spans[0].color, [247, 0, 0]);
    }

    #[test]
    fn the_waiting_text_blinks_centred() {
        let Some(fonts) = fonts() else { return };
        let text = "WAITING";
        let shown = loading_frame(
            0,
            LoadingBar::Loaded { done: 1, parts: 1 },
            Some(text),
            &fonts,
        );
        let [drawn] = shown.texts.as_slice() else {
            panic!("one text expected");
        };
        // Half size, measured so.
        assert_eq!(drawn.size, TextSize::Half);
        let (width, _) = fonts
            .get(WAIT_FONT)
            .measure(text.as_bytes(), TextSize::Half);
        assert!((drawn.x + width / 2 - WAIT_CENTRE).abs() <= 2);
        assert_eq!(drawn.y, WAIT_Y);

        assert_eq!(
            loading_frame(
                BLINK_MS,
                LoadingBar::Loaded { done: 1, parts: 1 },
                Some(text),
                &fonts
            )
            .texts
            .len(),
            0
        );
        assert_eq!(
            loading_frame(
                2 * BLINK_MS,
                LoadingBar::Loaded { done: 1, parts: 1 },
                Some(text),
                &fonts
            )
            .texts
            .len(),
            1
        );
        assert_eq!(
            loading_frame(0, LoadingBar::Loaded { done: 1, parts: 1 }, None, &fonts)
                .texts
                .len(),
            0
        );
    }

    #[test]
    fn the_bar_stays_empty_while_the_machines_meet() {
        let Some(fonts) = fonts() else { return };
        let meeting = loading_frame(10_000, LoadingBar::Empty, Some("WAITING"), &fonts);
        assert_eq!(meeting.spans.len(), 0);
        assert_eq!(meeting.texts.len(), 1);
    }
}
