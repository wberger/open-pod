// SPDX-License-Identifier: GPL-3.0-or-later
//! The championship's pages on menu 60 and the track menus' names.
//!
//! ```text
//!                       RACE RESULTS                          line 70
//!                     TRACK : Beltane                         + h
//!  Rank     Name          Time        Best       Points       + 2h, centred on 56 140 306 436 550
//!   1)    Viper         02'31"40    00'49"80       8          + h + 10, a row per h
//!   …
//!  LAP RECORD :                     00'49"80                  2h below the rows, from x 50
//!  Penalty time :                   03'31"40                  a racer did not finish
//! ```
//!
//! The standings page has rank, name, points on 306 and the total on 436.
//!
//! The team pages list the teams in their order, each racer a row:
//!
//! ```text
//!  Rank   Team        PR      Time       Best      Points       centred on 56 140 238 316 446 550
//!   1)   Viper         1    02'31"40   00'49"80    8            the team's rank on its first row
//!        Bakar         4    02'40"10   00'50"20    5  13        the last row: the team's sum
//! ```

use open_pod_hud::{HudFonts, time};
use open_pod_math::Fixed;

use crate::attack_results::rank;
use crate::championship::{Championship, Ranking, Score, penalty_time};
use crate::results::{Band, Finish, Page, RaceResults, ResultTexts, TITLE_LINE, Writer, fill};
use open_pod_frame::{TextDraw, UNTINTED};

/// The columns' middles.
const RANK: i32 = 56;
const NAME_TITLE: i32 = 140;
const TIME: i32 = 306;
const BEST: i32 = 436;
const POINTS: i32 = 550;
/// The team pages' columns: the racer's rank, the time, the best lap.
const PILOT_RANK: i32 = 238;
const TEAM_TIME: i32 = 316;
const TEAM_BEST: i32 = 446;
/// A team's rows end this far above the next team's.
const TEAM_GAP: i32 = 5;
/// The names start here.
const NAME: i32 = 88;
/// The footer's labels start here.
const FOOTER: i32 = 50;
/// The rows begin this far below the titles' line plus a line.
const ROWS_GAP: i32 = 10;
/// The rows at most.
const MOST_ROWS: usize = 8;
/// The track menus' list of the tracks done: from (30, 100), 20 apart; the next one's name at (320,
/// 80).
const DONE_AT: (i32, i32) = (30, 100);
const DONE_STEP: i32 = 20;
const NEXT_AT: (i32, i32) = (320, 80);

/// The titles over the columns: each centred on its column.
fn titles(w: &mut Writer, columns: &[(&str, i32)], y: i32) {
    for &(text, x) in columns {
        w.centred_at(text, x, y);
    }
}

/// A racer's row band: from the rank column's left to the page's right.
fn player_band(w: &mut Writer, right: i32, y: i32) {
    let left = RANK - w.digit.0;
    w.tinted(left, y, right - left, Band::Player);
}

/// A time centred on a column, on its band if it has one.
fn banded(w: &mut Writer, text: &str, x: i32, y: i32, band: Option<Band>) {
    if let Some(band) = band {
        let width = w.width(text);
        w.tinted(x - width / 2, y, width, band);
    }
    w.centred_at(text, x, y);
}

/// Page 1: the race's finishing order, each racer's time, best lap and points (points ranking); the
/// lap record; the penalty time when a racer did not finish.
pub(crate) fn this_race(
    fonts: &HudFonts,
    texts: &ResultTexts,
    track: &str,
    results: &RaceResults,
    scores: &[Score],
    ranking: Ranking,
) -> Page {
    let mut w = Writer::new(fonts);
    let (cw, h) = w.digit;
    let mut y = TITLE_LINE;
    w.centred(&texts.race_results, y);
    y += h;
    w.centred(&fill(&texts.track, track), y);
    y += 2 * h;
    let c = &texts.columns;
    let mut columns = vec![
        (c.rank.as_str(), RANK),
        (&c.name, NAME_TITLE),
        (&c.time, TIME),
        (&c.best, BEST),
    ];
    // The band reaches past the points, or without them past the best lap.
    let band_right = match ranking {
        Ranking::Points => {
            columns.push((&c.points, POINTS));
            2 * cw + POINTS
        }
        Ranking::Time => 4 * cw + BEST,
    };
    titles(&mut w, &columns, y);
    y += h + ROWS_GAP;

    let totals: Vec<Fixed> = results.records.iter().map(|r| r.1).collect();
    let laps: Vec<Fixed> = results.lap_record.into_iter().collect();
    let race_best = results.best_lap.as_ref().map(|b| b.time);
    let penalty = penalty_time(&results.rows);
    let mut penalised = false;
    for (k, row) in results.rows.iter().take(MOST_ROWS).enumerate() {
        if row.player {
            player_band(&mut w, band_right, y);
        }
        w.centred_at(&format!("{})", k + 1), RANK, y);
        w.at(&row.name, NAME, y);
        let total = match row.finish {
            Finish::Finished(total) => total,
            Finish::Running => {
                penalised = true;
                penalty
            }
        };
        let record = (rank(total, &totals) == Some(1)).then_some(Band::Record);
        banded(&mut w, &time::finished(total), TIME, y, record);
        if let Some(best) = row.best_lap {
            let band = if rank(best, &laps) == Some(1) {
                Some(Band::Record)
            } else {
                (race_best == Some(best)).then_some(Band::RaceBest)
            };
            banded(&mut w, &time::finished(best), BEST, y, band);
        }
        if ranking == Ranking::Points {
            let points = scores.get(k).map_or(0, |s| s.points);
            w.centred_at(&points.to_string(), POINTS, y);
        }
        y += h;
    }

    y += 2 * h;
    w.at(&texts.lap_record, FOOTER, y);
    let record = results.lap_record.unwrap_or_default();
    w.centred_at(&time::finished(record), BEST, y);
    if penalised {
        y += h;
        w.at(&texts.penalty, FOOTER, y);
        w.centred_at(&time::finished(penalty), BEST, y);
    }
    w.page
}

