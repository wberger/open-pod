// SPDX-License-Identifier: GPL-3.0-or-later
//! The focused option's animated border and the glove cursor.
//!
//! Each menu gives its focused option a style and insets. The port's menus use two styles:
//!
//! ```text
//! style 0: a two-pixel frame whose colour runs from black to green and back
//!          along its edges, the run moving on each frame
//! style 3: two one-pixel frames with notched corners, the whole pulsing
//!          between red and yellow
//! style 5: style 3's pulse on two ellipses, one inside the other, for the
//!          round buttons
//! ```

use std::f64::consts::TAU;

use open_pod_formats::menu::{Frame, SCREEN_HEIGHT, SCREEN_WIDTH};
use open_pod_hud::{FontId, HudFonts, TextSize};

use crate::menu_id::MenuId;
use open_pod_frame::{Span, TextDraw, UNTINTED};

/// The game redraws once a frame; the port steps the animations at 60 Hz *(inferred: the
/// original's page flips wait for the display)*.
pub(crate) const STEP_MS: u32 = 1000 / 60;

/// Style 0's colours: black to green.
const RUN_FROM: [u8; 3] = [0, 0, 0];
const RUN_TO: [u8; 3] = [0, 255, 0];
/// Style 4's run starts blue and ends black.
const BLUE_FROM: [u8; 3] = [70, 150, 249];
/// Style 3's colours: red to yellow.
const PULSE_FROM: [u8; 3] = [255, 0, 0];
const PULSE_TO: [u8; 3] = [255, 255, 0];
/// Style 3's blend steps.
const PULSE_STEPS: i32 = 16;
/// Style 5 puts an ellipse's pixel every hundredth of a radian.
const ELLIPSE_STEP: f64 = 0.01;

/// The cursor: font 2's `#`, the glove (`cuir.TGA`), standing 40 pixels below the pointer.
const CURSOR_FONT: FontId = FontId(2);
const CURSOR_GLYPH: &str = "#";
const CURSOR_DROP: i32 = 40;
/// The cursor keeps 5 pixels from the left and a pixel from the right edge.
const CURSOR_LEFT: i32 = 5;

/// How a focused option is framed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// The running black-to-green frame.
    Run,
    /// Style 4: the frame running blue to black.
    RunBlue,
    /// The red-yellow pulse.
    Pulse,
    /// Style 5: the pulse on an ellipse, for round buttons.
    PulseEllipse,
}

/// A focused option's style and insets: `x + left`, `y + top`, `width − narrower`,
/// `height − lower`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Border {
    style: Style,
    insets: [i32; 4],
}

impl Border {
    pub(crate) const fn new(style: Style, insets: [i32; 4]) -> Self {
        Self { style, insets }
    }
}

/// The border of an option, by menu and option: the port's screens' own, else the original's.
pub(crate) fn border(menu: MenuId, option: usize) -> Border {
    crate::graphics::border(menu, option)
        .or_else(|| crate::multi_player::border(menu, option))
        .unwrap_or_else(|| original_border(menu, option))
}

