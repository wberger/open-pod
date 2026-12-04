// SPDX-License-Identifier: GPL-3.0-or-later
//! Time Attack's results pages, drawn over menus 7 and 3 (three laps) and 6 (free practice) by the
//! frame callback:
//!
//! ```text
//! page 0    three laps: the splits, laps and total
//!           free: the session's best splits and sectors, its best lap
//! page 10   the track's records: best lap, best sectors, their sum, best total
//! page 100  three laps: all-time best totals; free: best laps
//! ```
//!
//! A time that ranks in the track's records gets its rank `(n)` at half size, and a red band for a
//! record, a green one for the race's best.

use open_pod_formats::records::Records;
use open_pod_hud::{Anchor, FontId, HudFonts, TextSize, time};
use open_pod_math::Fixed;

use crate::results::{AttackResult, Band, MEASURE, Page, ResultTexts, TITLE_LINE, Writer, fill};
use open_pod_frame::TextDraw;

/// Page 0's title lines and their column.
const THREE_LAPS_TITLE: i32 = 0x4A;
const FREE_TITLE: i32 = 0x4C;
const TITLE_COLUMN: i32 = 0xE1;
/// The rows: sectors from 198, 40 apart; the lap times at 353; the total at 487, 410.
const FIRST_ROW: i32 = 0xC6;
const ROW_STEP: i32 = 0x28;
const LAP_ROW: i32 = 0x161;
const TOTAL_COLUMN: i32 = 0x1E7;
const TOTAL_LINE: i32 = 0x1B3;
const TOTAL_RAISE: i32 = 0x19;
/// The laps' columns, their times centred 60 to the right.
const LAP_COLUMNS: [i32; 3] = [0x96, 0x118, 0x19F];
const COLUMN_SHIFT: i32 = 0x3C;
/// Free practice: the best lap's splits, the best sectors, their laps; the best lap.
const FREE_SPLITS: i32 = 0x9C;
const FREE_SECTORS: i32 = 0x127;
const FREE_LAPS: i32 = 0x18B;
const FREE_BEST_COLUMN: i32 = 0x9C + 0x37;
const FREE_BEST_LINE: i32 = 0x163;
/// A lap number shows below 100.
const MOST_LAP_SHOWN: usize = 100;
/// The records page's columns: left from 50, centred 120 in; right from 300.
const RECORDS_LEFT: i32 = 0x32;
const RECORDS_RIGHT: i32 = RECORDS_LEFT + 0xFA;
const RECORDS_CENTRE: i32 = 0x78;
/// The sum of the best sectors stands 5 lower.
const VIRTUAL_GAP: i32 = 5;
/// Free practice keeps `00'12` of `00'12"34` when it has minutes.
const MINUTES_AND_SECONDS: usize = 5;
const NO_MINUTES: &str = "00";
const MINUTES: usize = 3;

/// A finished time with no minutes blanked: `00'15"00` → `   15"00`.
fn blanked(time: Fixed) -> String {
    let text = time::finished(time);
    if text.starts_with(NO_MINUTES) {
        format!("{}{}", " ".repeat(MINUTES), &text[MINUTES..])
    } else {
        text
    }
}

/// A finished time with no minutes dropped: `00'15"00` → `15"00`.
fn short(time: Fixed) -> String {
    let text = time::finished(time);
    if text.starts_with(NO_MINUTES) {
        text[MINUTES..].to_owned()
    } else {
        text
    }
}

/// A time's rank in a table, fastest first: from the end back past the slower entries; ranked only
/// if the entry there has exactly that time.
pub(crate) fn rank(time: Fixed, table: &[Fixed]) -> Option<usize> {
    let k = table.iter().rposition(|&entry| time >= entry)? + 1;
    (table[k - 1] == time).then_some(k)
}

