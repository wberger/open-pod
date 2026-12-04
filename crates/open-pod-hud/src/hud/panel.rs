// SPDX-License-Identifier: GPL-3.0-or-later
//! The time panel: the total and the laps, the lap record, the gap messages, the race-over and
//! network-end messages, laid out for one view of the whole screen.

use open_pod_math::Fixed;

use super::{
    GAP_SHOWN, GapMessage, Hud, HudTexts, LAP_ROWS, LAYOUT_WIDTH, SAMPLE, Seat, TextDraw,
    WRONG_WAY, centred_draw, draw, gap_text, latin1,
};
use crate::fonts::{FontId, HudFonts, TextSize};
use crate::message::{self, Tick, TimedMessage};
use crate::state::{HudState, Players, Run};
use crate::time;

/// The time panel's places, for one view of the whole screen.
#[derive(Clone, Copy, Debug)]
pub(super) struct PanelLayout {
    pub(super) total: (i32, i32),
    pub(super) laps_heading: (i32, i32),
    pub(super) laps: (i32, i32),
    pub(super) record_label: (i32, i32),
    pub(super) record: (i32, i32),
    pub(super) wrong_way: (i32, i32),
    pub(super) countdown: (i32, i32),
    pub(super) row_step: i32,
    /// A digit of the panel's font.
    pub(super) digit: (i32, i32),
    /// The splits' lines: their first, and where a time without minutes stands.
    pub(super) splits: (i32, i32),
    pub(super) splits_time_x: i32,
    /// Labels over times: the session's best, the total record.
    pub(super) session_best_label: (i32, i32),
    pub(super) session_best: (i32, i32),
    pub(super) total_record_label: (i32, i32),
    pub(super) total_record: (i32, i32),
    /// The sector records: label, and the line above the first.
    pub(super) sector_records_label: (i32, i32),
    pub(super) sector_records: (i32, i32),
    /// The gap messages' lines: to the car ahead, and above it to the car behind.
    pub(super) gap_ahead_y: i32,
    pub(super) gap_behind_y: i32,
}

/// The panel's places from its fonts: `w`, `h` measure a digit of the first font. Time Attack moves
/// the lists to the top and the records to the right; with two players taking turns the lap list
/// starts three of its lines down.
pub(super) fn panel_layout(
    fonts: &HudFonts,
    panel: [(FontId, TextSize); 2],
    texts: &HudTexts,
    (run, players): (Run, Players),
    height: i32,
) -> PanelLayout {
    let (font, size) = panel[0];
    let (w, h) = fonts.get(font).measure(SAMPLE, size);
    let (big, big_size) = panel[1];
    let (ww, wh) = fonts.get(big).measure(WRONG_WAY, big_size);
    let measure = |text: &str| fonts.get(font).measure(&latin1(text), size).0;

    let (half_w, half_h) = (LAYOUT_WIDTH / 2, height / 2);
    let right = LAYOUT_WIDTH - 9 * w;
    // The lists' top, the splits' column, the lap record's place.
    let (list_top, splits_x, record) = match run {
        Run::Race => (8 * h, LAYOUT_WIDTH - 11 * w, (2, 8 * h)),
        Run::TimeAttack | Run::FreePractice => {
            (h + 2, LAYOUT_WIDTH - 12 * w, (right, height - 5 * h - 5))
        }
    };
    let laps_top = match players {
        Players::One => list_top,
        Players::TakingTurns => 3 * list_top,
    };
    let (laps_x, heading_x) = centred(LAYOUT_WIDTH - 8 * w, w, measure(&texts.laps));
    let (record_x, record_label_x) = centred(record.0, w, measure(&texts.best_lap));
    let best_y = height - 2 * h;
    let (best_x, best_label_x) = centred(right, w, measure(&texts.your_best));
    let total_y = height - 7 * h - 10;
    let (total_x, total_label_x) = centred(right, w, measure(&texts.best_total));
    let (sectors_x, sectors_label_x) = centred(w + 2, w, measure(&texts.best_part));
    PanelLayout {
        total: (half_w - 4 * w, height - h - 2),
        laps_heading: (heading_x, laps_top),
        laps: (laps_x, laps_top + h),
        record_label: (record_label_x, record.1),
        record: (record_x, record.1 + h - 2),
        digit: (w, h),
        splits: (splits_x, list_top),
        splits_time_x: splits_x + 4 * w,
        session_best_label: (best_label_x, best_y),
        session_best: (best_x, best_y + h - 2),
        total_record_label: (total_label_x, total_y),
        total_record: (total_x, total_y + h - 2),
        sector_records_label: (sectors_label_x, h + 2),
        sector_records: (sectors_x, h + 2),
        wrong_way: (half_w - ww / 2, half_h + wh / 2),
        countdown: (half_w - ww * 3 / 20, half_h),
        row_step: h - 2,
        gap_ahead_y: height / 4,
        gap_behind_y: height / 4 - h,
    }
}

