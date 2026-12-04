// SPDX-License-Identifier: GPL-3.0-or-later
//! A track in a direction, and the names its saved files take: the mirrored direction is the track
//! driven the other way, from its reverse block.
//! ```text
//!              records           ghost          ghost pack
//! forward      BELTANE.BRT       BELTANE1       BELTANE.ght
//! mirrored     -ELTANE.BRT       BELTANE1M      BELTANEM.ght
//! ```

pub use open_pod_formats::track::TrackDirection;

/// The track characters a ghost name keeps.
const GHOST_NAME_CHARS: usize = 8;
/// What marks a mirrored ghost and pack.
const MIRROR_MARK: &str = "M";
/// What replaces a mirrored records file's first letter.
const MIRROR_RECORDS: char = '-';

/// A track by its file stem, in a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackRef<'a> {
    /// Its file stem: `BELTANE`.
    pub name: &'a str,
    /// Which way.
    pub direction: TrackDirection,
}

impl<'a> TrackRef<'a> {
    /// The track as built.
    #[must_use]
    pub const fn forward(name: &'a str) -> Self {
        Self {
            name,
            direction: TrackDirection::Forward,
        }
    }

    /// The track in a direction.
    #[must_use]
    pub const fn new(name: &'a str, direction: TrackDirection) -> Self {
        Self { name, direction }
    }

    fn mark(self) -> &'static str {
        match self.direction {
            TrackDirection::Forward => "",
            TrackDirection::Mirrored => MIRROR_MARK,
        }
    }

    /// A ghost of a rank from 1: `BELTANE1`, mirrored `BELTANE1M`.
    #[must_use]
    pub fn rank_name(self, rank: usize) -> String {
        let stem: String = self.name.chars().take(GHOST_NAME_CHARS).collect();
        format!("{stem}{rank}{}", self.mark())
    }

    /// A ghost pack's stem: `BELTANE`, mirrored `BELTANEM`.
    #[must_use]
    pub fn pack_stem(self) -> String {
        format!("{}{}", self.name, self.mark())
    }

    /// A records file's stem: `BELTANE`, mirrored `-ELTANE`.
    #[must_use]
    pub fn records_stem(self) -> String {
        match self.direction {
            TrackDirection::Forward => self.name.to_owned(),
            TrackDirection::Mirrored => {
                let rest: String = self.name.chars().skip(1).collect();
                format!("{MIRROR_RECORDS}{rest}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_files_are_named_apart() {
        let forward = TrackRef::forward("MORPHEUS2");
        let mirrored = TrackRef::new("BELTANE", TrackDirection::Mirrored);
        assert_eq!(forward.rank_name(5), "MORPHEUS5");
        assert_eq!(mirrored.rank_name(1), format!("BELTANE1{MIRROR_MARK}"));
        assert_eq!(mirrored.pack_stem(), "BELTANEM");
        assert_eq!(mirrored.records_stem(), "-ELTANE");
        assert_eq!(forward.records_stem(), "MORPHEUS2");
    }
}
