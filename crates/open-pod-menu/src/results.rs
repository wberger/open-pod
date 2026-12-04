// SPDX-License-Identifier: GPL-3.0-or-later
//! The single race's results screen, menu 4: page 1 ranks the race, OK turns to page 2, the track's
//! all-time best totals, OK again leaves for the main menu (`FC_SINGLERACE_OK`).
//!
//! ```text
//!                     RANKING                    line 70
//!                TRACK : Beltane                 + h
//!
//!  1) Viper                         02'31"40     + 3h, a row per h
//!  2) Player 1                    + 01"25        the player's row tinted
//!  …
//!
//!  BEST LAP : Viper                 00'49"80     3h below the rows
//!  YOUR BEST :                      00'50"12
//! ```
//!
//! Everything is font 2. Texts are measured as their length times the width of a `0`.

use open_pod_formats::records::Records;
use open_pod_hud::{FontId, HudFonts, TextSize, time};
use open_pod_math::Fixed;
use open_pod_physics::RunKind;

use open_pod_frame::{Span, TextDraw, Tint};

pub(crate) const FONT: FontId = FontId(2);
/// The character the pages measure by.
pub(crate) const MEASURE: &str = "0";
pub(crate) const SCREEN_MIDDLE: i32 = 320;
pub(crate) const TITLE_LINE: i32 = 0x46;
const LEFT: i32 = 0x32;
const RIGHT: i32 = 0x230;
/// The rows of page 1 at most.
const MOST_ROWS: usize = 8;
/// A band's frame: the palette's white.
const BAND_FRAME: [u8; 3] = [0xFC, 0xFC, 0xFC];

/// A band's colour: `(pixel & keep) | add`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Band {
    /// The player's row and the labels: blue.
    Player,
    /// A track record: red.
    Record,
    /// The race's best: green.
    RaceBest,
}

impl Band {
    fn keep_add(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Player => ([0x22, 0x22, 0xFF], [0, 0, 0x66]),
            Self::Record => ([0xFF, 0x22, 0x22], [0xAA, 0, 0]),
            Self::RaceBest => ([0xEE, 0xFF, 0xEE], [0, 0x77, 0]),
        }
    }
}

/// How a racer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// Crossed the line: the race total.
    Finished(Fixed),
    /// Still driving when the race ended: no time.
    Running,
}

/// A racer of the result, in rank order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultRow {
    /// The racer's slot: 0 the player, then the computer drivers.
    pub racer: usize,
    /// The name.
    pub name: String,
    /// The player's row: tinted.
    pub player: bool,
    /// How the race ended for this racer.
    pub finish: Finish,
    /// The racer's best lap, if it did one.
    pub best_lap: Option<Fixed>,
}

/// The race's best lap and who drove it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BestLap {
    /// The driver.
    pub name: String,
    /// The lap time.
    pub time: Fixed,
    /// Player 1 drove it.
    pub player: bool,
}

/// Split screen's player 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecondResult {
    /// The name.
    pub name: String,
    /// The best lap, if any.
    pub best_lap: Option<Fixed>,
}

/// A race's result, as the game keeps it for the screens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RaceResults {
    /// The racers, by rank.
    pub rows: Vec<ResultRow>,
    /// The race's best lap.
    pub best_lap: Option<BestLap>,
    /// Player 1's best lap, shown when the race's best was someone else's.
    pub player_best: Option<Fixed>,
    /// Split screen: player 2.
    pub second: Option<SecondResult>,
    /// The track's best totals with this race's finishers entered.
    pub records: Vec<(String, Fixed)>,
    /// The track's lap record, this race's laps entered.
    pub lap_record: Option<Fixed>,
    /// The player's name, to find the player's records.
    pub player: String,
    /// Laps of the race.
    pub laps: u8,
    /// A Time Attack run's own result, for its pages.
    pub attack: Option<AttackResult>,
}

