// SPDX-License-Identifier: GPL-3.0-or-later
//! The track menu's info lines, below the title: font 2, each centred between x 50 and 235,
//! standing half its height below its line.
//!
//! ```text
//! line 115   Miles: 4.82          both modes
//! line 140   Laps: 3              single race
//! line 165   02'41"30             single race: the best race of the difficulty's table
//! line 190   00'52"84             the best lap: the difficulty's table, Time Attack's .BRT
//! ```
//!
//! The front end asks the game for the chosen track's records (`track_records_wanted`); the game
//! reads them and hands them back (`show_track_records`).

use open_pod_formats::records::Records;
use open_pod_formats::track::TrackDirection;
use open_pod_hud::{TextSize, time};
use open_pod_math::Fixed;
use open_pod_options::{Difficulty, RunKind};

use crate::front_end::FrontEnd;
use crate::menu_id::MenuId;
use crate::results::FONT;
use crate::time_attack::GameMode;
use open_pod_frame::{TextDraw, UNTINTED};

/// The lines' column and rows: the middles of their boxes.
const CENTRE_X: i32 = i32::midpoint(50, 235);
const LENGTH_LINE: i32 = i32::midpoint(105, 125);
const LAPS_LINE: i32 = i32::midpoint(130, 150);
const TOTAL_LINE: i32 = i32::midpoint(155, 175);
const LAP_LINE: i32 = i32::midpoint(180, 200);
/// A label's separator.
const SEPARATOR: &str = ": ";
/// The length keeps two decimals, cut, not rounded: 4.823125 → `4.82`.
const DECIMALS: usize = 2;

/// The lines' texts: `DIC_MNU`'s `INFOS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackInfoTexts {
    /// `KM`: the length's unit, "Miles".
    pub distance: String,
    /// `UNIT`: metres in that unit, 1600.
    pub metres_per_unit: u32,
    /// `LAPS`: "Laps".
    pub laps: String,
}

impl Default for TrackInfoTexts {
    fn default() -> Self {
        Self {
            distance: String::new(),
            metres_per_unit: 1,
            laps: String::new(),
        }
    }
}

/// The records the lines need: the chosen track's table of the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackRecordsRequest {
    /// The track, by file stem.
    pub track: String,
    /// Its direction.
    pub direction: TrackDirection,
    /// A race or Time Attack.
    pub kind: RunKind,
    /// A race's table is its difficulty's.
    pub difficulty: Difficulty,
}

/// The lines' state.
#[derive(Clone, Debug, Default)]
pub(crate) struct TrackInfo {
    pub(crate) texts: TrackInfoTexts,
    /// The records last asked for.
    asked: Option<TrackRecordsRequest>,
    best_total: Option<Fixed>,
    best_lap: Option<Fixed>,
}

/// `%f` of the length in the unit, cut to two decimals.
fn length(metres: u32, per_unit: u32) -> String {
    let text = format!("{:.6}", f64::from(metres) / f64::from(per_unit));
    let point = text.find('.').unwrap_or(text.len());
    text[..(point + 1 + DECIMALS).min(text.len())].to_owned()
}

impl FrontEnd {
    /// The track menu's info texts (`DIC_MNU`'s `INFOS`).
    #[must_use]
    pub fn with_track_texts(mut self, texts: TrackInfoTexts) -> Self {
        self.track_info.texts = texts;
        self
    }

    /// The records the track menu waits for, once per track, direction and run.
    pub fn track_records_wanted(&mut self) -> Option<TrackRecordsRequest> {
        if self.menu_id() != MenuId::Tracks {
            return None;
        }
        let request = TrackRecordsRequest {
            track: self.catalog.tracks[self.track].file.clone(),
            direction: self.direction,
            kind: match self.mode {
                GameMode::SingleRace | GameMode::Championship => RunKind::Race,
                GameMode::TimeAttack(_) => RunKind::TimeAttack,
            },
            difficulty: self.settings.difficulty,
        };
        if self.track_info.asked.as_ref() == Some(&request) {
            return None;
        }
        self.track_info.asked = Some(request.clone());
        self.track_info.best_total = None;
        self.track_info.best_lap = None;
        Some(request)
    }

    /// The asked track's records.
    pub fn show_track_records(&mut self, records: &Records) {
        self.track_info.best_total = records.totals.first().map(|e| e.total);
        self.track_info.best_lap = records.laps.first().map(|e| e.lap);
    }

    /// A race may have changed the records: asked again.
    pub(crate) fn forget_track_records(&mut self) {
        self.track_info.asked = None;
    }

    /// The info lines on the track menu: the length; in a single race the laps and the best
    /// race; the best lap.
    pub(crate) fn track_info_texts(&self, menu: MenuId) -> Vec<TextDraw> {
        if menu != MenuId::Tracks {
            return Vec::new();
        }
        let info = &self.track_info;
        let track = &self.catalog.tracks[self.track];
        let mut lines = vec![(
            format!(
                "{}{SEPARATOR}{}",
                info.texts.distance,
                length(track.length, info.texts.metres_per_unit)
            ),
            LENGTH_LINE,
        )];
        if self.mode == GameMode::SingleRace {
            let laps = format!("{}{SEPARATOR}{}", info.texts.laps, track.laps);
            lines.push((laps, LAPS_LINE));
            lines.extend(info.best_total.map(|t| (time::finished(t), TOTAL_LINE)));
        }
        lines.extend(info.best_lap.map(|t| (time::finished(t), LAP_LINE)));

        let font = self.fonts.get(FONT);
        lines
            .into_iter()
            .map(|(text, line)| {
                let (width, height) = font.measure(text.as_bytes(), TextSize::Full);
                TextDraw {
                    font: FONT,
                    size: TextSize::Full,
                    x: CENTRE_X - width / 2,
                    y: line + height / 2,
                    text,
                    tint: UNTINTED,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_length_is_cut_to_two_decimals() {
        assert_eq!(length(7717, 1600), "4.82");
        assert_eq!(length(7717, 1000), "7.71");
        assert_eq!(length(3000, 1000), "3.00");
    }
}
