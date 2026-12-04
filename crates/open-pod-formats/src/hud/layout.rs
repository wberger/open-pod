// SPDX-License-Identifier: GPL-3.0-or-later
//! `HABI.BIN`: the HUD layout ("habillage").
//!
//! The file is text: NUL-separated lines, every byte combined with 0x80 by XOR, read up to `0x6400`
//! bytes. Each record has five lines; the list ends with `Fin Habillage`.
//!
//! ```text
//! 0 1 1 typo025 0 -1 4 1 60 -5      id class anchor font param visible mode players x y
//! 0xA014 0x1A014                    game modes the element is off in
//! ! ! ! ! ! !                       glyph string, one token per language
//! /l 3 5 /p typo023 …               class parameters
//! /0 F4 /1 PgUp                     key bindings per player
//! ```

use crate::{FormatError, Result};

/// The game reads this many bytes of the file.
const FILE_SIZE: usize = 0x6400;
/// Every byte is combined with this by XOR.
const XOR: u8 = 0x80;
const END: &str = "Fin Habillage";
const LINES_PER_RECORD: usize = 5;
/// Fields of a record's first line.
const HEADER_FIELDS: usize = 10;
/// The font name of an element without one.
const NO_FONT: &str = "nulle";
/// Element ids are below this.
pub const ELEMENT_COUNT: usize = 31;

/// What an element shows (the names are the game's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementClass {
    /// `decors`: a fixed glyph string, such as a dial.
    Decor,
    /// `rapport`: the gear.
    Gear,
    /// `compteur_tours`: the rev counter.
    Revs,
    /// `vitesse`: the speed.
    Speed,
    /// `radar`: the other cars around.
    Radar,
    /// `dommages`: the damage diagram.
    Damage,
    /// `classement`: the ranking list.
    Ranking,
    /// `temps_total`: the total time (no shipped element).
    TotalTime,
    /// `temps_tour`: the lap time (no shipped element).
    LapTime,
    /// `position`: rank / racers.
    Position,
    /// `num_tour`: the lap counter.
    LapCounter,
    /// `chronos`: switches the time panel.
    Chronos,
    /// `version`: the version string.
    Version,
    /// `circuit`: the track map.
    Map,
    /// `rasters_t`: frame time text (debug).
    FrameTimeText,
    /// `rasters_g`: frame time graph (debug).
    FrameTimeGraph,
    /// `rasters`: drives the two above (debug).
    FrameTime,
}

impl ElementClass {
    const ALL: [Self; 17] = [
        Self::Decor,
        Self::Gear,
        Self::Revs,
        Self::Speed,
        Self::Radar,
        Self::Damage,
        Self::Ranking,
        Self::TotalTime,
        Self::LapTime,
        Self::Position,
        Self::LapCounter,
        Self::Chronos,
        Self::Version,
        Self::Map,
        Self::FrameTimeText,
        Self::FrameTimeGraph,
        Self::FrameTime,
    ];

    /// The class of a number, as the file gives it.
    #[must_use]
    pub fn from_number(number: i32) -> Option<Self> {
        usize::try_from(number)
            .ok()
            .and_then(|n| Self::ALL.get(n))
            .copied()
    }
}

/// One record of the file: an element in one display mode and player count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutRecord {
    /// The element, `0..ELEMENT_COUNT`.
    pub id: usize,
    /// What it shows.
    pub class: ElementClass,
    /// The element its position is relative to; its own id for an absolute one.
    pub anchor: usize,
    /// Its font, if it has one.
    pub font: Option<String>,
    /// Passed to the text blitter: 0 full size, 1 half size.
    pub param: i32,
    /// Shown at the start: −1 shown, 0 hidden.
    pub visible: i32,
    /// The display mode it is for; −1 any.
    pub video_mode: i32,
    /// 1 or 2: per player for that count; 0 or −2: one copy for the screen.
    pub players: i32,
    /// Position in pixels.
    pub x: i32,
    /// Position in pixels; text stands on it.
    pub y: i32,
    /// Game-mode words the element is off in.
    pub off_in_modes: Vec<u32>,
    /// The glyph string line: one token per language.
    pub glyphs: String,
    /// Class parameters, such as `/l 3 5 /p typo023`.
    pub parameters: String,
    /// Key bindings, such as `/0 F4 /1 PgUp`.
    pub keys: String,
}

impl LayoutRecord {
    /// The glyph string of a language: its space-separated token, or empty.
    #[must_use]
    pub fn glyphs_for(&self, language: usize) -> &str {
        self.glyphs
            .split(' ')
            .filter(|token| !token.is_empty())
            .nth(language)
            .unwrap_or_default()
    }
}

