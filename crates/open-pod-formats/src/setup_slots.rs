// SPDX-License-Identifier: GPL-3.0-or-later
//! `Params\<car>.prb`: a car's five saved setups.
//! ```text
//! slot[5]
//!   int32 length                  of the name with its NUL
//!   u8    name[length]            first byte ^ (0xAD + 45·slot), each next ^ (previous − 3)
//!   u8    empty                   1: nothing saved
//!   int32 w[5]                    w0 = v0 ^ K0, wi = ((v(i−1) ^ K(i−1)) − vi) ^ Ki
//! int32 checksum                  (sum of all values) ^ K4
//! ```

use crate::car::CarSettings;

/// Saved setups per car.
pub const SLOTS: usize = 5;
/// The name of an empty slot.
pub const EMPTY_NAME: &str = "...";
/// A name must be shorter than this to be read.
const LONGEST_NAME: usize = 0x10;
/// The values' keys, accelerate to speed.
const KEYS: [u32; 5] = [
    0x1B37_EFE3,
    0x345C_BE08,
    0xFC40_5A6C,
    0xADFF_DDB3,
    0xDA27_FE18,
];
/// The first name byte's key, and its step per slot.
const NAME_KEY: u8 = 0xAD;
const NAME_KEY_STEP: u8 = 45;

/// A saved setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupSlot {
    /// Its name; [`EMPTY_NAME`] when nothing is saved.
    pub name: String,
    /// Something is saved.
    pub used: bool,
    /// The values.
    pub settings: CarSettings,
}

impl SetupSlot {
    /// A slot with nothing saved.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            name: EMPTY_NAME.to_owned(),
            used: false,
            settings: CarSettings::default(),
        }
    }
}

/// A car's saved setups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupSlots {
    /// The five slots.
    pub slots: [SetupSlot; SLOTS],
}

impl Default for SetupSlots {
    /// No file: five empty slots.
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| SetupSlot::empty()),
        }
    }
}

impl SetupSlots {
    /// Reads a file. As the game, a file that ends early, names too long or a wrong checksum
    /// leave every slot empty; negative values read as 0.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        Self::try_parse(bytes).unwrap_or_default()
    }

    fn try_parse(bytes: &[u8]) -> Option<Self> {
        let mut at = 0;
        let mut take = |n: usize| {
            let part = bytes.get(at..at + n)?;
            at += n;
            Some(part)
        };
        let word = |b: &[u8]| u32::from_le_bytes(b.try_into().expect("4 bytes"));

        let mut slots = Self::default();
        let mut sum = 0u32;
        for (index, slot) in slots.slots.iter_mut().enumerate() {
            let length = usize::try_from(word(take(4)?)).ok()?;
            if length >= LONGEST_NAME {
                return None;
            }
            let name = unscramble(take(length)?, index);
            let empty = take(1)?[0] != 0;

            let mut values = [0i32; 5];
            let mut previous = 0u32;
            for (k, value) in values.iter_mut().enumerate() {
                let w = word(take(4)?) ^ KEYS[k];
                let raw = if k == 0 { w } else { previous.wrapping_sub(w) };
                previous = raw ^ KEYS[k];
                sum = sum.wrapping_add(raw);
                *value = (raw as i32).max(0);
            }
            *slot = SetupSlot {
                name,
                used: !empty,
                settings: from_values(values),
            };
        }
        let checksum = word(take(4)?);
        (checksum == sum ^ KEYS[4]).then_some(slots)
    }

    /// The file's bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut sum = 0u32;
        for (index, slot) in self.slots.iter().enumerate() {
            let name = scramble(&slot.name, index);
            out.extend((name.len() as u32).to_le_bytes());
            out.extend(name);
            out.push(u8::from(!slot.used));

            let values = to_values(&slot.settings);
            let mut previous = 0u32;
            for (k, &value) in values.iter().enumerate() {
                let raw = value as u32;
                let w = if k == 0 {
                    raw
                } else {
                    previous.wrapping_sub(raw)
                } ^ KEYS[k];
                previous = raw ^ KEYS[k];
                sum = sum.wrapping_add(raw);
                out.extend(w.to_le_bytes());
            }
        }
        out.extend((sum ^ KEYS[4]).to_le_bytes());
        out
    }
}

fn name_key(slot: usize) -> u8 {
    NAME_KEY.wrapping_add(NAME_KEY_STEP.wrapping_mul(slot as u8))
}

/// The stored name: the NUL kept, each byte keyed by the one before it, already keyed.
fn scramble(name: &str, slot: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = name.bytes().chain([0]).collect();
    bytes[0] ^= name_key(slot);
    for i in 1..bytes.len() {
        bytes[i] ^= bytes[i - 1].wrapping_sub(3);
    }
    bytes
}

fn unscramble(stored: &[u8], slot: usize) -> String {
    let mut bytes = stored.to_vec();
    for i in (1..bytes.len()).rev() {
        bytes[i] ^= stored[i - 1].wrapping_sub(3);
    }
    if let Some(first) = bytes.first_mut() {
        *first ^= name_key(slot);
    }
    open_pod_pbdf::c_string(&bytes)
}

fn from_values([accelerate, brakes, grip, handling, speed]: [i32; 5]) -> CarSettings {
    CarSettings {
        accelerate,
        brakes,
        grip,
        handling,
        speed,
    }
}

fn to_values(s: &CarSettings) -> [i32; 5] {
    [s.accelerate, s.brakes, s.grip, s.handling, s.speed]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_it_reads() {
        let mut slots = SetupSlots::default();
        slots.slots[2] = SetupSlot {
            name: "Fast".into(),
            used: true,
            settings: from_values([100, 50, 60, 70, 20]),
        };
        let bytes = slots.to_bytes();
        assert_eq!(SetupSlots::parse(&bytes), slots);
    }

    #[test]
    fn a_wrong_checksum_empties_every_slot() {
        let mut slots = SetupSlots::default();
        slots.slots[0].used = true;
        slots.slots[0].name = "A".into();
        let mut bytes = slots.to_bytes();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert_eq!(SetupSlots::parse(&bytes), SetupSlots::default());
        assert_eq!(SetupSlots::parse(&[]), SetupSlots::default());
    }
}

#[cfg(test)]
mod real {
    use super::*;

    /// The GOG install's saved setup of the Shivan: one slot, "2354235.", 87/11/36/82/84.
    #[test]
    fn reads_the_shipped_example() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../context/POD2_0_GOG/DATA/Params/shivan.prb"
        );
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("no example file; skipping");
            return;
        };
        let slots = SetupSlots::parse(&bytes);
        assert_eq!(slots.slots[0].name, "2354235.");
        assert!(slots.slots[0].used);
        assert_eq!(slots.slots[0].settings, from_values([87, 11, 36, 82, 84]));
        assert!(
            slots.slots[1..]
                .iter()
                .all(|slot| !slot.used && slot.name == EMPTY_NAME)
        );
        assert_eq!(slots.to_bytes(), bytes);
    }
}