/// A column and its heading centred on it, kept on the screen: `(column, heading)`.
fn centred(column: i32, w: i32, heading: i32) -> (i32, i32) {
    let x = 4 * w + column - heading / 2;
    if x < 1 {
        (column + 1 - x, 1)
    } else if x + heading >= LAYOUT_WIDTH {
        (
            column - (x + heading - LAYOUT_WIDTH - 1),
            LAYOUT_WIDTH - heading - 1,
        )
    } else {
        (column, x)
    }
}

impl Hud {
    /// Centred at three quarters of the height, before the panel and even without it.
    pub(super) fn race_over_message(&mut self, now: Fixed, dt: Fixed, out: &mut Vec<TextDraw>) {
        let Some(message) = &mut self.race_over else {
            return;
        };
        match message.tick(now, dt) {
            Tick::Over => self.race_over = None,
            Tick::Hidden => {}
            Tick::Shown => {
                let (font, size) = self.panel_fonts[0];
                let (width, _) = self.fonts.get(font).measure(&message.text, size);
                // A quarter of the width, twice.
                let x = LAYOUT_WIDTH / 2 - (width >> 2) * 2;
                let y = self.seat.layout_height() * 3 / 4;
                out.push(centred_draw(font, x, y, message.text.clone(), size));
            }
        }
    }

    /// Centred, standing on the view's bottom less 2 (alignment 1).
    pub(super) fn notice_message(&mut self, now: Fixed, dt: Fixed, out: &mut Vec<TextDraw>) {
        let Some(message) = &mut self.notice else {
            return;
        };
        match message.tick(now, dt) {
            Tick::Over => self.notice = None,
            Tick::Hidden => {}
            Tick::Shown => {
                let (font, size) = self.panel_fonts[0];
                let (width, _) = self.fonts.get(font).measure(&message.text, size);
                let x = LAYOUT_WIDTH / 2 - (width >> 2) * 2;
                let y = self.seat.layout_height() - 2;
                out.push(centred_draw(font, x, y, message.text.clone(), size));
            }
        }
    }

    /// A network race's last minute, view 0 only, two digits (`"00"` with the tens and ones added)
    /// at the width's middle less a digit, on the bottom less 2. *(Split screen's place, not
    /// taken.)*
    pub(super) fn network_end(&self, race: &crate::RaceState, out: &mut Vec<TextDraw>) {
        let Some(left) = race.network_end.filter(|_| self.seat != Seat::SplitSecond) else {
            return;
        };
        let (font, size) = self.panel_fonts[0];
        let (w, _) = self.panel.digit;
        let digits = vec![b'0' + left / 10 % 10, b'0' + left % 10];
        let y = self.seat.layout_height() - 2;
        out.push(centred_draw(font, LAYOUT_WIDTH / 2 - w, y, digits, size));
    }

    /// The blocks of the run: a race's total, lap list and lap record (`0x87`); Time Attack's also
    /// the total record (`0x187`); free practice's the splits, the session's best, the lap and
    /// sector records (`0x2C9`).
    pub(super) fn time_panel(&mut self, state: &HudState, dt: Fixed, out: &mut Vec<TextDraw>) {
        let race = &state.race;
        self.network_end(race, out);
        match race.run {
            Run::Race | Run::TimeAttack => self.total_and_laps(state, dt, out),
            Run::FreePractice => {
                self.splits(race, dt, out);
                self.session_best(race, dt, out);
            }
        }
        // The records are the single view's (blocks 0x40 … 0x200).
        if self.seat.split() {
            return;
        }
        self.lap_record(race, dt, out);
        match race.run {
            Run::Race => {}
            Run::TimeAttack => self.total_record(race, dt, out),
            Run::FreePractice => self.sector_records(race, dt, out),
        }
    }

