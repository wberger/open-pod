// SPDX-License-Identifier: GPL-3.0-or-later
//! The time panel's Time Attack blocks: free practice's splits and session best, the total and
//! sector records, and the names that blink when one falls.

use open_pod_math::Fixed;

use super::{Hud, TextDraw, draw, latin1};
use crate::message::{self, Tick, TimedMessage};
use crate::state::RaceState;
use crate::time;

/// The last lap's splits show this long after the line…
const FLASH_TIME: Fixed = Fixed::from_int(5);
/// …in turns shown and hidden…
const FLASH_SHOWN: Fixed = Fixed::from_raw(0x8000);
const FLASH_HIDDEN: Fixed = Fixed::from_raw(0x4000);
/// …but not in a race's first seconds.
const FLASH_FROM: Fixed = Fixed::from_int(10);
/// Times without minutes lose them: `00'12"34` → `12"34`.
const NO_MINUTES: &[u8] = b"00'";
/// One digit for a lap's number; from 10, two in the label's place.
const ONE_DIGIT: usize = 10;

/// The last lap's splits blinking after the line.
#[derive(Clone, Copy, Debug)]
pub(super) struct SplitsFlash {
    /// A sector of the lap was done: the line starts the blink.
    armed: bool,
    left: Fixed,
    phase: Fixed,
    visible: bool,
}

impl Default for SplitsFlash {
    /// The game's start: armed, and the first blink hidden only 0.25 s.
    fn default() -> Self {
        Self {
            armed: true,
            left: FLASH_TIME,
            phase: FLASH_HIDDEN,
            visible: false,
        }
    }
}

impl SplitsFlash {
    /// After a blink: disarmed, the next one starts hidden 0.5 s.
    fn over() -> Self {
        Self {
            armed: false,
            left: FLASH_TIME,
            phase: FLASH_SHOWN,
            visible: false,
        }
    }

    /// Moves on by a frame; whether the splits show in it.
    fn tick(&mut self, dt: Fixed) -> bool {
        self.left -= dt;
        if self.left < Fixed::ZERO {
            *self = Self::over();
            return false;
        }
        self.phase -= dt;
        if self.phase < Fixed::ZERO {
            self.phase = if self.visible {
                FLASH_HIDDEN
            } else {
                FLASH_SHOWN
            };
            self.visible = !self.visible;
        }
        self.visible
    }
}

/// What a name blinking in a time's place does this frame.
enum Blink {
    /// None blinks: the time shows.
    Absent,
    Hidden,
    Shown(Vec<u8>),
}

fn blink(slot: &mut Option<TimedMessage>, now: Fixed, dt: Fixed) -> Blink {
    let Some(message) = slot else {
        return Blink::Absent;
    };
    match message.tick(now, dt) {
        Tick::Over => {
            *slot = None;
            Blink::Hidden
        }
        Tick::Hidden => Blink::Hidden,
        Tick::Shown => Blink::Shown(message.text.clone()),
    }
}

/// A sector's line, `P<n> ` and its time, minutes dropped when none; whether they were.
fn sector_line(letter: u8, sector: usize, time: Fixed) -> (Vec<u8>, bool) {
    let mut line = vec![letter, b'1' + sector as u8, b' '];
    let time = time::running(time).into_bytes();
    let short = time.starts_with(NO_MINUTES);
    line.extend_from_slice(if short {
        &time[NO_MINUTES.len()..]
    } else {
        &time
    });
    (line, short)
}

/// A lap's heading, ` L<n> ` and its time; from lap 10 `L<nn> `.
fn lap_line(letter: u8, lap: usize, time: Fixed) -> Vec<u8> {
    let mut line = if lap < ONE_DIGIT {
        vec![b' ', letter, b'0' + lap as u8, b' ']
    } else {
        vec![
            letter,
            b'0' + (lap / 10 % 10) as u8,
            b'0' + (lap % 10) as u8,
            b' ',
        ]
    };
    line.extend(time::running(time).into_bytes());
    line
}

fn first_letter(text: &str) -> u8 {
    latin1(text).first().copied().unwrap_or(b' ')
}

impl Hud {
    /// A new best lap of the session: the player's name blinks in its place.
    pub fn show_session_best(&mut self, player: &str, now: Fixed) {
        let text = latin1(player);
        self.session_best_holder = Some(TimedMessage::new(text, now, message::LAP_RECORD));
    }

    /// A total took the track's record: its holder blinks in its place.
    pub fn show_total_record(&mut self, holder: &str, now: Fixed) {
        let text = latin1(holder);
        self.total_record_holder = Some(TimedMessage::new(text, now, message::LAP_RECORD));
    }

    /// The sector just done took its record: its holder blinks in its line.
    pub fn show_sector_record(&mut self, holder: &str, now: Fixed) {
        let text = latin1(holder);
        self.sector_record_holder = Some(TimedMessage::new(text, now, message::LAP_RECORD));
    }