/// The original's border of an option (run for every option of the shipped menus the port opens).
fn original_border(menu: MenuId, option: usize) -> Border {
    use Style::{Pulse, PulseEllipse, Run, RunBlue};
    match (menu, option) {
        (MenuId::Results | MenuId::ThreeLapsResults, 1) | (MenuId::GhostResults, 4) => {
            Border::new(Run, [0; 4])
        }
        (MenuId::GhostResults, 1) => Border::new(Run, [5, 5, 0, 0]),
        (MenuId::GhostResults, 2) => Border::new(Run, [4, 4, 2, 0]),
        (MenuId::GhostResults, 3) => Border::new(Run, [5, 4, 2, 0]),
        (MenuId::Options, 1) => Border::new(Pulse, [8, 5, 0, 2]),
        (MenuId::Options, 8) => Border::new(Pulse, [0, 1, 3, 5]),
        (MenuId::Options, 19..=20) => Border::new(PulseEllipse, [0; 4]),
        (MenuId::Options, 22) => Border::new(Pulse, [1, 3, 2, 5]),
        (MenuId::Controls, 6 | 7) => Border::new(Run, [7, 8, 15, 14]),
        (MenuId::Tracks, 28) => Border::new(Run, [7, 4, 13, 10]),
        (MenuId::Tracks, 29..=40 | 47..=50) => Border::new(Run, [0, -2, 0, 1]),
        (MenuId::Tracks, 43) => Border::new(Run, [9, 4, 17, 9]),
        (MenuId::Tracks, 59) => Border::new(Run, [8, 5, 17, 10]),
        (MenuId::TimeAttack, 11) => Border::new(Pulse, [4, 5, 7, 8]),
        (MenuId::TimeAttack, 13) => Border::new(Pulse, [5, 5, 8, 9]),
        (MenuId::TimeAttack, 15 | 17) => Border::new(Pulse, [5, 5, 7, 8]),
        (MenuId::TimeAttack, 19) => Border::new(Pulse, [5, 5, 7, 9]),
        (MenuId::NextTrack | MenuId::FirstTrack, 0) => Border::new(Run, [8, 5, 0, 0]),
        (MenuId::Setup, 0) => Border::new(Run, [0, 0, -1, 0]),
        (MenuId::Setup, 2) => Border::new(Run, [0, 0, -4, 0]),
        (MenuId::Setup, 3) => Border::new(Run, [0, 0, -3, 0]),
        (MenuId::Pause, 1..=2) => Border::new(Run, [0, 0, 2, 1]),
        (MenuId::Pause, 3) => Border::new(Run, [0, 0, 1, 1]),
        (MenuId::Pause, 4) => Border::new(Run, [0, 0, 1, 2]),
        (MenuId::Records, 1) => Border::new(Run, [0, 0, 5, 2]),
        (MenuId::ChampionshipStart, 16) => Border::new(RunBlue, [8, 8, 20, 18]),
        (MenuId::ChampionshipStart, 17) => Border::new(RunBlue, [8, 5, 19, 19]),
        (MenuId::ChampionshipStart, 18) => Border::new(RunBlue, [0, 0, 10, 8]),
        (MenuId::Lobby, 7 | 8) => Border::new(PulseEllipse, [3, 4, 0, 0]),
        (MenuId::Lobby, 16) => Border::new(Pulse, [3, 0, 3, 0]),
        (MenuId::Lobby, 17) => Border::new(Pulse, [0, 2, 0, 2]),
        (MenuId::Lobby, 87) => Border::new(Pulse, [8, 5, 17, 10]),
        (MenuId::Lobby, 88) => Border::new(Pulse, [8, 9, 16, 16]),
        (MenuId::Connection, 5) => Border::new(Pulse, [9, 7, 16, 10]),
        (MenuId::Connection, 6 | 8) => Border::new(Pulse, [2, 0, 2, 0]),
        (MenuId::Connection, 27) => Border::new(Pulse, [7, 4, 11, 9]),
        (MenuId::Standings, 1 | 7) => Border::new(Run, [1, 1, 2, 3]),
        (MenuId::Standings, 2) => Border::new(Run, [2, 0, 3, 2]),
        (MenuId::Standings, 3) => Border::new(Run, [0, 1, 4, 3]),
        (MenuId::Standings, 4) => Border::new(Run, [1, 2, 2, 3]),
        (MenuId::Standings, 5) => Border::new(Run, [2, 2, 4, 4]),
        (MenuId::Standings, 9) => Border::new(Run, [3, 3, 6, 4]),
        (MenuId::Standings, 10) => Border::new(Run, [3, 2, 6, 4]),
        (MenuId::Standings, 11) => Border::new(Run, [8, 5, 28, 13]),
        (MenuId::Standings, 12) => Border::new(Run, [6, 7, 13, 12]),
        (MenuId::ThreeLapsMore, _) => Border::new(Run, [7, 5, 12, 12]),
        (MenuId::Results, _) => Border::new(Run, [5, 6, 5, 3]),
        (MenuId::GhostResults, _) => Border::new(Run, [6, 6, 13, 10]),
        (MenuId::FreeResults, _) => Border::new(Run, [6, 6, 14, 10]),
        (MenuId::ThreeLapsResults, _) => Border::new(Run, [7, 4, 12, 11]),
        (
            MenuId::Options
            | MenuId::RaceMode
            | MenuId::TimeAttack
            | MenuId::Cars
            | MenuId::Lobby
            | MenuId::Connection,
            _,
        ) => Border::new(Pulse, [0; 4]),
        (MenuId::Records, _) => Border::new(Run, [0, 0, 3, 3]),
        (MenuId::ChampionshipStart | MenuId::ChampionshipSave, _) => Border::new(RunBlue, [0; 4]),
        _ => Border::new(Run, [0; 4]),
    }
}

