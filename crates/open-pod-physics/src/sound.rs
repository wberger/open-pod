// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::Fixed;

use crate::car::{CHASSIS, Car, WHEELS};
use crate::impact::Impact;

/// Suspension speeds of a hard and a soft landing.
const HARD_LANDING: Fixed = Fixed::from_raw(2_100_000);
const SOFT_LANDING: Fixed = Fixed::from_raw(1_100_000);
/// Wall impulses above this sound.
const HIT_THRESHOLD: Fixed = Fixed::from_int(1);
/// How the delay of the squeal rises while rolling, and where it stops.
const SQUEAL_DELAY_LIMIT: u8 = 2;
const SQUEAL_DELAY_STEP: u8 = 2;

/// A sound a tick fires, by its slot in the car's `.vfx` block. The gear slots do nothing: no car
/// has gear sounds. The throttle's events are only in the first release's bank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    /// The throttle is pressed.
    Accelerate,
    /// Its sound stops.
    AccelerateStop,
    /// The throttle is released.
    Decelerate,
    /// Its sound stops.
    DecelerateStop,
}

/// Which of the throttle's sounds was started last (bits 2 and 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum ThrottleSound {
    #[default]
    None,
    Accelerate,
    Decelerate,
}

/// Which sounds run, and the delay of the brake squeal.
#[derive(Clone, Copy, Debug, Default, Hash)]
#[allow(clippy::struct_excessive_bools)] // One flag per sound, as in the game's flag byte.
pub(crate) struct SoundState {
    /// Ticks of skidding before the squeal, and of rolling before it ends.
    squeal_delay: u8,
    squealing: bool,
    scraping: bool,
    airborne: bool,
    /// A wall's hit has sounded: the next needs a pause between them.
    hit: bool,
    /// Likewise a car's.
    pub(crate) car_hit: bool,
    throttle: ThrottleSound,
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

    /// The throttle pressed: its sound takes over from the release's.
    pub(crate) fn sound_throttle_pressed(&mut self) {
        if self.sound_state.throttle == ThrottleSound::Accelerate {
            return;
        }
        self.end_deceleration();
        self.sound_state.throttle = ThrottleSound::Accelerate;
        self.sound_events.push(CarSoundEvent::Accelerate);
    }

    /// The throttle released while the engine is still commanded to turn.
    pub(crate) fn sound_throttle_released(&mut self) {
        if self.sound_state.throttle == ThrottleSound::Decelerate {
            return;
        }
        if self.sound_state.throttle == ThrottleSound::Accelerate {
            self.sound_events.push(CarSoundEvent::AccelerateStop);
        }
        self.sound_state.throttle = ThrottleSound::Decelerate;
        self.sound_events.push(CarSoundEvent::Decelerate);
    }

    /// Ends the release's sound: the throttle pressed, the gearbox in neutral, the engine at 0.
    pub(crate) fn end_deceleration(&mut self) {
        if self.sound_state.throttle == ThrottleSound::Decelerate {
            self.sound_state.throttle = ThrottleSound::None;
            self.sound_events.push(CarSoundEvent::DecelerateStop);
        }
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

        let fastest = (self.parts.iter())
            .map(|part| part.susp_vel)
            .max()
            .unwrap_or(Fixed::ZERO);
        self.impacts.push(Impact::Landing(fastest));
        if fastest > HARD_LANDING {
            self.sound_events.push(CarSoundEvent::Crash);
        } else if fastest > SOFT_LANDING {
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