    /// The lap's splits (block `0x08`): ` L<lap> ` with the lap's time, then a `P<n>` line per
    /// sector done and one for the sector running. After the line, the last lap's instead,
    /// blinking.
    pub(super) fn splits(&mut self, race: &RaceState, dt: Fixed, out: &mut Vec<TextDraw>) {
        if race.lap == 0 {
            return;
        }
        let (font, size) = self.panel_fonts[0];
        let panel = self.panel;
        let (w, h) = panel.digit;
        let (x, mut y) = panel.splits;
        let lap_letter = first_letter(&self.texts.lap);
        let part_letter = first_letter(&self.texts.part);
        let number = race.practice_lap.unwrap_or(usize::from(race.lap));

        // Lines and the times they end with: the heading's, the sectors'.
        let (heading, times): (Vec<u8>, Vec<Fixed>) =
            if race.sector == 0 && self.splits_flash.armed && race.clock > FLASH_FROM {
                if !self.splits_flash.tick(dt) {
                    return;
                }
                let last = race.lap_times.last().copied().unwrap_or_default();
                let splits = race.splits.iter().rev().nth(1).cloned().unwrap_or_default();
                (lap_line(lap_letter, number - 1, last), splits)
            } else {
                self.splits_flash.armed = race.sector > 0;
                let done = race.splits.last().map_or(&[][..], |lap| {
                    &lap[..usize::from(race.sector).min(lap.len())]
                });
                let mut times = done.to_vec();
                times.push(race.clock - race.sector_start);
                (
                    lap_line(lap_letter, number, race.clock - race.lap_start),
                    times,
                )
            };

        out.push(draw(font, x, y, heading, size));
        y += h;
        for (sector, &time) in times.iter().enumerate() {
            let (line, short) = sector_line(part_letter, sector, time);
            let at = if short { panel.splits_time_x } else { x + w };
            out.push(draw(font, at, y, line, size));
            y += h - 2;
        }
    }

    /// The session's best lap (block `0x40`): its label, then its time or the player's name.
    pub(super) fn session_best(&mut self, race: &RaceState, dt: Fixed, out: &mut Vec<TextDraw>) {
        let Some(best) = race.session_best else {
            return;
        };
        let (label, at) = (self.panel.session_best_label, self.panel.session_best);
        let text = self.texts.your_best.clone();
        let mut slot = self.session_best_holder.take();
        let blinked = blink(&mut slot, race.clock, dt);
        self.labelled_time(&text, label, at, best, blinked, out);
        self.session_best_holder = slot;
    }

    /// The track's best total (block `0x100`).
    pub(super) fn total_record(&mut self, race: &RaceState, dt: Fixed, out: &mut Vec<TextDraw>) {
        let Some(record) = race.total_record else {
            return;
        };
        let (label, at) = (self.panel.total_record_label, self.panel.total_record);
        let text = self.texts.best_total.clone();
        let mut slot = self.total_record_holder.take();
        let blinked = blink(&mut slot, race.clock, dt);
        self.labelled_time(&text, label, at, record, blinked, out);
        self.total_record_holder = slot;
    }

    /// The sector records (block `0x200`), when the first sector has one: a `P<n>` line per sector
    /// with a record; the one just done may blink its new holder.
    pub(super) fn sector_records(&mut self, race: &RaceState, dt: Fixed, out: &mut Vec<TextDraw>) {
        if race.sector_records.first().copied().flatten().is_none() {
            return;
        }
        let (font, size) = self.panel_fonts[0];
        let p = self.panel;
        let (_, h) = p.digit;
        let (label_x, label_y) = p.sector_records_label;
        out.push(draw(
            font,
            label_x,
            label_y,
            latin1(&self.texts.best_part),
            size,
        ));
        let part_letter = first_letter(&self.texts.part);
        let sectors = race.sector_records.len();
        let just_done = usize::from(race.sector)
            .checked_sub(1)
            .unwrap_or(sectors - 1);
        let (x, mut y) = p.sector_records;
        for (sector, record) in race.sector_records.iter().enumerate() {
            y += h;
            let Some(record) = *record else { continue };
            if sector == just_done && self.sector_record_holder.is_some() {
                if let Blink::Shown(text) = blink(&mut self.sector_record_holder, race.clock, dt) {
                    out.push(draw(font, x, y, text, size));
                }
                continue;
            }
            let (line, _) = sector_line(part_letter, sector, record);
            out.push(draw(font, x, y, line, size));
        }
    }

    /// A label over a finished time, or over a name blinking in the time's place.
    fn labelled_time(
        &self,
        label: &str,
        (label_x, label_y): (i32, i32),
        (x, y): (i32, i32),
        time: Fixed,
        blinked: Blink,
        out: &mut Vec<TextDraw>,
    ) {
        let (font, size) = self.panel_fonts[0];
        out.push(draw(font, label_x, label_y, latin1(label), size));
        match blinked {
            Blink::Absent => out.push(draw(font, x, y, time::finished(time).into_bytes(), size)),
            Blink::Hidden => {}
            Blink::Shown(text) => out.push(draw(font, x, y, text, size)),
        }
    }
}