/// The first of the fastest: the race's best, which the game marks by its slot.
fn best_index(times: impl Iterator<Item = Fixed>) -> Option<usize> {
    let mut best: Option<(usize, Fixed)> = None;
    for (k, time) in times.enumerate() {
        if best.is_none_or(|(_, b)| time < b) {
            best = Some((k, time));
        }
    }
    best.map(|(k, _)| k)
}

fn sector_times(records: &Records, sector: usize) -> Vec<Fixed> {
    records
        .sectors
        .get(sector)
        .map(|table| table.iter().map(|e| e.time).collect())
        .unwrap_or_default()
}

fn lap_times(records: &Records) -> Vec<Fixed> {
    records.laps.iter().map(|e| e.lap).collect()
}

fn totals(records: &Records) -> Vec<Fixed> {
    records.totals.iter().map(|e| e.total).collect()
}

fn sectors(result: &AttackResult) -> usize {
    result.splits.iter().map(Vec::len).max().unwrap_or(0)
}

/// Whether a time gets the race-best band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    RaceBest,
    Plain,
}

/// `lap`'s mark: the race best if it is `best`.
fn mark(best: Option<usize>, lap: usize) -> Mark {
    if best == Some(lap) {
        Mark::RaceBest
    } else {
        Mark::Plain
    }
}

impl Writer {
    /// A time centred on a column, its band, its rank half size below.
    fn ranked(&mut self, text: &str, (x, y): (i32, i32), rank: Option<usize>, mark: Mark) {
        let width = self.width(text);
        match (rank, mark) {
            (Some(1), _) => self.tinted(x - width / 2, y, width, Band::Record),
            (_, Mark::RaceBest) => self.tinted(x - width / 2, y, width, Band::RaceBest),
            _ => {}
        }
        self.centred_at(text, x, y);
        if let Some(rank) = rank {
            self.rank_below(rank, x, y);
        }
    }

    /// `(n)` centred half size, half a line lower.
    fn rank_below(&mut self, rank: usize, x: i32, y: i32) {
        let text = format!("({rank})");
        let (w, h) = self.digit;
        let x = x - text.len() as i32 * w / 4;
        self.sized(&text, x, y + h / 2, TextSize::Half);
    }

    /// A time from a column's left, a red band when a record, its rank half size after it.
    fn ranked_left(&mut self, text: &str, (x, y): (i32, i32), rank: Option<usize>) {
        let width = self.width(text);
        if rank == Some(1) {
            self.tinted(x, y, width, Band::Record);
        }
        self.at(text, x, y);
        if let Some(rank) = rank {
            self.sized(&format!("({rank})"), x + width, y, TextSize::Half);
        }
    }

    /// A label centred on a column over a blue band.
    fn label(&mut self, text: &str, x: i32, y: i32) {
        let width = self.width(text);
        self.tinted(x - width / 2, y, width, Band::Player);
        self.centred_at(text, x, y);
    }
}

/// Page 0 of three laps: the splits of each lap by sector, the lap times, the total.
pub(crate) fn three_laps(fonts: &HudFonts, track: &str, player: &str, run: &AttackResult) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    w.centred_at(track, TITLE_COLUMN, THREE_LAPS_TITLE);
    w.centred_at(player, TITLE_COLUMN, THREE_LAPS_TITLE + h);

    let laps = run.splits.len().min(LAP_COLUMNS.len());
    for sector in 0..sectors(run) {
        let y = FIRST_ROW + ROW_STEP * sector as i32;
        let table = sector_times(&run.records, sector);
        let splits = || {
            run.splits[..laps]
                .iter()
                .map(move |lap| lap.get(sector).copied().unwrap_or_default())
        };
        let best = best_index(splits());
        for (lap, split) in splits().enumerate() {
            let x = LAP_COLUMNS[lap] + COLUMN_SHIFT;
            w.ranked(
                &blanked(split),
                (x, y),
                rank(split, &table),
                mark(best, lap),
            );
        }
    }

    let table = lap_times(&run.records);
    let best = best_index(run.lap_times.iter().copied());
    for (lap, &time) in run.lap_times.iter().take(LAP_COLUMNS.len()).enumerate() {
        let x = LAP_COLUMNS[lap] + COLUMN_SHIFT;
        let text = time::finished(time);
        w.ranked(&text, (x, LAP_ROW), rank(time, &table), mark(best, lap));
    }

    // The total: its band and time raised, its rank below the line.
    let text = time::finished(run.total);
    let total_rank = rank(run.total, &totals(&run.records));
    let y = TOTAL_LINE - TOTAL_RAISE;
    if total_rank == Some(1) {
        let width = w.width(&text);
        w.tinted(TOTAL_COLUMN - width / 2, y, width, Band::Record);
    }
    w.centred_at(&text, TOTAL_COLUMN, y);
    if let Some(total_rank) = total_rank {
        w.rank_below(total_rank, TOTAL_COLUMN, TOTAL_LINE);
    }
    w.page
}

