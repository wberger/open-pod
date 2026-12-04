// SPDX-License-Identifier: GPL-3.0-or-later
//! `VOITURES.BIN`, `VOITURE2.BIN`, `VOIRESET.BIN`: the car lists.
//!
//! ```text
//! int32 count                 plain
//! record[count]               0x80 bytes each, every byte XOR 0x68:
//!   0x00 char[64] name        GAMMA
//!   0x40 char[20] file        gamma → GAMMA.BV4
//! ```
//!
//! A car's place in `VOITURES.BIN` is its slot: the number a competitor's entry names. The car-swap
//! screen moves whole records between the lists and writes them back.

use open_pod_pbdf::{c_string, put_c_string};

use crate::{Result, xor_records};

const XOR: u8 = 0x68;
const RECORD_SIZE: usize = 0x80;
const NAME: std::ops::Range<usize> = 0x00..0x40;
const FILE: std::ops::Range<usize> = 0x40..0x54;

/// A car of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarListEntry {
    /// The name shown in the menus.
    pub name: String,
    /// Its file stem, upper case: `GAMMA`.
    pub file: String,
    /// The whole record, plain: written back as read.
    record: [u8; RECORD_SIZE],
}

impl CarListEntry {
    /// A record with only a name and a file.
    #[must_use]
    pub fn new(name: &str, file: &str) -> Self {
        let mut record = [0; RECORD_SIZE];
        put_c_string(&mut record[NAME], name);
        put_c_string(&mut record[FILE], file);
        Self::from_record(record)
    }

    fn from_record(record: [u8; RECORD_SIZE]) -> Self {
        Self {
            name: c_string(&record[NAME]),
            file: c_string(&record[FILE]).to_ascii_uppercase(),
            record,
        }
    }
}

/// Parses a car list.
///
/// # Errors
/// The file is shorter than its count says.
pub fn parse(bytes: &[u8]) -> Result<Vec<CarListEntry>> {
    let records = xor_records::read::<RECORD_SIZE>(bytes, XOR, "car list", usize::MAX)?;
    Ok(records.into_iter().map(CarListEntry::from_record).collect())
}

/// A list as the game writes it: the count, then the records.
#[must_use]
pub fn to_bytes(entries: &[CarListEntry]) -> Vec<u8> {
    xor_records::write(entries.iter().map(|entry| &entry.record), XOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, file: &str) -> Vec<u8> {
        let mut plain = [0; RECORD_SIZE];
        plain[NAME.start..NAME.start + name.len()].copy_from_slice(name.as_bytes());
        plain[FILE.start..FILE.start + file.len()].copy_from_slice(file.as_bytes());
        plain.iter().map(|b| b ^ XOR).collect()
    }

    #[test]
    fn reads_the_counted_records() {
        // A stale third record past the count is ignored, as in `VOITURE2.BIN`.
        let mut bytes = 2u32.to_le_bytes().to_vec();
        for (name, file) in [("GAMMA", "gamma"), ("AV1", "av1"), ("OLD", "old")] {
            bytes.extend(record(name, file));
        }
        let list = parse(&bytes).expect("list");
        assert_eq!(
            list,
            [
                CarListEntry::new("GAMMA", "gamma"),
                CarListEntry::new("AV1", "av1")
            ]
        );
        assert_eq!(
            (list[0].name.as_str(), list[0].file.as_str()),
            ("GAMMA", "GAMMA")
        );
    }

    #[test]
    fn writes_what_it_read() {
        let mut bytes = 2u32.to_le_bytes().to_vec();
        for (name, file) in [("GAMMA", "gamma"), ("AV1", "av1")] {
            bytes.extend(record(name, file));
        }
        // A byte the parser does not read is kept.
        bytes[4 + 0x60] ^= 0x55;

        assert_eq!(to_bytes(&parse(&bytes).unwrap()), bytes);
    }

    #[test]
    fn a_short_file_is_an_error() {
        let mut bytes = 2u32.to_le_bytes().to_vec();
        bytes.extend(record("GAMMA", "gamma"));
        assert!(parse(&bytes).is_err());
    }
}