/// All records of `HABI.BIN`, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The records.
    pub records: Vec<LayoutRecord>,
}

impl Layout {
    /// Parses the file.
    pub fn parse(file: &[u8]) -> Result<Self> {
        let text: Vec<u8> = file.iter().take(FILE_SIZE).map(|b| b ^ XOR).collect();
        // Latin-1: the glyph strings use the upper half.
        let lines: Vec<String> = text
            .split(|&b| b == 0)
            .map(open_pod_pbdf::c_string)
            .collect();

        let mut records = Vec::new();
        let mut at = 0;
        while let Some(first) = lines.get(at) {
            if first.starts_with(END) {
                return Ok(Self { records });
            }
            let line = |k: usize| lines.get(at + k).cloned().unwrap_or_default();
            records.push(parse_record(first, &line(1), line(2), line(3), line(4))?);
            at += LINES_PER_RECORD;
        }
        Err(FormatError::invalid("HUD layout", "no end line"))
    }
}

fn parse_record(
    header: &str,
    modes: &str,
    glyphs: String,
    parameters: String,
    keys: String,
) -> Result<LayoutRecord> {
    let fields: Vec<&str> = header.split_whitespace().collect();
    if fields.len() != HEADER_FIELDS {
        return Err(FormatError::invalid("HUD record", header));
    }
    let number = |k: usize| -> Result<i32> {
        fields[k]
            .parse()
            .map_err(|_| FormatError::invalid("HUD record field", fields[k]))
    };
    let id = element_id(number(0)?)?;
    let class = ElementClass::from_number(number(1)?)
        .ok_or_else(|| FormatError::invalid("HUD element class", fields[1]))?;
    let off_in_modes = modes
        .split_whitespace()
        .map(|word| {
            u32::from_str_radix(word.trim_start_matches("0x").trim_start_matches("0X"), 16)
                .map_err(|_| FormatError::invalid("HUD game mode", word))
        })
        .collect::<Result<_>>()?;

    Ok(LayoutRecord {
        id,
        class,
        anchor: element_id(number(2)?)?,
        font: (fields[3] != NO_FONT).then(|| fields[3].to_owned()),
        param: number(4)?,
        visible: number(5)?,
        video_mode: number(6)?,
        players: number(7)?,
        x: number(8)?,
        y: number(9)?,
        off_in_modes,
        glyphs,
        parameters,
        keys,
    })
}

fn element_id(number: i32) -> Result<usize> {
    usize::try_from(number)
        .ok()
        .filter(|&id| id < ELEMENT_COUNT)
        .ok_or_else(|| FormatError::invalid("HUD element id", number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(lines: &[&str]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for line in lines {
            bytes.extend(line.chars().map(|c| u8::try_from(u32::from(c)).unwrap()));
            bytes.push(0);
        }
        bytes.iter().map(|b| b ^ XOR).collect()
    }

    #[test]
    fn reads_records_up_to_the_end_line() {
        let file = encode(&[
            "1 0 1 typo024 0 -1 4 1 0 479",
            "0xA014 0x2214",
            "! ! « ¬ ± ¦",
            "",
            "/0 F4",
            "2 2 3 nulle 0 -1 4 1 0 0",
            "",
            "",
            "/l 3 5 /p typo023",
            "/0 F3",
            "Fin Habillage",
        ]);
        let layout = Layout::parse(&file).unwrap();

        assert_eq!(layout.records.len(), 2);
        let dial = &layout.records[0];
        assert_eq!(dial.class, ElementClass::Decor);
        assert_eq!(dial.font.as_deref(), Some("typo024"));
        assert_eq!(
            (dial.video_mode, dial.players, dial.x, dial.y),
            (4, 1, 0, 479)
        );
        assert_eq!(dial.off_in_modes, [0xA014, 0x2214]);
        assert_eq!(dial.glyphs_for(2), "«");
        assert_eq!(dial.keys, "/0 F4");

        let revs = &layout.records[1];
        assert_eq!(
            (revs.class, revs.anchor, revs.font.as_ref()),
            (ElementClass::Revs, 3, None)
        );
        assert_eq!(revs.parameters, "/l 3 5 /p typo023");
        assert_eq!(revs.glyphs_for(0), "");
    }

    #[test]
    fn rejects_a_short_header_and_a_missing_end() {
        assert!(Layout::parse(&encode(&["1 0 1", "", "", "", ""])).is_err());
        assert!(Layout::parse(&encode(&["1 0 1 typo024 0 -1 4 1 0 479", "", "", "", ""])).is_err());
    }
}