/// A Time Attack run: the player's times and the track's records with them entered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackResult {
    /// Three laps or free practice.
    pub kind: RunKind,
    /// Each lap's time, lap 1 first.
    pub lap_times: Vec<Fixed>,
    /// Each lap's sector times.
    pub splits: Vec<Vec<Fixed>>,
    /// The total: the finish time, or, not finished, 0.
    pub total: Fixed,
    /// The track's records.
    pub records: Records,
    /// The ghosts raced, in racer order, their times as their files keep them.
    pub ghosts: Vec<GhostTimes>,
}

/// A ghost's lap and sector times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GhostTimes {
    /// Each lap's time.
    pub lap_times: Vec<Fixed>,
    /// Each lap's sector times.
    pub splits: Vec<Vec<Fixed>>,
}

/// Texts of the pages: `DIC_MNU`'s `ENDRACE` section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResultTexts {
    /// `CLASST`: "RANKING".
    pub ranking: String,
    /// `TRACK`: "TRACK : %s".
    pub track: String,
    /// `BESTLAP`: "BEST LAP".
    pub best_lap: String,
    /// `YOURBST`: "YOUR BEST :".
    pub your_best: String,
    /// `PBESTLP`: "%s's BEST LAP :", split screen's.
    pub players_best: String,
    /// `RBESTXL`: "- ALL TIME BEST %ld LAPS -".
    pub all_time: String,
    /// `RBESTL`: free practice's all-time best laps.
    pub all_time_laps: String,
    /// `TA_HOF`: the records page's title.
    pub hall_of_fame: String,
    /// `BESTINT`: the best sectors' label.
    pub best_sectors: String,
    /// `VIRT1`, `VIRT2`: the sum of the best sectors' label, two lines.
    pub virtual_lap: [String; 2],
    /// `BEST3L`: the best total's label.
    pub best_total: String,
    /// `PILORAN`: a championship race's results.
    pub race_results: String,
    /// `PILOGEN`: the championship's standings.
    pub overall: String,
    /// `RANKX1`, `RANKX2`: "Ranking after %ld track(s)".
    pub ranking_after: [String; 2],
    /// `TEAMRAN`: the teams' race page's title.
    pub teams_race: String,
    /// `TEAMGEN`: the teams' standings page's title.
    pub teams_overall: String,
    /// The columns: `RANK`, `NAME`, `TIME`, `BEST`, `POINTS`, `TEAM`, `PILRANK`.
    pub columns: Columns,
    /// `RECLAP`: the lap record's label.
    pub lap_record: String,
    /// `PENALTY`: the time of a racer who did not finish.
    pub penalty: String,
}

/// The standings' column titles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    /// `RANK`.
    pub rank: String,
    /// `NAME`.
    pub name: String,
    /// `TIME`.
    pub time: String,
    /// `BEST`.
    pub best: String,
    /// `POINTS`.
    pub points: String,
    /// `TEAM`.
    pub team: String,
    /// `PILRANK`: a racer's own rank on the team pages.
    pub pilot_rank: String,
}

/// What a page draws.
#[derive(Default)]
pub(crate) struct Page {
    pub(crate) texts: Vec<TextDraw>,
    pub(crate) tints: Vec<Tint>,
    pub(crate) spans: Vec<Span>,
}

/// Places texts as the pages do: by character count.
pub(crate) struct Writer {
    /// A `0`'s width and height.
    pub(crate) digit: (i32, i32),
    pub(crate) page: Page,
}

impl Writer {
    pub(crate) fn new(fonts: &HudFonts) -> Self {
        let digit = fonts.get(FONT).measure(MEASURE.as_bytes(), TextSize::Full);
        Self {
            digit,
            page: Page::default(),
        }
    }

    pub(crate) fn width(&self, text: &str) -> i32 {
        text.len() as i32 * self.digit.0
    }

    pub(crate) fn at(&mut self, text: &str, x: i32, y: i32) {
        self.sized(text, x, y, TextSize::Full);
    }

    pub(crate) fn sized(&mut self, text: &str, x: i32, y: i32, size: TextSize) {
        self.page.texts.push(TextDraw {
            font: FONT,
            size,
            x,
            y,
            text: text.to_owned(),
        });
    }

    pub(crate) fn centred(&mut self, text: &str, y: i32) {
        self.centred_at(text, SCREEN_MIDDLE, y);
    }