/// The ghost page's columns: the player's and the ghost's times centred, the difference centred and
/// the second one from the left, in the second font; its rows: the chosen lap and its sectors, the
/// other two laps, the total.
const PLAYER_COLUMN: i32 = 0x11E;
const GHOST_COLUMN: i32 = 0x192;
const DIFFERENCE_COLUMN: i32 = 0x208;
const SECOND_DIFFERENCE_COLUMN: i32 = 0x20A;
const DIFFERENCE_FONT: FontId = FontId(1);
const PLAYER_LINE: i32 = 0x38;
const LAP_ROWS: [i32; 3] = [0x5C, 0x11C, 0x144];
/// The chosen lap's sectors: from `0x58`, `0x26` apart.
const SECTOR_ROWS: i32 = 0x58;
const SECTOR_STEP: i32 = 0x26;
const TOTAL_ROW: i32 = 0x16A;
/// The differences' lines against their row's: the lap's and its second, a sector's and its
/// second, the total's.
const LAP_DIFFERENCE_RISE: (i32, i32) = (8, -4);
const SECTOR_DIFFERENCE_RISE: (i32, i32) = (0xC, 0);
const TOTAL_DIFFERENCE_RISE: i32 = 4;

/// The `LAP n` digits of the ghost page, pictures 3–5 of its screen, drawn over the background's in
/// the lap rows, the chosen lap's first. Places matched on the background.
pub(crate) const LAP_DIGITS: [i32; 3] = [3, 4, 5];
pub(crate) const LAP_DIGIT_PLACES: [(i32, i32); 3] = [(188, 73), (189, 271), (189, 308)];

/// The laps of the ghost page's rows, the chosen one first: 2 gives 2, 3, 1.
#[must_use]
pub(crate) fn lap_order(chosen: usize) -> [usize; 3] {
    let first = chosen.clamp(1, LAP_ROWS.len()) - 1;
    std::array::from_fn(|k| (first + k) % LAP_ROWS.len() + 1)
}