/// Page 2: the standings after the races done, points (points ranking) and total time; this
/// machine's humans' rows banded.
pub(crate) fn overall(fonts: &HudFonts, texts: &ResultTexts, championship: &Championship) -> Page {
    let mut w = Writer::new(fonts);
    let (cw, h) = w.digit;
    let mut y = TITLE_LINE;
    w.centred(&texts.overall, y);
    y += h;
    let races = championship.done + 1;
    let after = &texts.ranking_after[usize::from(races > 1)];
    w.centred(&fill(after, &races.to_string()), y);
    y += 2 * h;
    let c = &texts.columns;
    let points = championship.ranking == Ranking::Points;
    let mut columns = vec![(c.rank.as_str(), RANK), (&c.name, NAME_TITLE)];
    if points {
        columns.push((&c.points, TIME));
    }
    columns.push((&c.time, BEST));
    titles(&mut w, &columns, y);
    y += h + ROWS_GAP;

    for (k, &racer) in championship.overall.iter().take(MOST_ROWS).enumerate() {
        let standing = &championship.standings[racer];
        if championship.mine.contains(&racer) {
            player_band(&mut w, 4 * cw + BEST, y);
        }
        w.centred_at(&format!("{})", k + 1), RANK, y);
        w.at(&standing.name, NAME, y);
        w.centred_at(&time::finished(standing.time), BEST, y);
        if points {
            w.centred_at(&standing.points.to_string(), TIME, y);
        }
        y += h;
    }
    w.page
}

/// What a team page shows of a racer: this race's or the championship's.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TeamPage {
    ThisRace,
    Overall,
}

/// The team pages' titles and column titles; the band's right end.
fn team_head(
    w: &mut Writer,
    texts: &ResultTexts,
    lines: [&str; 2],
    page: TeamPage,
    ranking: Ranking,
) -> i32 {
    let (cw, h) = w.digit;
    let mut y = TITLE_LINE;
    for line in lines {
        w.centred(line, y);
        y += h;
    }
    let c = &texts.columns;
    let mut columns = vec![
        (c.rank.as_str(), RANK),
        (&c.team, NAME_TITLE),
        (&c.pilot_rank, PILOT_RANK),
        (&c.time, TEAM_TIME),
    ];
    if page == TeamPage::ThisRace {
        columns.push((&c.best, TEAM_BEST));
    }
    // The band reaches past the points' sum, or past the best lap.
    let right = match ranking {
        Ranking::Points => {
            columns.push((&c.points, POINTS));
            3 * cw + 515
        }
        Ranking::Time => 4 * cw + TEAM_BEST,
    };
    titles(w, &columns, y + h);
    right
}

/// A team page's rows from `y`: per team its rank, then a row per racer; `row` draws a
/// racer's rank, time and best lap and gives its points. Returns the line below.
fn team_rows(
    w: &mut Writer,
    championship: &Championship,
    teams: &[crate::teams::Team],
    right: i32,
    mut y: i32,
    mut row: impl FnMut(&mut Writer, usize, i32) -> i32,
) -> i32 {
    let h = w.digit.1;
    for (k, team) in teams.iter().enumerate() {
        w.centred_at(&format!("{})", k + 1), RANK, y);
        let mut sum = 0;
        for (m, &racer) in team.racers.iter().enumerate() {
            if championship.mine.contains(&racer) {
                w.tinted(NAME, y, right - NAME, Band::Player);
            }
            if let Some(standing) = championship.standings.get(racer) {
                w.at(&standing.name, NAME, y);
            }
            let points = row(w, racer, y);
            sum += points;
            if championship.ranking == Ranking::Points {
                // "%3d    ", the last "%3d %3d" with the team's sum.
                let text = if m + 1 < team.racers.len() {
                    format!("{points:3}    ")
                } else {
                    format!("{points:3} {sum:3}")
                };
                w.centred_at(&text, POINTS, y);
            }
            y += h;
        }
        y += TEAM_GAP;
    }
    y
}

