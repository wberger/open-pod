// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading `HABI.BIN`'s records for a player: which record each element takes, its place, its
//! keys, and its class parameters by tag.

use std::collections::HashMap;

use open_pod_formats::hud::{ELEMENT_COUNT, Layout, LayoutRecord};

use super::{VIDEO_MODE, latin1};
use crate::fonts::{FontId, HudFonts, TextSize};

/// The layout's parameter tags (`/p`, `/t`, …), by what they hold.
pub(super) mod tag {
    /// Fonts.
    pub(in crate::hud) const FONTS: &str = "p";
    /// Text sizes.
    pub(in crate::hud) const SIZES: &str = "t";
    /// Strings, or glyphs as words.
    pub(in crate::hud) const STRINGS: &str = "s";
    /// Offsets.
    pub(in crate::hud) const OFFSETS: &str = "c";
    /// Numbers: counts, limits, a scale.
    pub(in crate::hud) const NUMBERS: &str = "l";
    /// A clip.
    pub(in crate::hud) const CLIP: &str = "cl";
    /// A centre.
    pub(in crate::hud) const CENTRE: &str = "cv";
    /// The car outline's fonts, glyphs and sizes.
    pub(in crate::hud) const OUTLINE_FONTS: &str = "pv";
    pub(in crate::hud) const OUTLINE_GLYPHS: &str = "sv";
    pub(in crate::hud) const OUTLINE_SIZES: &str = "tv";
    /// The damage marks' fonts, sizes, places and glyphs.
    pub(in crate::hud) const MARK_FONTS: &str = "pd";
    pub(in crate::hud) const MARK_SIZES: &str = "td";
    pub(in crate::hud) const MARK_PLACES: &str = "cd";
    pub(in crate::hud) const MARK_GLYPHS: &str = "sd";
}

/// An element's class parameters: `/l 3 5 /p typo023 typo021` by tag.
#[derive(Clone, Debug, Default)]
pub(super) struct Parameters(HashMap<String, Vec<String>>);

impl Parameters {
    pub(super) fn parse(text: &str) -> Self {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        let mut tag = None;
        for word in text.split_whitespace() {
            if let Some(name) = word.strip_prefix('/') {
                tag = Some(name.to_owned());
                map.entry(name.to_owned()).or_default();
            } else if let Some(tag) = &tag {
                map.entry(tag.clone()).or_default().push(word.to_owned());
            }
        }
        Self(map)
    }

    pub(super) fn words(&self, tag: &str) -> &[String] {
        self.0.get(tag).map_or(&[], Vec::as_slice)
    }

    pub(super) fn numbers(&self, tag: &str) -> Vec<i32> {
        self.words(tag)
            .iter()
            .filter_map(|w| w.parse().ok())
            .collect()
    }

    pub(super) fn points(&self, tag: &str) -> Vec<(i32, i32)> {
        self.numbers(tag)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| (x, y))
            .collect()
    }

    pub(super) fn fonts(&self, tag: &str, fonts: &HudFonts) -> Vec<FontId> {
        self.words(tag)
            .iter()
            .filter_map(|name| fonts.find(name))
            .collect()
    }

    /// The quoted strings of a tag, such as `/sd " -- == **"`, quotes taken off.
    pub(super) fn quoted(&self, tag: &str) -> Vec<Vec<u8>> {
        let joined = self.words(tag).join(" ");
        joined.split('"').skip(1).step_by(2).map(latin1).collect()
    }

    pub(super) fn sizes(&self, tag: &str) -> Vec<TextSize> {
        self.numbers(tag)
            .into_iter()
            .map(TextSize::from_param)
            .collect()
    }
}

/// The record of each element for one player at 640×480: a record for the mode replaces one for any
/// mode.
pub(super) fn select(layout: &Layout, players: i32) -> Vec<Option<&LayoutRecord>> {
    let mut chosen: Vec<Option<&LayoutRecord>> = vec![None; ELEMENT_COUNT];
    for record in &layout.records {
        let mode = record.video_mode == VIDEO_MODE || record.video_mode < 0;
        let players = record.players.abs() == players || record.players == 0;
        if !(mode && players) {
            continue;
        }
        let replaceable = chosen[record.id].is_none_or(|loaded| loaded.video_mode < 0);
        if replaceable {
            chosen[record.id] = Some(record);
        }
    }
    chosen
}

/// An element's place: its own plus its anchor's, recursively.
pub(super) fn position(records: &[Option<&LayoutRecord>], id: usize, depth: usize) -> (i32, i32) {
    let Some(record) = records.get(id).copied().flatten() else {
        return (0, 0);
    };
    if record.anchor == id || depth > ELEMENT_COUNT {
        return (record.x, record.y);
    }
    let (ax, ay) = position(records, record.anchor, depth + 1);
    (ax + record.x, ay + record.y)
}

/// The keys of a group in `/0 F4 /1 PgUp`: `0` player 1's, `1` player 2's.
pub(super) fn player_keys(keys: &str, group: &str) -> Vec<String> {
    let mut words = keys.split_whitespace();
    let mut out = Vec::new();
    let mut ours = false;
    for word in words.by_ref() {
        if let Some(player) = word.strip_prefix('/') {
            ours = player == group;
        } else if ours {
            out.push(word.to_owned());
        }
    }
    out
}