/// A difference as the ghost page words it: with minutes `mm"ss`, else `ss'cc`; no sign when it
/// reads `00'00`.
fn difference(gap: Fixed) -> String {
    const SIGN: usize = 0;
    const MARK: usize = 4;
    const WITH_MINUTES: usize = 7;
    let mut text = time::gap(gap).into_bytes();
    if text[MARK] == b'\'' {
        text.truncate(WITH_MINUTES);
        text[MARK] = b'"';
    } else {
        text[MARK] = b'\'';
    }
    if &text[2..4] == b"00" && &text[5..7] == b"00" {
        text[SIGN] = b' ';
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// A sector's time: without `00'` when under a minute.
fn sector_text(time: Fixed) -> String {
    let full = time::finished(time);
    if full.starts_with(NO_MINUTES) {
        full[MINUTES..].to_owned()
    } else {
        full
    }
}

impl Writer {
    /// A difference in the second font, centred on `x` or from it.
    fn difference(&mut self, fonts: &HudFonts, gap: Fixed, (x, y): (i32, i32), anchor: Anchor) {
        let text = difference(gap);
        let digit = fonts
            .get(DIFFERENCE_FONT)
            .measure(MEASURE.as_bytes(), TextSize::Full)
            .0;
        let x = match anchor {
            Anchor::Centre => x - ((text.len() as i32 * digit) as u32 >> 1) as i32,
            Anchor::Left | Anchor::Right => x,
        };
        self.page.texts.push(TextDraw {
            font: DIFFERENCE_FONT,
            size: TextSize::Full,
            x,
            y,
            text,
        });
    }
}

/// Page 0 of a ghost run: the laps from the chosen one, each beside the first ghost's and the
/// difference; the chosen lap's sectors; the totals. The ghost's column shows when one was raced.
/// The second difference shows the second ghost's sector time at the row's end, as the game reads
/// the racer after the first ghost; without one it reads `  00'00`.
pub(crate) fn ghost(fonts: &HudFonts, player: &str, run: &AttackResult, chosen: usize) -> Page {
    let mut w = Writer::new(fonts);
    w.centred_at(player, PLAYER_COLUMN, PLAYER_LINE);
    let laps = lap_times(&run.records);
    let best = best_index(run.lap_times.iter().copied());
    let ghost = run.ghosts.first();
    let second = run.ghosts.get(1);
    let second_split = |lap: usize, sector: usize| {
        second
            .and_then(|g| g.splits.get(lap - 1)?.get(sector).copied())
            .unwrap_or_default()
    };
    let sectors = sectors(run);

    let order = lap_order(chosen);
    for (&lap, &y) in order.iter().zip(&LAP_ROWS) {
        let mine = run.lap_times.get(lap - 1).copied().unwrap_or_default();
        w.ranked(
            &time::finished(mine),
            (PLAYER_COLUMN, y),
            rank(mine, &laps),
            mark(best, lap - 1),
        );
        let Some(ghost) = ghost else { continue };
        let theirs = ghost.lap_times.get(lap - 1).copied().unwrap_or_default();
        w.ranked(
            &time::finished(theirs),
            (GHOST_COLUMN, y),
            rank(theirs, &laps),
            Mark::Plain,
        );
        let (rise, second_rise) = LAP_DIFFERENCE_RISE;
        let at = (DIFFERENCE_COLUMN, y - rise);
        w.difference(fonts, mine - theirs, at, Anchor::Centre);
        if lap != 1 {
            let at = (SECOND_DIFFERENCE_COLUMN, y - second_rise);
            w.difference(
                fonts,
                second_split(lap, sectors.saturating_sub(1)),
                at,
                Anchor::Left,
            );
        }
    }

    let lap = order[0];
    for sector in 0..sectors {
        let y = SECTOR_ROWS + SECTOR_STEP * (sector as i32 + 1);
        let table = sector_times(&run.records, sector);
        let split = |times: &[Vec<Fixed>]| {
            times
                .get(lap - 1)
                .and_then(|l| l.get(sector).copied())
                .unwrap_or_default()
        };
        let mine = split(&run.splits);
        w.ranked(
            &sector_text(mine),
            (PLAYER_COLUMN, y),
            rank(mine, &table),
            Mark::Plain,
        );
        let Some(ghost) = ghost else { continue };
        let theirs = split(&ghost.splits);
        w.ranked(
            &sector_text(theirs),
            (GHOST_COLUMN, y),
            rank(theirs, &table),
            Mark::Plain,
        );
        let (rise, second_rise) = SECTOR_DIFFERENCE_RISE;
        let at = (DIFFERENCE_COLUMN, y - rise);
        w.difference(fonts, mine - theirs, at, Anchor::Centre);
        if lap != 1 || sector != 0 {
            let at = (SECOND_DIFFERENCE_COLUMN, y - second_rise);
            w.difference(fonts, second_split(lap, sector), at, Anchor::Left);
        }
    }

    let total_rank = rank(run.total, &totals(&run.records));
    w.ranked(
        &time::finished(run.total),
        (PLAYER_COLUMN, TOTAL_ROW),
        total_rank,
        Mark::Plain,
    );
    if let Some(ghost) = ghost {
        let theirs = ghost
            .lap_times
            .iter()
            .take(LAP_ROWS.len())
            .fold(Fixed::ZERO, |a, &b| a + b);
        w.centred_at(&time::finished(theirs), GHOST_COLUMN, TOTAL_ROW);
        let at = (DIFFERENCE_COLUMN, TOTAL_ROW - TOTAL_DIFFERENCE_RISE);
        w.difference(fonts, run.total - theirs, at, Anchor::Centre);
    }
    w.page
}

/// Page 0 of free practice: per sector, the best lap's split, the best time of the session and the
/// lap it came in; then the best lap.
pub(crate) fn free(fonts: &HudFonts, track: &str, player: &str, run: &AttackResult) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    w.centred_at(track, TITLE_COLUMN, FREE_TITLE);
    w.centred_at(player, TITLE_COLUMN, FREE_TITLE + h);

    let best_lap = best_index(run.lap_times.iter().copied());
    for sector in 0..sectors(run) {
        let y = FIRST_ROW + ROW_STEP * sector as i32;
        let table = sector_times(&run.records, sector);
        if let Some(split) = best_lap.and_then(|lap| run.splits.get(lap)?.get(sector).copied()) {
            w.ranked_left(&short(split), (FREE_SPLITS, y), rank(split, &table));
        }
        // The session's best of the sector and its lap (progress +0x5C, +0x6C).
        let run_through: Vec<(usize, Fixed)> = run
            .splits
            .iter()
            .enumerate()
            .filter_map(|(lap, splits)| Some((lap, *splits.get(sector)?)))
            .collect();
        let Some((lap, time)) =
            best_index(run_through.iter().map(|&(_, t)| t)).map(|k| run_through[k])
        else {
            continue;
        };
        let mut text = short(time);
        if !time::finished(time).starts_with(NO_MINUTES) {
            text.truncate(MINUTES_AND_SECONDS);
        }
        w.ranked_left(&text, (FREE_SECTORS, y), rank(time, &table));
        if lap + 1 < MOST_LAP_SHOWN {
            w.at(&format!("L{}", lap + 1), FREE_LAPS, y);
        }
    }

    if let Some(lap) = best_lap {
        let time = run.lap_times[lap];
        let text = time::finished(time);
        let lap_rank = rank(time, &lap_times(&run.records));
        let y = FREE_BEST_LINE;
        if lap_rank == Some(1) {
            let width = w.width(&text);
            w.tinted(FREE_BEST_COLUMN - width / 2, y, width, Band::Record);
        }
        w.centred_at(&text, FREE_BEST_COLUMN, y);
        if let Some(lap_rank) = lap_rank {
            w.rank_below(lap_rank, FREE_BEST_COLUMN, y);
        }
    }
    w.page
}

/// Page 10, the track's records: left the lap record and its sectors, right each sector's record
/// and their sum; three laps also the best total.
pub(crate) fn records(
    fonts: &HudFonts,
    texts: &ResultTexts,
    track: &str,
    run: &AttackResult,
) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    let left = RECORDS_LEFT + RECORDS_CENTRE;
    let right = RECORDS_RIGHT + RECORDS_CENTRE;
    w.centred(&texts.hall_of_fame, TITLE_LINE);
    w.centred(&fill(&texts.track, track), TITLE_LINE + h);
    let top = TITLE_LINE + 3 * h;
    let sectors = sectors(run);

    w.label(&texts.best_lap, left, top);
    if let Some(record) = run.records.laps.first() {
        let line = format!("{} {}", time::finished(record.lap), record.name);
        w.centred_at(&line, left, top + h);
        // Its sectors from the line's left.
        let x = left - w.width(&line) / 2;
        for (sector, &part) in record.sectors.iter().take(sectors).enumerate() {
            let y = top + (3 + sector as i32) * h;
            let line = format!("P{} {}", sector + 1, short(part));
            w.at(&line, x, y);
            if let Some(rank) = rank(part, &sector_times(&run.records, sector)) {
                let after = x + w.width(&line);
                w.sized(&format!("({rank})"), after, y, TextSize::Half);
            }
        }
    }

    w.label(&texts.best_sectors, right, top + h);
    let mut sum = Fixed::ZERO;
    for sector in 0..sectors {
        let Some(best) = run.records.sectors.get(sector).and_then(|t| t.first()) else {
            continue;
        };
        let y = top + (3 + sector as i32) * h;
        let line = format!("P{} {} {}", sector + 1, short(best.time), best.name);
        w.at(&line, RECORDS_RIGHT, y);
        w.sized("(1)", RECORDS_RIGHT + w.width(&line), y, TextSize::Half);
        sum += best.time;
    }
    let bottom = top + (sectors as i32 + 5) * h;
    w.label(&texts.virtual_lap[0], right, bottom);
    w.label(&texts.virtual_lap[1], right, bottom + h);
    w.centred_at(&time::finished(sum), right, bottom + 2 * h + VIRTUAL_GAP);

    if run.kind == open_pod_physics::RunKind::TimeAttack {
        w.label(&texts.best_total, left, bottom);
        if let Some(best) = run.records.totals.first() {
            let line = format!("{} {}", time::finished(best.total), best.name);
            w.centred_at(&line, left, bottom + h);
        }
    }
    w.page
}

