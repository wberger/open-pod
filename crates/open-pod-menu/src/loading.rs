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
//! *Port:* loading takes no time, so the bar follows a clock, a pixel at a time where the original
//! jumps 12 steps of 38 px.

use open_pod_formats::picture::rgb555;
use open_pod_hud::{FontId, HudFonts, TextSize};

use open_pod_frame::{MenuFrame, Span, SpriteDraw, SpriteMirror, TextDraw};

/// The picture's file, `MIMG\62.IMG`, and its one picture.
pub const LOADING_SCREEN: i32 = 62;
const PICTURE: i32 = 0;

/// The bar: 12 steps of `0x26` px, one after each loaded part.
const FULL_WIDTH: u32 = 12 * 0x26;
const BAR_LEFT: i32 = 90;
const BAR_TOP: i32 = 420;
const BAR_ROWS: i32 = 5;
/// Written raw to the 16-bit screen; red as RGB555.
const BAR_COLOR: u16 = 0x7800;

/// *Port:* the time the bar takes to fill.
pub const LOADING_MS: u32 = 750;

/// The waiting text: the menu font at half size, centred on x 320 and on y 110.
const WAIT_FONT: FontId = FontId(0);
const WAIT_SIZE: TextSize = TextSize::Half;
const WAIT_CENTRE: i32 = 320;
const WAIT_Y: i32 = 110;
const BLINK_MS: u32 = 250;

/// The bar's width after `elapsed_ms`.
fn bar_width(elapsed_ms: u32) -> u32 {
    (elapsed_ms.saturating_mul(FULL_WIDTH) / LOADING_MS).min(FULL_WIDTH)
}

/// Whether the bar is full.
#[must_use]
pub fn loading_done(elapsed_ms: u32) -> bool {
    bar_width(elapsed_ms) == FULL_WIDTH
}

/// The bar: empty while a session's machines meet before loading, else filling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadingBar {
    /// Nothing loaded yet.
    Empty,
    /// Filling with the clock, then full.
    Filling,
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
            id: PICTURE,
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
        LoadingBar::Filling => bar_width(elapsed_ms) as i32,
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
            x: WAIT_CENTRE - (text_width >> 2) * 2,
            y: WAIT_Y,
            text: text.to_owned(),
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

    #[test]
    fn the_bar_fills_its_slot_smoothly() {
        let Some(fonts) = fonts() else { return };
        assert_eq!(
            loading_frame(0, LoadingBar::Filling, None, &fonts)
                .spans
                .len(),
            0
        );

        let half = loading_frame(LOADING_MS / 2, LoadingBar::Filling, None, &fonts);
        assert_eq!(drawn_width(&half), 228);
        assert_eq!(half.spans.len(), BAR_ROWS as usize);
        assert!(half.spans.iter().all(|span| span.left == BAR_LEFT));
        assert_eq!(half.spans[0].color, [0xF7, 0, 0]);
        // A pixel at a time: no jumps.
        let widths: Vec<i32> = (0..=LOADING_MS)
            .map(|ms| drawn_width(&loading_frame(ms, LoadingBar::Filling, None, &fonts)))
            .collect();
        assert!(widths.windows(2).all(|w| (0..=1).contains(&(w[1] - w[0]))));
        assert!(!loading_done(LOADING_MS - 1));

        for elapsed in [LOADING_MS, 10 * LOADING_MS] {
            assert!(loading_done(elapsed));
            assert_eq!(
                drawn_width(&loading_frame(elapsed, LoadingBar::Filling, None, &fonts)),
                456
            );
        }
    }

    #[test]
    fn the_waiting_text_blinks_centred() {
        let Some(fonts) = fonts() else { return };
        let text = "WAITING";
        let shown = loading_frame(0, LoadingBar::Filling, Some(text), &fonts);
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
            loading_frame(BLINK_MS, LoadingBar::Filling, Some(text), &fonts)
                .texts
                .len(),
            0
        );
        assert_eq!(
            loading_frame(2 * BLINK_MS, LoadingBar::Filling, Some(text), &fonts)
                .texts
                .len(),
            1
        );
        assert_eq!(
            loading_frame(0, LoadingBar::Filling, None, &fonts)
                .texts
                .len(),
            0
        );
    }

    #[test]
    fn the_bar_stays_empty_while_the_machines_meet() {
        let Some(fonts) = fonts() else { return };
        let meeting = loading_frame(10 * LOADING_MS, LoadingBar::Empty, Some("WAITING"), &fonts);
        assert_eq!(meeting.spans.len(), 0);
        assert_eq!(meeting.texts.len(), 1);
    }
}