/// The animations' counters: they run on across options and menus.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Animation {
    /// Style 0's place in its run and direction.
    run: i32,
    run_step: i32,
    /// Style 3's blend and direction.
    pulse: i32,
    pulse_step: i32,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            run: 0,
            run_step: 1,
            pulse: 0,
            pulse_step: 1,
        }
    }
}

impl Animation {
    /// Draws a border, and steps its animation as one frame of the game does.
    pub(crate) fn draw(&mut self, border: Border, frame: &Frame, spans: &mut Vec<Span>) {
        let [left, top, narrower, lower] = border.insets;
        let x = frame.left + left;
        let y = frame.top + top;
        let w = frame.right - frame.left - narrower;
        let h = frame.bottom - frame.top - lower;
        match border.style {
            Style::Run => self.run(x, y, w, h, (RUN_FROM, RUN_TO), spans),
            Style::RunBlue => self.run(x, y, w, h, (BLUE_FROM, RUN_FROM), spans),
            Style::Pulse => self.pulse(x, y, w, h, spans),
            Style::PulseEllipse => self.pulse_ellipse(x, y, w, h, spans),
        }
    }

    /// Styles 0 and 4: two pixels thick, clockwise from the top-left corner; each pair of pixels
    /// takes the run's next colour.
    fn run(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        (from, to): ([u8; 3], [u8; 3]),
        spans: &mut Vec<Span>,
    ) {
        let period = run_period(w + h);
        let mut put = |spans: &mut Vec<Span>, a: (i32, i32), b: (i32, i32)| {
            let color = blend(from, to, self.run, period);
            for (px, py) in [a, b] {
                spans.push(pixel(px, py, color));
            }
            let next = self.run + self.run_step;
            if next > period {
                self.run = period;
                self.run_step = -1;
            } else if next < 0 {
                self.run = 0;
                self.run_step = 1;
            } else {
                self.run = next;
            }
        };
        for i in 0..=w {
            put(spans, (x + i, y), (x + i, y - 1));
        }
        for i in 0..=h {
            put(spans, (x + w, y + i), (x + w + 1, y + i));
        }
        for i in 0..=w {
            put(spans, (x + w - i, y + h), (x + w - i, y + h + 1));
        }
        for i in 0..=h {
            put(spans, (x, y + h - i), (x - 1, y + h - i));
        }
    }

    /// Style 3: two outlines, one wider and one taller, which notch the corners.
    fn pulse(&mut self, x: i32, y: i32, w: i32, h: i32, spans: &mut Vec<Span>) {
        let color = self.pulse_color();
        outline(x - 1, y, w + 1, h - 1, color, spans);
        outline(x, y - 1, w - 1, h + 1, color, spans);
        self.step_pulse();
    }

