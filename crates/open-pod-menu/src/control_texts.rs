// SPDX-License-Identifier: GPL-3.0-or-later
//! The controls screen's names in the game's language: the original's (`DIC_MNU`'s `KIBOARD` key
//! names and directions, `CONTRLS` / `NOTCHOS` for unbound) and the port's word for a pad.
//! ```text
//!  key      ─▶ KIBOARD's name, else its own: Haut, Echappe, A, F5
//!  pad's    ─▶ pad word, number from the second, control, way: Manette 2 RS Gauche
//!  unbound  ─▶ NON CHOISI
//! ```

use open_pod_formats::dictionary::Dictionary;
use open_pod_input::{Key, PadControl, Source, Way};

/// The keyboard section and the controls' section.
const KEYBOARD: &str = "KIBOARD";
const CONTROLS: &str = "CONTRLS";
const NOT_CHOSEN: &str = "NOTCHOS";

/// Keys `KIBOARD` names, by their `Key` name: the arrows, which also name the ways.
const UP: &str = "Up";
const DOWN: &str = "Down";
const LEFT: &str = "Left";
const RIGHT: &str = "Right";
/// The other keys `KIBOARD` names: (the key's own name, its entry). Shift and Control are
/// left out: the original names one of each, the port tells left from right.
const NAMED_KEYS: [(&str, &str); 13] = [
    ("Enter", "Enter"),
    ("Escape", "Escape"),
    ("Space", "Space"),
    ("Tab", "Tab"),
    ("Backspace", "BckSpc"),
    ("Delete", "Delete"),
    ("Insert", "Insert"),
    ("Home", "Home"),
    ("End", "End"),
    ("Page up", "PageUp"),
    ("Page down", "PgDown"),
    ("Keypad +", "Add"),
    ("Keypad -", "Sub"),
];

/// English, without a dictionary.
const PAD: &str = "Pad";
const UNBOUND: &str = "--";

/// The screen's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlTexts {
    /// Keys named in the language.
    keys: Vec<(Key, String)>,
    /// Up, down, left, right.
    ways: [String; 4],
    unbound: String,
    pad: String,
}

impl Default for ControlTexts {
    /// English: the keys' own names.
    fn default() -> Self {
        Self {
            keys: Vec::new(),
            ways: [Way::Up, Way::Down, Way::Left, Way::Right].map(|way| way.name().to_owned()),
            unbound: UNBOUND.to_owned(),
            pad: PAD.to_owned(),
        }
    }
}

impl ControlTexts {
    /// The original's words from `DIC_MNU`, with the port's word for a pad.
    #[must_use]
    pub fn from_dictionary(dictionary: &Dictionary, pad: &str) -> Self {
        let text = |entry: &str| dictionary.text(KEYBOARD, entry).to_owned();
        let keys = [UP, DOWN, LEFT, RIGHT]
            .iter()
            .map(|&name| (name, name))
            .chain(NAMED_KEYS)
            .filter_map(|(name, entry)| Some((Key::from_name(name)?, text(entry))))
            .collect();
        Self {
            keys,
            ways: [UP, DOWN, LEFT, RIGHT].map(text),
            unbound: dictionary.text(CONTROLS, NOT_CHOSEN).to_owned(),
            pad: pad.to_owned(),
        }
    }

    /// A source's name: `Haut`, `Manette RT`, `Manette 2 LS Gauche`.
    pub(crate) fn name(&self, source: Source) -> String {
        let Some(PadControl { pad, control, way }) = source.pad_control() else {
            return match source {
                Source::Key(key) => self
                    .keys
                    .iter()
                    .find(|(named, _)| *named == key)
                    .map_or_else(|| key.to_string(), |(_, name)| name.clone()),
                Source::PadButton { .. } | Source::PadAxis { .. } => String::new(),
            };
        };
        let number = (pad.number > 1).then(|| pad.number.to_string());
        let way = way.map(|way| self.way(way).to_owned());
        [
            Some(self.pad.clone()),
            number,
            Some(control.to_owned()),
            way,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
    }

    /// An unbound action's row.
    pub(crate) fn unbound(&self) -> &str {
        &self.unbound
    }

    fn way(&self, way: Way) -> &str {
        let index = match way {
            Way::Up => 0,
            Way::Down => 1,
            Way::Left => 2,
            Way::Right => 3,
        };
        &self.ways[index]
    }
}