    /// Centred on a column.
    pub(crate) fn centred_at(&mut self, text: &str, x: i32, y: i32) {
        let x = x - ((self.width(text) as u32) >> 1) as i32;
        self.at(text, x, y);
    }

    fn right(&mut self, text: &str, y: i32) {
        let x = RIGHT - self.width(text);
        self.at(text, x, y);
    }

    /// The tinted, framed band behind a row standing on `y`.
    fn band(&mut self, x: i32, y: i32, width: i32) {
        self.tinted(x, y, width, Band::Player);
    }

    /// A band of a colour.
    pub(crate) fn tinted(&mut self, x: i32, y: i32, width: i32, band: Band) {
        let h = self.digit.1;
        let (left, top, w, rows) = (x - 2, y - h - 2, width + 2, h + 1);
        let (keep, add) = band.keep_add();
        self.page.tints.push(Tint {
            left,
            top,
            width: w,
            height: rows,
            keep,
            add,
        });
        crate::focus::outline(left, top, w, rows, BAND_FRAME, &mut self.page.spans);
    }
}

/// `printf` of a dictionary text with one argument.
pub(crate) fn fill(format: &str, value: &str) -> String {
    format.replacen("%s", value, 1).replacen("%ld", value, 1)
}

/// Page 1, the race.
pub(crate) fn ranking(
    fonts: &HudFonts,
    texts: &ResultTexts,
    track: &str,
    results: &RaceResults,
) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    let mut y = TITLE_LINE;
    w.centred(&texts.ranking, y);
    y += h;
    w.centred(&fill(&texts.track, track), y);
    y += 2 * h;

    let leader = results.rows.first().map(|row| row.finish);
    for (rank, row) in results.rows.iter().take(MOST_ROWS).enumerate() {
        if row.player {
            w.band(LEFT, y, RIGHT - LEFT);
        }
        w.at(&format!("{}) {}", rank + 1, row.name), LEFT, y);
        if let Finish::Finished(total) = row.finish {
            let time = match leader {
                Some(Finish::Finished(first)) if rank > 0 => time::gap(total - first),
                _ => time::finished(total),
            };
            w.right(&time, y);
        }
        y += h;
    }

    y += 3 * h;
    if let Some(best) = &results.best_lap {
        w.at(&format!("{} : {}", texts.best_lap, best.name), LEFT, y);
        w.right(&time::finished(best.time), y);
    }
    y += h;
    // Split screen names each player's best; player 2's always shows, a line lower.
    let player_holds = results.best_lap.as_ref().is_some_and(|best| best.player);
    if !player_holds && let Some(best) = results.player_best {
        let label = match results.second {
            Some(_) => fill(&texts.players_best, &results.player),
            None => texts.your_best.clone(),
        };
        w.at(&label, LEFT, y);
        w.right(&time::finished(best), y);
    }
    y += h;
    if let Some(SecondResult {
        name,
        best_lap: Some(best),
    }) = &results.second
    {
        w.at(&fill(&texts.players_best, name), LEFT, y);
        w.right(&time::finished(*best), y);
    }
    w.page
}

/// Page 2, the track's best totals: `"%2u)  %s  %s"`, two spaces apart.
pub(crate) fn records(
    fonts: &HudFonts,
    texts: &ResultTexts,
    track: &str,
    results: &RaceResults,
) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    let mut y = TITLE_LINE;
    w.centred(&fill(&texts.all_time, &results.laps.to_string()), y);
    y += h;
    w.centred(&fill(&texts.track, track), y);
    y += 2 * h;

    let player_total = results.rows.iter().find_map(|row| match row.finish {
        Finish::Finished(total) if row.player => Some(total),
        _ => None,
    });
    for (rank, (name, total)) in results.records.iter().enumerate() {
        let line = format!("{:2})  {}  {name}", rank + 1, time::finished(*total));
        if player_total == Some(*total) && *name == results.player {
            let width = w.width(&line);
            w.band(LEFT, y, width);
        }
        w.at(&line, LEFT, y);
        y += h;
    }
    w.page
}