    /// Style 5: two ellipses about the same centre, the inner a pixel in from the outer.
    fn pulse_ellipse(&mut self, x: i32, y: i32, w: i32, h: i32, spans: &mut Vec<Span>) {
        let color = self.pulse_color();
        ellipse(x - 1, y, w, h, color, spans);
        ellipse(x, y + 1, w - 2, h - 2, color, spans);
        self.step_pulse();
    }

    fn pulse_color(&self) -> [u8; 3] {
        blend(PULSE_FROM, PULSE_TO, self.pulse, PULSE_STEPS)
    }

    /// The pulse's blend one step on, turning at red and at yellow.
    fn step_pulse(&mut self) {
        self.pulse += self.pulse_step;
        if self.pulse > PULSE_STEPS {
            self.pulse = PULSE_STEPS;
            self.pulse_step = -1;
        } else if self.pulse < 0 {
            self.pulse = 0;
            self.pulse_step = 1;
        }
    }
}

/// Style 0's run length from the frame's width plus height.
fn run_period(size: i32) -> i32 {
    if size < 70 {
        size + 3
    } else if size < 220 {
        size - 5
    } else {
        size - 11
    }
}

/// `from·(steps − at) + to·at`, over `steps` *(the game blends 16-bit pixels; the port
/// blends 8-bit channels)*.
fn blend(from: [u8; 3], to: [u8; 3], at: i32, steps: i32) -> [u8; 3] {
    let steps = steps.max(1);
    let at = at.clamp(0, steps);
    std::array::from_fn(|c| {
        ((i32::from(from[c]) * (steps - at) + i32::from(to[c]) * at) / steps) as u8
    })
}

/// A one-pixel outline: the top and left edges from `(x, y)`, the right edge at `x + w`, the bottom
/// at `y + h`; the bottom-right pixel stays out.
pub(crate) fn outline(x: i32, y: i32, w: i32, h: i32, color: [u8; 3], spans: &mut Vec<Span>) {
    if w <= 0 || h <= 0 {
        return;
    }
    spans.push(Span {
        y,
        left: x,
        right: x + w - 1,
        color,
    });
    spans.push(Span {
        y: y + h,
        left: x,
        right: x + w - 1,
        color,
    });
    for row in y..y + h {
        spans.push(pixel(x, row, color));
        spans.push(pixel(x + w, row, color));
    }
}

/// An ellipse inscribed in `w × h` from `(x, y)`, as points every [`ELLIPSE_STEP`] radians:
/// `centre + (w·cos a / 2, h·sin a / 2)`, truncated towards the centre. The truncation leaves
/// the left, top and bottom a pixel short of the right.
fn ellipse(x: i32, y: i32, w: i32, h: i32, color: [u8; 3], spans: &mut Vec<Span>) {
    let (cx, cy) = (x + w / 2, y + h / 2);
    let (w, h) = (f64::from(w), f64::from(h));
    let mut last = None;
    let mut angle = 0.0_f64;
    while angle < TAU {
        let (sin, cos) = angle.sin_cos();
        let point = (cx + (w * cos / 2.0) as i32, cy + (h * sin / 2.0) as i32);
        // Neighbouring angles often land on the same pixel: one span for it.
        if last != Some(point) {
            spans.push(pixel(point.0, point.1, color));
            last = Some(point);
        }
        angle += ELLIPSE_STEP;
    }
}

fn pixel(x: i32, y: i32, color: [u8; 3]) -> Span {
    Span {
        y,
        left: x,
        right: x,
        color,
    }
}

