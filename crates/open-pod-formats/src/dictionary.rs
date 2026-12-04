// SPDX-License-Identifier: GPL-3.0-or-later
//! `.BMD` dictionaries of localised texts.

use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey, Reader};

use crate::{FormatError, Result};

const KEY: PbdfKey = PbdfKey(0xEA1E);
const BLOCK_SIZE: usize = 0x200;
const NAME_SIZE: usize = 8;
const DEFAULT_TEXT_SIZE: usize = 64;
/// Pointers the loader fills in.
const RUNTIME_SIZE: usize = 3 * 4;
/// `entryCount, name, textOffset, firstEntry`.
const TITLE_SIZE: usize = 4 + NAME_SIZE + 4 + 4;
/// `key, textOffset`.
const ENTRY_SIZE: usize = NAME_SIZE + 4;

/// A section: its own text and its entries.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Section {
    name: String,
    text: String,
    entries: Vec<(String, String)>,
}

/// Texts by section and key, such as `CHRONO` / `LAP`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictionary {
    default_text: String,
    sections: Vec<Section>,
}

impl Dictionary {
    /// Decrypts and parses a file.
    pub fn from_file_bytes(bytes: &[u8]) -> Result<Self> {
        let file = PbdfFile::decrypt_with(bytes, KEY, BlockSize::new(BLOCK_SIZE)?)?;
        let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
        Self::parse(&mut r)
    }

    fn parse(r: &mut Reader<'_>) -> Result<Self> {
        let title_count = r.count(TITLE_SIZE)?;
        let entry_count = r.count(ENTRY_SIZE)?;
        let text_size = r.count(1)?;
        let text = r.bytes(text_size)?;
        let _version = r.i32()?;
        let default_text = r.fixed_string(DEFAULT_TEXT_SIZE)?;
        r.skip(RUNTIME_SIZE)?;

        let titles = (0..title_count)
            .map(|_| Ok((index(r)?, r.fixed_string(NAME_SIZE)?, r.i32()?, index(r)?)))
            .collect::<Result<Vec<_>>>()?;
        let entries = (0..entry_count)
            .map(|_| Ok((r.fixed_string(NAME_SIZE)?, r.i32()?)))
            .collect::<Result<Vec<_>>>()?;

        let at = |offset: i32| -> Result<String> {
            let start = usize::try_from(offset)
                .ok()
                .filter(|&start| start < text.len())
                .ok_or_else(|| FormatError::invalid("dictionary text offset", offset))?;
            Ok(open_pod_pbdf::c_string(&text[start..]))
        };
        let sections = titles
            .into_iter()
            .map(|(count, name, offset, first)| {
                let entries = entries
                    .get(first..first + count)
                    .ok_or_else(|| FormatError::invalid("dictionary section", &name))?
                    .iter()
                    .map(|(key, offset)| Ok((key.clone(), at(*offset)?)))
                    .collect::<Result<_>>()?;
                Ok(Section {
                    text: at(offset)?,
                    name,
                    entries,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            default_text,
            sections,
        })
    }

    /// The text of a key, as the game finds it: an unknown key gives its section's text, an
    /// unknown section the dictionary's default text.
    #[must_use]
    pub fn text(&self, section: &str, key: &str) -> &str {
        let Some(found) = self.sections.iter().find(|s| s.name == section) else {
            return &self.default_text;
        };
        found
            .entries
            .iter()
            .find(|(k, _)| k == key)
            .map_or(&found.text, |(_, text)| text)
    }
}

/// A count or an index.
fn index(r: &mut Reader<'_>) -> Result<usize> {
    let raw = r.i32()?;
    usize::try_from(raw).map_err(|_| FormatError::invalid("dictionary index", raw))
}

#[cfg(test)]
mod tests {
    use open_pod_pbdf::{PbdfBuilder, Writer};

    use super::*;

    fn name(w: &mut Writer, name: &str) {
        let mut bytes = name.as_bytes().to_vec();
        bytes.resize(NAME_SIZE, 0);
        w.bytes(&bytes);
    }

    fn file() -> Vec<u8> {
        let text = b"Chrono\0Lap\0Laps\0";
        let mut w = Writer::new();
        w.i32(1).i32(2).i32(text.len() as i32).bytes(text).i32(3);
        let mut default = b"Sorry".to_vec();
        default.resize(DEFAULT_TEXT_SIZE, 0);
        w.bytes(&default).bytes(&[0; RUNTIME_SIZE]);
        w.i32(2);
        name(&mut w, "CHRONO");
        w.i32(0).i32(0);
        name(&mut w, "LAP");
        w.i32(7);
        name(&mut w, "LAPS");
        w.i32(11);
        PbdfBuilder::new(KEY, BlockSize::new(BLOCK_SIZE).unwrap())
            .section(w.into_bytes())
            .build()
    }

    #[test]
    fn looks_up_like_the_game() {
        let dictionary = Dictionary::from_file_bytes(&file()).unwrap();

        assert_eq!(dictionary.text("CHRONO", "LAPS"), "Laps");
        assert_eq!(dictionary.text("CHRONO", "NONE"), "Chrono");
        assert_eq!(dictionary.text("NONE", "LAP"), "Sorry");
    }
}