    /// The total and the lap list (blocks `0x02`, `0x04`), and the gap messages.
    pub(super) fn total_and_laps(&mut self, state: &HudState, dt: Fixed, out: &mut Vec<TextDraw>) {
        let race = &state.race;
        let (font, size) = self.panel_fonts[0];
        let p = &self.panel;
        // The total, view 0 only: in split screen the running time (block 0x02).
        let total = match (self.seat, race.finished) {
            (Seat::SplitSecond, _) => None,
            (Seat::Alone, true) => Some(time::finished(race.lap_start)),
            _ => Some(time::running(race.clock)),
        };
        if let Some(total) = total {
            let (x, y) = p.total;
            out.push(centred_draw(font, x, y, total.into_bytes(), size));
        }

        let mut put = |(x, y): (i32, i32), text: Vec<u8>| out.push(draw(font, x, y, text, size));
        // Split screen lists only the last lap, once finished (block 0x04).
        let listed = !self.seat.split() || race.finished;
        if race.lap >= 1 && listed {
            put(p.laps_heading, latin1(&self.texts.laps));
            let last = usize::from(race.lap.min(race.laps));
            let rows = if self.seat.split() { 1 } else { LAP_ROWS };
            let first = last.saturating_sub(rows - 1).max(1);
            let mut y = p.laps.1;
            for lap in first..=last {
                let shown = if lap == last && !race.finished && race.lap <= race.laps {
                    time::running(race.clock - race.lap_start)
                } else {
                    time::finished(race.lap_times.get(lap - 1).copied().unwrap_or(Fixed::ZERO))
                };
                put((p.laps.0, y), shown.into_bytes());
                y += p.row_step;
            }
        }
        self.gap_messages(race, dt, out);
    }

    /// The lap record (block `0x80`): its label, then its time or its new holder.
    pub(super) fn lap_record(
        &mut self,
        race: &crate::state::RaceState,
        dt: Fixed,
        out: &mut Vec<TextDraw>,
    ) {
        let (font, size) = self.panel_fonts[0];
        let p = &self.panel;
        if let Some(record) = race.lap_record {
            out.push(draw(
                font,
                p.record_label.0,
                p.record_label.1,
                latin1(&self.texts.best_lap),
                size,
            ));
            // A new record's holder blinks there first; the frame it ends shows nothing.
            let (x, y) = p.record;
            let Some(holder) = &mut self.lap_record_holder else {
                out.push(draw(font, x, y, time::finished(record).into_bytes(), size));
                return;
            };
            match holder.tick(race.clock, dt) {
                Tick::Over => self.lap_record_holder = None,
                Tick::Hidden => {}
                Tick::Shown => out.push(draw(font, x, y, holder.text.clone(), size)),
            }
        }
    }

    /// The panel's blocks `0x20` and `0x10`: a requested message starts with the gap at that moment
    /// and blinks 4 s centred at its line. In a race the one to the car behind is signed `-`; Time
    /// Attack's gaps carry their own sign. Without a gap the message does not start.
    pub(super) fn gap_messages(
        &mut self,
        race: &crate::state::RaceState,
        dt: Fixed,
        out: &mut Vec<TextDraw>,
    ) {
        let (font, size) = self.panel_fonts[0];
        let now = race.clock;
        for behind in [false, true] {
            let (slot, gap, y) = if behind {
                (
                    &mut self.gap_behind,
                    race.gap_behind,
                    self.panel.gap_behind_y,
                )
            } else {
                (&mut self.gap_ahead, race.gap_ahead, self.panel.gap_ahead_y)
            };
            if !slot.due {
                continue;
            }
            if slot.message.is_none() && gap.is_none() {
                slot.due = false;
                continue;
            }
            let message = slot.message.get_or_insert_with(|| {
                let mut text = gap.map(|g| gap_text(g, &self.texts)).unwrap_or_default();
                if behind && race.run == Run::Race && !text.is_empty() {
                    text[0] = b'-';
                    // Minutes shown: the hundredths go.
                    if text.get(4) == Some(&b'\'') {
                        text.truncate(GAP_SHOWN);
                    }
                }
                TimedMessage::new(text, now, message::GAP)
            });
            match message.tick(now, dt) {
                Tick::Over => *slot = GapMessage::default(),
                Tick::Hidden => {}
                Tick::Shown => {
                    let (width, _) = self.fonts.get(font).measure(&message.text, size);
                    let x = LAYOUT_WIDTH / 2 - (width >> 2) * 2;
                    out.push(centred_draw(font, x, y, message.text.clone(), size));
                }
            }
        }
    }
}