/// The glove at the pointer, kept on the screen.
pub(crate) fn cursor(fonts: &HudFonts, (x, y): (i32, i32)) -> TextDraw {
    let (width, height) = fonts
        .get(CURSOR_FONT)
        .measure(CURSOR_GLYPH.as_bytes(), TextSize::Full);
    let x = if x < CURSOR_LEFT {
        CURSOR_LEFT
    } else if x + width >= SCREEN_WIDTH {
        SCREEN_WIDTH - width - 1
    } else {
        x
    };
    let line = y + CURSOR_DROP;
    let line = if line <= height + CURSOR_LEFT {
        height + CURSOR_LEFT + 1
    } else {
        line.min(SCREEN_HEIGHT)
    };
    TextDraw {
        font: CURSOR_FONT,
        size: TextSize::Full,
        x,
        y: line,
        text: CURSOR_GLYPH.to_owned(),
        tint: UNTINTED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original's borders (run on the shipped menus): the championship track's OK sits 8 right
    /// and 5 down of its frame, on the button's plate; Time Attack's Top 5 ranks pulse inside
    /// theirs; the championship's New runs blue to black (style 4).
    #[test]
    fn borders_are_the_originals_on_every_menu() {
        assert_eq!(
            border(MenuId::from(21), 0),
            Border::new(Style::Run, [8, 5, 0, 0])
        );
        assert_eq!(
            border(MenuId::from(20), 0),
            Border::new(Style::Run, [8, 5, 0, 0])
        );
        assert_eq!(
            border(MenuId::from(18), 11),
            Border::new(Style::Pulse, [4, 5, 7, 8])
        );
        assert_eq!(
            border(MenuId::from(60), 11),
            Border::new(Style::Run, [8, 5, 28, 13])
        );
        assert_eq!(
            border(MenuId::from(40), 16),
            Border::new(Style::RunBlue, [8, 8, 20, 18])
        );
        assert_eq!(
            border(MenuId::from(4), 0),
            Border::new(Style::Run, [5, 6, 5, 3])
        );
    }

    /// Controls run green, the save menu blue, the lobby and the connection screen pulse, with
    /// their insets.
    #[test]
    fn controls_saves_lobby_and_connection_are_the_originals() {
        assert_eq!(
            original_border(MenuId::from(13), 0),
            Border::new(Style::Run, [0; 4])
        );
        assert_eq!(
            original_border(MenuId::from(13), 6),
            Border::new(Style::Run, [7, 8, 15, 14])
        );
        assert_eq!(
            original_border(MenuId::from(45), 3),
            Border::new(Style::RunBlue, [0; 4])
        );
        assert_eq!(
            original_border(MenuId::from(51), 0),
            Border::new(Style::Pulse, [0; 4])
        );
        assert_eq!(
            original_border(MenuId::from(51), 7),
            Border::new(Style::PulseEllipse, [3, 4, 0, 0])
        );
        assert_eq!(
            original_border(MenuId::from(51), 16),
            Border::new(Style::Pulse, [3, 0, 3, 0])
        );
        assert_eq!(
            original_border(MenuId::from(51), 17),
            Border::new(Style::Pulse, [0, 2, 0, 2])
        );
        assert_eq!(
            original_border(MenuId::from(51), 87),
            Border::new(Style::Pulse, [8, 5, 17, 10])
        );
        assert_eq!(
            original_border(MenuId::from(51), 88),
            Border::new(Style::Pulse, [8, 9, 16, 16])
        );
        assert_eq!(
            original_border(MenuId::from(53), 1),
            Border::new(Style::Pulse, [0; 4])
        );
        assert_eq!(
            original_border(MenuId::from(53), 5),
            Border::new(Style::Pulse, [9, 7, 16, 10])
        );
        assert_eq!(
            original_border(MenuId::from(53), 8),
            Border::new(Style::Pulse, [2, 0, 2, 0])
        );
        assert_eq!(
            original_border(MenuId::from(53), 27),
            Border::new(Style::Pulse, [7, 4, 11, 9])
        );
    }

    #[test]
    fn the_run_walks_black_to_green_and_back() {
        let mut animation = Animation::default();
        let mut spans = Vec::new();
        // 20 + 10 = 30: a run of 33 pixel pairs.
        animation.run(0, 0, 20, 10, (RUN_FROM, RUN_TO), &mut spans);
        assert_eq!(spans[0].color, RUN_FROM);
        assert_eq!(spans[2 * 33].color, RUN_TO);
        // Two pixels per step, 2·(21 + 11) steps around.
        assert_eq!(spans.len(), 2 * 2 * (21 + 11));
        // Up to 33 by the 34th pair, then down for the other 30.
        assert_eq!((animation.run, animation.run_step), (3, -1));
    }

    #[test]
    fn the_pulse_bounces_between_red_and_yellow() {
        let mut animation = Animation::default();
        let frame = Frame {
            top: 10,
            bottom: 40,
            left: 10,
            right: 110,
        };
        let border = Border::new(Style::Pulse, [0; 4]);
        let mut colors = Vec::new();
        for _ in 0..=2 * PULSE_STEPS + 1 {
            let mut spans = Vec::new();
            animation.draw(border, &frame, &mut spans);
            colors.push(spans[0].color);
        }
        // At the turn the blend holds for a frame, as the game's clamps do.
        assert_eq!(colors[0], PULSE_FROM);
        assert_eq!((colors[16], colors[17]), (PULSE_TO, PULSE_TO));
        assert_eq!(colors[33], PULSE_FROM);
    }

    /// The round buttons pulse on an ellipse: the options' volume − and +, the lobby's countdown
    /// − and + (the host's).
    #[test]
    fn round_buttons_pulse_on_an_ellipse() {
        for option in [19, 20] {
            assert_eq!(
                border(MenuId::Options, option),
                Border::new(Style::PulseEllipse, [0; 4])
            );
        }
        for option in [7, 8] {
            assert_eq!(
                border(MenuId::Lobby, option),
                Border::new(Style::PulseEllipse, [3, 4, 0, 0])
            );
        }
    }

    /// A volume button's 40×40 frame: two rings around (309, 20), 20 and 19 pixels out at angle
    /// 0. The truncated offsets fall a pixel short on the left, top and bottom: 3.14 and 1.57 lie
    /// just off π and π/2.
    #[test]
    fn the_ellipse_rings_hug_the_frame() {
        let frame = Frame {
            top: 0,
            bottom: 40,
            left: 290,
            right: 330,
        };
        let mut spans = Vec::new();
        Animation::default().draw(Border::new(Style::PulseEllipse, [0; 4]), &frame, &mut spans);
        let (cx, cy) = (309, 20);
        let distance = |span: &Span| (span.left - cx, span.y - cy);
        let right = spans.iter().map(|s| distance(s).0).max();
        let left = spans.iter().map(|s| distance(s).0).min();
        let bottom = spans.iter().map(|s| distance(s).1).max();
        let top = spans.iter().map(|s| distance(s).1).min();
        assert_eq!(
            (left, right, top, bottom),
            (Some(-19), Some(20), Some(-19), Some(19))
        );

        // Both rings at angle 0, one pixel each, all in the pulse's first colour.
        assert!(spans.contains(&pixel(cx + 20, cy, PULSE_FROM)));
        assert!(spans.contains(&pixel(cx + 19, cy, PULSE_FROM)));
        assert!(
            spans
                .iter()
                .all(|s| s.left == s.right && s.color == PULSE_FROM)
        );
    }

    #[test]
    fn the_ellipse_pulses_with_the_rectangles() {
        let mut animation = Animation::default();
        let frame = Frame {
            top: 0,
            bottom: 40,
            left: 0,
            right: 40,
        };
        let mut spans = Vec::new();
        animation.draw(Border::new(Style::PulseEllipse, [0; 4]), &frame, &mut spans);
        animation.draw(Border::new(Style::Pulse, [0; 4]), &frame, &mut spans);
        assert_eq!(animation.pulse, 2);
    }

    #[test]
    fn run_lengths_follow_the_frame_size() {
        assert_eq!(run_period(40), 43);
        assert_eq!(run_period(140), 135);
        assert_eq!(run_period(300), 289);
    }
}