/// Page 3: this race's teams; each racer's race rank, time, best lap and points; the lap record,
/// the penalty time when a racer did not finish.
pub(crate) fn teams_this_race(
    fonts: &HudFonts,
    texts: &ResultTexts,
    track: &str,
    results: &RaceResults,
    championship: &Championship,
) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    let track = fill(&texts.track, track);
    let right = team_head(
        &mut w,
        texts,
        [&texts.teams_race, &track],
        TeamPage::ThisRace,
        championship.ranking,
    );
    let totals: Vec<Fixed> = results.records.iter().map(|r| r.1).collect();
    let laps: Vec<Fixed> = results.lap_record.into_iter().collect();
    let race_best = results.best_lap.as_ref().map(|b| b.time);
    let penalty = penalty_time(&results.rows);
    let mut penalised = false;
    let y = TITLE_LINE + 4 * h + ROWS_GAP;
    let mut y = team_rows(
        &mut w,
        championship,
        &championship.race_teams,
        right,
        y,
        |w, racer, y| {
            let Some(place) = results.rows.iter().position(|row| row.racer == racer) else {
                return 0;
            };
            let row = &results.rows[place];
            w.centred_at(&(place + 1).to_string(), PILOT_RANK, y);
            let total = match row.finish {
                Finish::Finished(total) => total,
                Finish::Running => {
                    penalised = true;
                    penalty
                }
            };
            let record = (rank(total, &totals) == Some(1)).then_some(Band::Record);
            banded(w, &time::finished(total), TEAM_TIME, y, record);
            if let Some(best) = row.best_lap {
                let band = if rank(best, &laps) == Some(1) {
                    Some(Band::Record)
                } else {
                    (race_best == Some(best)).then_some(Band::RaceBest)
                };
                banded(w, &time::finished(best), TEAM_BEST, y, band);
            }
            (championship.scores.iter())
                .find(|score| score.racer == racer)
                .map_or(0, |score| score.points)
        },
    );

    y += h;
    w.at(&texts.lap_record, FOOTER, y);
    let record = results.lap_record.unwrap_or_default();
    w.centred_at(&time::finished(record), TEAM_BEST, y);
    if penalised {
        y += h;
        w.at(&texts.penalty, FOOTER, y);
        w.centred_at(&time::finished(penalty), TEAM_BEST, y);
    }
    w.page
}

/// Page 4: the championship's teams; each racer's standing, total time and points.
pub(crate) fn teams_overall(
    fonts: &HudFonts,
    texts: &ResultTexts,
    championship: &Championship,
) -> Page {
    let mut w = Writer::new(fonts);
    let h = w.digit.1;
    let races = championship.done + 1;
    let after = fill(
        &texts.ranking_after[usize::from(races > 1)],
        &races.to_string(),
    );
    let right = team_head(
        &mut w,
        texts,
        [&texts.teams_overall, &after],
        TeamPage::Overall,
        championship.ranking,
    );
    let y = TITLE_LINE + 4 * h + ROWS_GAP;
    team_rows(
        &mut w,
        championship,
        &championship.overall_teams,
        right,
        y,
        |w, racer, y| {
            if let Some(place) = championship.overall.iter().position(|&r| r == racer) {
                w.centred_at(&(place + 1).to_string(), PILOT_RANK, y);
            }
            let standing = &championship.standings[racer];
            w.centred_at(&time::finished(standing.time), TEAM_TIME, y);
            standing.points
        },
    );
    w.page
}

/// The track menus' names: the tracks raced, then the next one's.
pub(crate) fn track_names(names: &[String], next: &str) -> Vec<TextDraw> {
    let mut w = Vec::new();
    let draw = |text: &str, x: i32, y: i32| TextDraw {
        font: crate::results::FONT,
        size: open_pod_hud::TextSize::Full,
        x,
        y,
        text: text.to_owned(),
        tint: UNTINTED,
    };
    for (k, name) in names.iter().enumerate() {
        w.push(draw(name, DONE_AT.0, DONE_AT.1 + DONE_STEP * k as i32));
    }
    w.push(draw(next, NEXT_AT.0, NEXT_AT.1));
    w
}
