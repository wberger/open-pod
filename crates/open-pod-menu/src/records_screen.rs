// SPDX-License-Identifier: GPL-3.0-or-later
//! The records screen, menu 35 "Ecran des Records": six tracks a page, three records each, from the
//! main menu or Time Attack's.
//!
//! ```text
//! from the main menu (248)    best race (the difficulty's table) │ best Time Attack total │ best lap
//! from Time Attack (247)      best lap                           │ second                 │ third
//! ```
//!
//! The front end asks the game for a page's records (`records_wanted`); the game reads the files
//! and hands them back (`show_records`).

use open_pod_formats::track::TrackDirection;
use open_pod_hud::{TextSize, time};
use open_pod_math::Fixed;
use open_pod_physics::Difficulty;

use crate::front_end::FrontEnd;
use crate::handlers::Flow;
use crate::results::FONT;
use open_pod_frame::TextDraw;

/// The menu.
pub(crate) const RECORDS_SCREEN: i32 = 35;

const INIT_ECRAN_RECORDS: u16 = 242;
const QUIT_ECRAN_RECORDS: u16 = 243;
const MENU_RECORDS_NEXT: u16 = 244;
const ACCES_AU_RECORDS_TA: u16 = 247;
const ACCES_AU_RECORDS_MAIN: u16 = 248;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 5] = [
    INIT_ECRAN_RECORDS,
    QUIT_ECRAN_RECORDS,
    MENU_RECORDS_NEXT,
    ACCES_AU_RECORDS_TA,
    ACCES_AU_RECORDS_MAIN,
];

/// Tracks a page.
pub const TRACKS_PER_PAGE: usize = 6;
/// Records a track.
pub const COLUMNS: usize = 3;

/// The page's places: rows `0x34` apart, the track's name from x `0x2D`, each record's holder and
/// time right-aligned at `0x10D` plus its column's offset, 7 pixels a character.
const ROW_STEP: i32 = 0x34;
const TRACK_X: i32 = 0x2D;
const TRACK_Y: i32 = 0x73;
const HOLDER_Y: i32 = 0x6A;
const TIME_Y: i32 = 0x7C;
const RIGHT_EDGE: i32 = 0x10D;
const COLUMN_OFFSETS: [i32; COLUMNS] = [0, 0x94, 0x11A];
const CHARACTER_WIDTH: i32 = 7;

/// Where the screen was opened from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordsOrigin {
    /// The main menu: a race's best, Time Attack's best total and lap.
    #[default]
    Main,
    /// Time Attack's menu: the three best laps.
    TimeAttack,
}

/// What a page of the screen needs from the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordsRequest {
    /// Which records.
    pub origin: RecordsOrigin,
    /// The races' table: the difficulty's (`.BRE`, `.BRM`, `.BRH`).
    pub difficulty: Difficulty,
    /// The page's tracks, by file stem, each in its direction.
    pub tracks: Vec<(String, TrackDirection)>,
}

/// A record: who and the time; a time of 0 is not shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordCell {
    /// The holder.
    pub name: String,
    /// The time.
    pub time: Fixed,
}

/// A track's row: its three records.
pub type RecordRow = [RecordCell; COLUMNS];

/// The screen's state.
#[derive(Clone, Debug, Default)]
pub(crate) struct RecordsScreen {
    origin: RecordsOrigin,
    /// The page, from 0.
    page: usize,
    rows: Vec<RecordRow>,
    wanted: Option<RecordsRequest>,
}

impl FrontEnd {
    /// The page whose records the screen waits for, once.
    pub fn records_wanted(&mut self) -> Option<RecordsRequest> {
        self.records.wanted.take()
    }

    /// The asked page's records, a row per track.
    pub fn show_records(&mut self, rows: Vec<RecordRow>) {
        self.records.rows = rows;
    }

    pub(crate) fn run_records_screen(&mut self, function: u16) -> Option<Flow> {
        match function {
            // The flag the screen reads; the button opens menu 35.
            ACCES_AU_RECORDS_TA => self.records.origin = RecordsOrigin::TimeAttack,
            ACCES_AU_RECORDS_MAIN => self.records.origin = RecordsOrigin::Main,
            // The first page.
            INIT_ECRAN_RECORDS => {
                self.records.page = 0;
                self.ask_records();
                return Some(Flow::Continue);
            }
            // Back where it was opened from.
            QUIT_ECRAN_RECORDS => {
                self.back();
                return Some(Flow::Handled);
            }
            // The next page, after the last the first.
            MENU_RECORDS_NEXT => {
                let next = self.records.page + 1;
                let more = next * TRACKS_PER_PAGE < self.listed_tracks();
                self.records.page = if more { next } else { 0 };
                self.ask_records();
                return Some(Flow::Handled);
            }
            _ => return None,
        }
        Some(Flow::Continue)
    }

    /// The listed tracks: each as built, then, with the difficulty's mirrored tracks open, each
    /// mirrored.
    pub(crate) fn listed_tracks(&self) -> usize {
        let count = self.catalog.tracks.len();
        if self.mirrors_unlocked() {
            count * 2
        } else {
            count
        }
    }

    /// A listed track: below the count as built, from it mirrored.
    fn listed(&self, index: usize) -> (usize, TrackDirection) {
        let count = self.catalog.tracks.len();
        if index < count {
            (index, TrackDirection::Forward)
        } else {
            (index - count, TrackDirection::Mirrored)
        }
    }

    /// The page's tracks: from `page · 6`, six at most.
    fn ask_records(&mut self) {
        let first = self.records.page * TRACKS_PER_PAGE;
        let last = (first + TRACKS_PER_PAGE).min(self.listed_tracks());
        let tracks = (first..last)
            .map(|index| {
                let (track, direction) = self.listed(index);
                (self.catalog.tracks[track].file.clone(), direction)
            })
            .collect();
        self.records.rows.clear();
        self.records.wanted = Some(RecordsRequest {
            origin: self.records.origin,
            difficulty: self.settings.difficulty,
            tracks,
        });
    }

    /// The page's texts on menu 35: each track's name, then per record its holder and, when it has
    /// one, its time.
    pub(crate) fn records_texts(&self, menu: i32) -> Vec<TextDraw> {
        let mut texts = Vec::new();
        if menu != RECORDS_SCREEN {
            return texts;
        }
        let first = self.records.page * TRACKS_PER_PAGE;
        let draw = |text: String, x: i32, y: i32| TextDraw {
            font: FONT,
            size: TextSize::Full,
            x,
            y,
            text,
        };
        for (slot, row) in self.records.rows.iter().enumerate() {
            let offset = ROW_STEP * slot as i32;
            // The level name; mirrored, reversed.
            let (track, direction) = self.listed(first + slot);
            let name = &self.catalog.tracks[track].name;
            let name = match direction {
                TrackDirection::Forward => name.clone(),
                TrackDirection::Mirrored => name.chars().rev().collect(),
            };
            texts.push(draw(name, TRACK_X, TRACK_Y + offset));
            for (cell, column) in row.iter().zip(COLUMN_OFFSETS) {
                let right = RIGHT_EDGE + column;
                let at = |text: &str| right - CHARACTER_WIDTH * text.len() as i32;
                texts.push(draw(cell.name.clone(), at(&cell.name), HOLDER_Y + offset));
                if cell.time > Fixed::ZERO {
                    let time = time::finished(cell.time);
                    texts.push(draw(time.clone(), at(&time), TIME_Y + offset));
                }
            }
        }
        texts
    }
}
