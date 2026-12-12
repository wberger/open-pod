// SPDX-License-Identifier: GPL-3.0-or-later
//! `CIRCUITS.BIN`: the tracks of the menus.
//! ```text
//! int32 count
//! record[count]               0x8C bytes each, every byte XOR 0x50:
//!   0x00 char[20] name        Beltane
//!   0x14 char[64] level       Beltane → BELTANE.BL3; the track menu shows it
//!   0x7C u8 flags             bit 0 shown, bit 1 has a mirror version
//!   0x80 u32 length           metres
//!   0x84 u8 laps
//! ```
//!
//! OEM records are 0x80 bytes: no mirrored picture name, flags at 0x70 (no mirror bit),
//! length at 0x74, laps at 0x78.

use open_pod_pbdf::c_string;

use crate::{Edition, Result, xor_records};

const XOR: u8 = 0x50;
const RECORD_SIZE: usize = 0x8C;
const OEM_RECORD_SIZE: usize = 0x80;
const COUNT_SIZE: usize = 4;
const NAME: std::ops::Range<usize> = 0x00..0x14;
const FILE: std::ops::Range<usize> = 0x14..0x54;
/// The loader reads at most this many.
const MOST: usize = 0x60;
const SHOWN: u8 = 1;
const MIRRORED: u8 = 2;

/// Where an edition keeps a record's fields after the file name. OEM records lack the
/// mirrored picture's name, so their fields stand 12 bytes earlier, and have no mirror flag.
struct Layout {
    flags: usize,
    length: usize,
    laps: usize,
    mirror: u8,
}

const RETAIL: Layout = Layout {
    flags: 0x7C,
    length: 0x80,
    laps: 0x84,
    mirror: MIRRORED,
};

const OEM: Layout = Layout {
    flags: 0x70,
    length: 0x74,
    laps: 0x78,
    mirror: 0,
};

/// A track of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackListEntry {
    /// The record's name: `Zed`.
    pub name: String,
    /// The level name, as the track menu shows it: `ZED`, `Plant 21`.
    pub level: String,
    /// Its file stem, upper case: `BELTANE`.
    pub file: String,
    /// It is listed in the menus.
    pub shown: bool,
    /// It has a mirrored version.
    pub mirrored: bool,
    /// Laps of a race.
    pub laps: u8,
    /// Its length in metres.
    pub length: u32,
}

/// The edition whose layout the list has.
/// Both ship whole records: the OEM file 32 of 0x80 bytes, the later ones 35 of 0x8C.
pub fn edition(bytes: &[u8]) -> Edition {
    let records = bytes.len().saturating_sub(COUNT_SIZE);
    if records.is_multiple_of(OEM_RECORD_SIZE) && !records.is_multiple_of(RECORD_SIZE) {
        Edition::Oem
    } else {
        Edition::Retail
    }
}

/// Parses the track list.
///
/// # Errors
/// The file is shorter than its count says.
pub fn parse(bytes: &[u8], edition: Edition) -> Result<Vec<TrackListEntry>> {
    Ok(match edition {
        Edition::Oem => entries::<OEM_RECORD_SIZE>(bytes, &OEM)?,
        Edition::Retail => entries::<RECORD_SIZE>(bytes, &RETAIL)?,
    })
}

fn entries<const SIZE: usize>(bytes: &[u8], layout: &Layout) -> Result<Vec<TrackListEntry>> {
    let records = xor_records::read::<SIZE>(bytes, XOR, "track list", MOST)?;
    Ok(records
        .iter()
        .map(|plain| {
            let level = c_string(&plain[FILE]);
            let flags = plain[layout.flags];
            TrackListEntry {
                name: c_string(&plain[NAME]),
                // "Plant 21" names PLANT21.BL3 *(inferred: the shipped files have no space)*.
                file: level.replace(' ', "").to_ascii_uppercase(),
                level,
                shown: flags & SHOWN != 0,
                mirrored: flags & layout.mirror != 0,
                laps: plain[layout.laps],
                length: u32::from_le_bytes(
                    *plain[layout.length..].first_chunk().expect("a length"),
                ),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_files_laps_and_length() {
        let mut plain = [0; RECORD_SIZE];
        plain[NAME.start..NAME.start + 7].copy_from_slice(b"Plant21");
        plain[FILE.start..FILE.start + 8].copy_from_slice(b"Plant 21");
        plain[RETAIL.flags] = SHOWN | MIRRORED;
        plain[RETAIL.laps] = 5;
        plain[RETAIL.length..RETAIL.length + 4].copy_from_slice(&7717u32.to_le_bytes());
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend(plain.iter().map(|b| b ^ XOR));

        let list = parse(&bytes, Edition::Retail).unwrap();
        assert_eq!(
            list,
            [TrackListEntry {
                name: "Plant21".into(),
                level: "Plant 21".into(),
                file: "PLANT21".into(),
                shown: true,
                mirrored: true,
                laps: 5,
                length: 7717,
            }]
        );
    }

    /// An OEM list as shipped: 12 records, zero records up to 32.
    fn oem_list() -> Vec<u8> {
        let mut plain = [0; OEM_RECORD_SIZE];
        plain[NAME.start..NAME.start + 6].copy_from_slice(b"Canyon");
        plain[FILE.start..FILE.start + 6].copy_from_slice(b"Canyon");
        plain[OEM.flags] = SHOWN | MIRRORED;
        plain[OEM.length..OEM.length + 4].copy_from_slice(&6382u32.to_le_bytes());
        plain[OEM.laps] = 4;
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend(plain.iter().map(|b| b ^ XOR));
        bytes.extend([XOR; OEM_RECORD_SIZE * 31]);
        bytes
    }

    #[test]
    fn the_record_size_tells_the_edition() {
        assert_eq!(edition(&oem_list()), Edition::Oem);

        let mut retail = 32u32.to_le_bytes().to_vec();
        retail.extend([XOR; RECORD_SIZE * 35]);
        assert_eq!(edition(&retail), Edition::Retail);
    }

    #[test]
    fn reads_oem_records() {
        let list = parse(&oem_list(), Edition::Oem).unwrap();
        assert_eq!(
            list,
            [TrackListEntry {
                name: "Canyon".into(),
                level: "Canyon".into(),
                file: "CANYON".into(),
                shown: true,
                mirrored: false,
                laps: 4,
                length: 6382,
            }]
        );
    }
}
