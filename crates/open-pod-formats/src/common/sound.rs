// SPDX-License-Identifier: GPL-3.0-or-later
/// Reference to a sound resource (`u16`).
///
/// Bit 15 selects the bank (0 = fixed bank `FIX.MEG`, 1 = per-track/car "patch" bank);
/// `0xFFFF` means "no sound".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundId(pub u16);

impl SoundId {
    /// The "no sound" value.
    pub const NONE: Self = Self(0xFFFF);

    /// Returns `true` for the "no sound" value.
    pub const fn is_none(self) -> bool {
        self.0 == Self::NONE.0
    }

    /// Returns `true` if the id refers to the patch bank.
    pub const fn is_patch(self) -> bool {
        self.0 & 0x8000 != 0
    }

    /// Resource index inside its bank.
    pub const fn index(self) -> u16 {
        self.0 & 0x7FFF
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_and_index() {
        assert!(SoundId::NONE.is_none());
        assert!(SoundId(0x8005).is_patch());
        assert_eq!(SoundId(0x8005).index(), 5);
        assert!(!SoundId(3).is_patch());
    }
}
