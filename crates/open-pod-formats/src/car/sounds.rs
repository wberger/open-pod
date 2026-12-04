// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_pbdf::Reader;

use crate::common::SoundId;
use crate::{Parse, ParseContext, Result};

/// Sound events of a car (`.vfx`), in file order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum CarSound {
    Engine,
    GearUp,
    GearDown,
    Brake,
    BrakeStop,
    CrashSoft,
    Unknown,
    Shock,
    Accelerate,
    AccelerateStop,
    Decelerate,
    DecelerateStop,
    Crash,
    SkidRoof,
    SkidRoofStop,
}

/// Sound assignments (0x24 bytes).
///
/// No bank name is stored: the game derives it from the car's file name (`<CAR>.MEG`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarSounds {
    ids: [SoundId; 15],
}

impl CarSounds {
    /// The sound for an event.
    pub fn get(&self, sound: CarSound) -> SoundId {
        self.ids[sound as usize]
    }
}

impl Parse for CarSounds {
    fn parse(r: &mut Reader<'_>, _ctx: ParseContext) -> Result<Self> {
        r.skip(4)?; // runtime bank handle
        let mut ids = [SoundId::NONE; 15];
        for id in &mut ids {
            *id = SoundId(r.u16()?);
        }
        r.skip(2)?;
        Ok(Self { ids })
    }
}