/// Page 100 of free practice, the track's all-time best laps.
pub(crate) fn best_laps(
    fonts: &HudFonts,
    texts: &ResultTexts,
    track: &str,
    run: &AttackResult,
) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    w.centred(&texts.all_time_laps, TITLE_LINE);
    w.centred(&fill(&texts.track, track), TITLE_LINE + h);
    let mut y = TITLE_LINE + 3 * h;
    for (k, entry) in run.records.laps.iter().enumerate() {
        let line = format!(
            "{:2})  {}  {}",
            k + 1,
            time::finished(entry.lap),
            entry.name
        );
        w.at(&line, RECORDS_LEFT, y);
        y += h;
    }
    w.page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_start_from_the_chosen_lap() {
        assert_eq!(lap_order(1), [1, 2, 3]);
        assert_eq!(lap_order(2), [2, 3, 1]);
        assert_eq!(lap_order(3), [3, 1, 2]);
    }

    /// `ss'cc` under a minute, `mm"ss` above, unsigned at zero.
    #[test]
    fn differences_are_worded_as_the_page_does() {
        let s = |t: f64| Fixed::from_raw((t * 65536.0).round() as i32);
        assert_eq!(difference(s(1.5)), "+ 01'50");
        assert_eq!(difference(s(-3.0)), "- 03'00");
        assert_eq!(difference(s(65.25)), "+ 01\"05");
        assert_eq!(difference(Fixed::ZERO), "  00'00");
    }

    #[test]
    fn ranks_count_from_the_last_equal_entry() {
        let s = Fixed::from_int;
        let table = [s(10), s(12), s(12), s(15)];
        assert_eq!(rank(s(12), &table), Some(3));
        assert_eq!(rank(s(10), &table), Some(1));
        assert_eq!(rank(s(11), &table), None);
        assert_eq!(rank(s(9), &table), None);
        assert_eq!(rank(s(20), &table), None);
    }

    #[test]
    fn times_lose_or_blank_their_empty_minutes() {
        let s = Fixed::from_int;
        assert_eq!(blanked(s(15)), "   15\"00");
        assert_eq!(short(s(15)), "15\"00");
        assert_eq!(short(s(75)), "01'15\"00");
    }
}
