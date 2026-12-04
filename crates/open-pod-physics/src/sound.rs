// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;

use crate::car::{CHASSIS, Car, WHEELS};

/// Suspension speeds of a hard and a soft landing.
const HARD_LANDING: Fixed = Fixed::from_raw(0x20_0B20);
const SOFT_LANDING: Fixed = Fixed::from_raw(0x10_C8E0);
/// Wall impulses above this sound.
const HIT_THRESHOLD: Fixed = Fixed::from_raw(0x1_0000);
/// How the delay of the squeal rises while rolling, and where it stops.
const SQUEAL_DELAY_LIMIT: u8 = 2;
const SQUEAL_DELAY_STEP: u8 = 2;

/// A sound a tick fires, by its slot in the car's `.vfx` block. The other slots do nothing: no car
/// has gear sounds, and the throttle's events are not in the bank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CarSoundEvent {
    /// The tyres squeal.
    Brake,
    /// They stop.
    BrakeStop,
    /// A soft landing.
    CrashSoft,
    /// A hit.
    Shock,
    /// A hard landing.
    Crash,
    /// The chassis scrapes.
    SkidRoof,
    /// It stops.
    SkidRoofStop,
}

/// Which sounds run (`+0x4F9`), and the delay of the brake squeal (`+0x4F8`).
#[derive(Clone, Copy, Debug, Default)]
#[allow(clippy::struct_excessive_bools)] // One flag per sound, as in the game's flag byte.
pub(crate) struct SoundState {
    /// Ticks of skidding before the squeal, and of rolling before it ends.
    squeal_delay: u8,
    squealing: bool,
    scraping: bool,
    airborne: bool,
    /// A wall's hit has sounded: the next needs a pause between them.
    hit: bool,
    /// Likewise a car's (`0x20`).
    pub(crate) car_hit: bool,
}

impl Car {
    /// The sounds of a tick, at its end.
    pub(crate) fn update_sounds(&mut self) {
        let chassis = &self.parts[CHASSIS];
        if chassis.skid_hard || chassis.skid_light {
            self.end_squeal();
            if !self.sound_state.scraping {
                self.sound_state.scraping = true;
                self.sound_events.push(CarSoundEvent::SkidRoof);
            }
        } else {
            if self.sound_state.scraping {
                self.sound_state.scraping = false;
                self.sound_events.push(CarSoundEvent::SkidRoofStop);
            }
            self.update_squeal();
        }
        self.update_landing();
    }

    fn update_squeal(&mut self) {
        let skidding = self.parts[..WHEELS]
            .iter()
            .any(|part| part.skid_light || part.skid_hard);
        let state = &mut self.sound_state;
        if skidding {
            if state.squeal_delay > 0 {
                state.squeal_delay -= 1;
            } else if !state.squealing {
                state.squealing = true;
                self.sound_events.push(CarSoundEvent::Brake);
            }
        } else if state.squeal_delay < SQUEAL_DELAY_LIMIT {
            state.squeal_delay += SQUEAL_DELAY_STEP;
        } else {
            self.end_squeal();
        }
    }

    fn end_squeal(&mut self) {
        if self.sound_state.squealing {
            self.sound_state.squealing = false;
            self.sound_events.push(CarSoundEvent::BrakeStop);
        }
    }

    /// Coming back down: how hard, from the fastest suspension.
    fn update_landing(&mut self) {
        if self.parts.iter().all(|part| !part.on_ground) {
            self.sound_state.airborne = true;
            return;
        }
        if !self.sound_state.airborne {
            return;
        }
        self.sound_state.airborne = false;

        let faster_than = |speed: Fixed| self.parts.iter().any(|part| part.susp_vel > speed);
        if faster_than(HARD_LANDING) {
            self.sound_events.push(CarSoundEvent::Crash);
        } else if faster_than(SOFT_LANDING) {
            self.sound_events.push(CarSoundEvent::CrashSoft);
        }
    }

    /// The hit of a tick with wall contact, from what the impulses add up to.
    pub(crate) fn sound_wall_hit(&mut self, strength: Fixed) {
        if strength <= HIT_THRESHOLD {
            self.sound_state.hit = false;
        } else if !self.sound_state.hit {
            self.sound_state.hit = true;
            self.sound_events.push(CarSoundEvent::Shock);
        }
    }
}
