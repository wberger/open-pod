// SPDX-License-Identifier: GPL-3.0-or-later
//! `.ght` ghost packs: a track's ghosts, exported to `Export\` and imported from `Load\`.
//!
//! ```text
//! u32 version = 1
//! u32 0x456F1E9C, u32 0xFA48EFB4, u32 count, u32 track     the game's index of the track
//! count × { fixed total, u32 size, size bytes of a .seq }
//! ```

use open_pod_math::Fixed;
use open_pod_pbdf::{Reader, Writer};

use crate::{FormatError, Result};

/// The pack's version.
const VERSION: u32 = 1;
const MAGIC: [u32; 2] = [0x456F_1E9C, 0xFA48_EFB4];

/// A ghost in a pack: its run's total and its sequence file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedGhost {
    /// The run's total: only finished runs are packed.
    pub total: Fixed,
    /// The `.seq` file's bytes.
    pub sequence: Vec<u8>,
}

/// A track's packed ghosts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GhostPack {
    /// The game's index of the track; the import does not read it.
    pub track: u32,
    /// The ghosts, in rank order.
    pub ghosts: Vec<PackedGhost>,
}

impl GhostPack {
    /// Reads a pack. A ghost cut short ends the pack: those before it are kept, as the import
    /// keeps the ghosts copied before a read fails.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        let version = r.u32()?;
        if version != VERSION {
            return Err(FormatError::invalid("ghost pack version", version));
        }
        if [r.u32()?, r.u32()?] != MAGIC {
            return Err(FormatError::invalid("ghost pack magic", "not a ghost pack"));
        }
        let count = r.u32()?;
        let track = r.u32()?;
        let mut ghosts = Vec::new();
        for _ in 0..count {
            let Ok(ghost) = packed_ghost(&mut r) else {
                break;
            };
            ghosts.push(ghost);
        }
        Ok(Self { track, ghosts })
    }

    /// Writes the pack.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.u32(VERSION).u32(MAGIC[0]).u32(MAGIC[1]);
        w.u32(self.ghosts.len() as u32).u32(self.track);
        for ghost in &self.ghosts {
            w.fixed(ghost.total).u32(ghost.sequence.len() as u32);
            w.bytes(&ghost.sequence);
        }
        w.into_bytes()
    }
}

fn packed_ghost(r: &mut Reader<'_>) -> Result<PackedGhost> {
    let total = r.fixed()?;
    let size = r.u32()? as usize;
    Ok(PackedGhost {
        total,
        sequence: r.bytes(size)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> GhostPack {
        GhostPack {
            track: 3,
            ghosts: vec![
                PackedGhost {
                    total: Fixed::from_int(240),
                    sequence: vec![1, 2, 3],
                },
                PackedGhost {
                    total: Fixed::from_int(250),
                    sequence: vec![4; 5],
                },
            ],
        }
    }

    #[test]
    fn a_pack_reads_back() {
        let bytes = pack().to_bytes();
        assert_eq!(&bytes[..4], &1u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &0x456F_1E9Cu32.to_le_bytes());
        assert_eq!(GhostPack::parse(&bytes).unwrap(), pack());
    }

    /// A ghost cut short ends the pack; the one before stays.
    #[test]
    fn a_short_pack_keeps_the_whole_ghosts() {
        let mut bytes = pack().to_bytes();
        bytes.truncate(bytes.len() - 2);
        let read = GhostPack::parse(&bytes).unwrap();
        assert_eq!(read.ghosts, pack().ghosts[..1]);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(GhostPack::parse(&[0; 24]).is_err());
    }
}
