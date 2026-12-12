// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::Reader;

/// Gear ratio slots: neutral, up to seven forward, reverse.
pub const GEAR_SLOTS: usize = 9;

/// Size of the raw parameter block.
pub const CAR_PARAMS_SIZE: usize = 0x558;
/// Size of the OEM block: 4 more runtime steering bytes after `steer_recall`.
pub const OEM_CAR_PARAMS_SIZE: usize = 0x55C;
/// Where the OEM block's extra bytes start: the second half of its 8 steering bytes.
const OEM_EXTRA: std::ops::Range<usize> = 0x494..0x498;
const PART_SIZE: usize = 0xD8;

/// The five physical parts of a car, in file order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CarPart {
    /// Front-right wheel.
    FrontRight = 0,
    /// Rear-right wheel.
    RearRight = 1,
    /// Front-left wheel.
    FrontLeft = 2,
    /// Rear-left wheel.
    RearLeft = 3,
    /// Chassis contact point.
    Chassis = 4,
}

impl CarPart {
    /// The four wheels in file order.
    pub const WHEELS: [Self; 4] = [
        Self::FrontRight,
        Self::RearRight,
        Self::FrontLeft,
        Self::RearLeft,
    ];
    /// All five parts in file order.
    pub const ALL: [Self; 5] = [
        Self::FrontRight,
        Self::RearRight,
        Self::FrontLeft,
        Self::RearLeft,
        Self::Chassis,
    ];
}

/// Configured values of one part record.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartParams {
    /// Ground-correction scale (0 in all shipped cars).
    pub suspension: Fixed,
    /// Mass.
    pub mass: Fixed,
    /// Attachment point relative to the car origin (POD axes: X fwd, Y left, Z up).
    pub offset: FixedVec3,
    /// Wheel / contact-sphere radius.
    pub radius: Fixed,
    /// Rolling-resistance coefficient.
    pub wheel_friction: Fixed,
    /// Grip: X longitudinal, Y lateral, Z unused.
    pub grip: FixedVec3,
    /// Spring stiffness.
    pub susp_stiffness: Fixed,
    /// Damper coefficient.
    pub susp_damping: Fixed,
    /// Rest travel ("Z vide"); the runtime `offset.z` starts here.
    pub susp_rest: Fixed,
    /// Maximum travel.
    pub susp_max: Fixed,
    /// Minimum travel.
    pub susp_min: Fixed,
}

/// Drive layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transmission {
    /// All four wheels driven.
    FourWheel,
    /// Front-wheel drive.
    Front,
    /// Rear-wheel drive.
    Rear,
    /// A value not seen in the shipped data.
    Unknown(i32),
}

/// The car physics parameter block.
///
/// In the game this is the in-memory physics struct written to disk as-is; runtime-only
/// fields are zero in the files. The typed fields below are the documented configuration
/// values. The raw block is kept for the physics port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarParams {
    /// Per-part values (FR, RR, FL, RL, chassis).
    pub parts: [PartParams; 5],
    /// Number of forward gears.
    pub gear_count: u8,
    /// Gear ratios; `[0]` neutral, `[1..=gear_count]` forward, `[8]` reverse.
    pub ratios: [Fixed; GEAR_SLOTS],
    /// Maximum steering angle (rad).
    pub steer_max: Fixed,
    /// Steering speed (rad/s).
    pub steer_speed: Fixed,
    /// Steering return factor.
    pub steer_recall: Fixed,
    /// Inertia moments (0 in files; computed at load).
    pub inertia: FixedVec3,
    /// Commanded-RPM rise rate.
    pub rpm_up_rate: Fixed,
    /// Commanded-RPM fall rate.
    pub rpm_down_rate: Fixed,
    /// Chassis mass.
    pub chassis_mass: Fixed,
    /// Gravity multiplier.
    pub gravity_factor: Fixed,
    /// Aero drag coefficient along X.
    pub aero_x: Fixed,
    /// Aero lift coefficient along Z.
    pub aero_z: Fixed,
    /// Front brake share.
    pub brake_balance: Fixed,
    /// Position-integration time scale ("Coefficient de Zoom").
    pub time_scale: Fixed,
    /// Viscous friction (unused by the physics step).
    pub viscous_friction: Fixed,
    /// Brake build-up rate.
    pub brake_rate: Fixed,
    /// Maximum brake torque.
    pub brake_max: Fixed,
    /// Drive layout.
    pub transmission: Transmission,
    raw: Box<[u8; CAR_PARAMS_SIZE]>,
}

impl CarParams {
    /// Decodes the documented fields from the raw block.
    pub fn from_bytes(raw: [u8; CAR_PARAMS_SIZE]) -> Self {
        let at = Field(&raw);
        let parts = CarPart::ALL.map(|part| {
            let base = part as usize * PART_SIZE;
            PartParams {
                suspension: at.fixed(base + 0x3C),
                mass: at.fixed(base + 0x40),
                offset: at.vec3(base + 0x48),
                radius: at.fixed(base + 0x54),
                wheel_friction: at.fixed(base + 0x90),
                grip: at.vec3(base + 0x94),
                susp_stiffness: at.fixed(base + 0xAC),
                susp_damping: at.fixed(base + 0xB0),
                susp_rest: at.fixed(base + 0xB4),
                susp_max: at.fixed(base + 0xB8),
                susp_min: at.fixed(base + 0xBC),
            }
        });
        let transmission = match at.i32(0x54C) {
            1 => Transmission::FourWheel,
            2 => Transmission::Front,
            3 => Transmission::Rear,
            other => Transmission::Unknown(other),
        };
        Self {
            parts,
            gear_count: raw[0x44B],
            ratios: std::array::from_fn(|i| at.fixed(0x44C + 4 * i)),
            steer_max: at.fixed(0x484),
            steer_speed: at.fixed(0x488),
            steer_recall: at.fixed(0x48C),
            inertia: at.vec3(0x508),
            rpm_up_rate: at.fixed(0x518),
            rpm_down_rate: at.fixed(0x51C),
            chassis_mass: at.fixed(0x520),
            gravity_factor: at.fixed(0x528),
            aero_x: at.fixed(0x530),
            aero_z: at.fixed(0x534),
            brake_balance: at.fixed(0x538),
            time_scale: at.fixed(0x53C),
            viscous_friction: at.fixed(0x540),
            brake_rate: at.fixed(0x544),
            brake_max: at.fixed(0x548),
            transmission,
            raw: Box::new(raw),
        }
    }

    /// Decodes an OEM block: the later layout without the extra runtime bytes.
    pub fn from_oem_bytes(raw: [u8; OEM_CAR_PARAMS_SIZE]) -> Self {
        let mut later = [0u8; CAR_PARAMS_SIZE];
        later[..OEM_EXTRA.start].copy_from_slice(&raw[..OEM_EXTRA.start]);
        later[OEM_EXTRA.start..].copy_from_slice(&raw[OEM_EXTRA.end..]);
        Self::from_bytes(later)
    }

    /// Values of one part.
    pub fn part(&self, part: CarPart) -> &PartParams {
        &self.parts[part as usize]
    }

    /// The raw 0x558-byte block as stored in the file.
    pub fn raw(&self) -> &[u8; CAR_PARAMS_SIZE] {
        &self.raw
    }
}

/// Reads fields at fixed offsets of the parameter block (all in range by construction).
struct Field<'a>(&'a [u8; CAR_PARAMS_SIZE]);

impl Field<'_> {
    fn reader(&self, offset: usize) -> Reader<'_> {
        let mut r = Reader::new(self.0);
        r.seek(offset).expect("parameter offset inside the block");
        r
    }

    fn i32(&self, offset: usize) -> i32 {
        self.reader(offset)
            .i32()
            .expect("parameter offset inside the block")
    }

    fn fixed(&self, offset: usize) -> Fixed {
        Fixed::from_raw(self.i32(offset))
    }

    fn vec3(&self, offset: usize) -> FixedVec3 {
        self.reader(offset)
            .vec3()
            .expect("parameter offset inside the block")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(raw: &mut [u8; CAR_PARAMS_SIZE], offset: usize, value: i32) {
        raw[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn decodes_documented_offsets() {
        let mut raw = [0u8; CAR_PARAMS_SIZE];
        put(&mut raw, 0x1B0 + 0x54, 0x8000); // FL radius
        put(&mut raw, 0x1B0 + 0x48, 120_000); // FL offset.x
        put(&mut raw, 0x360 + 0x40, 50 << 16); // chassis mass part
        raw[0x44B] = 6;
        put(&mut raw, 0x44C + 4 * 8, -3_126_060); // reverse ratio
        put(&mut raw, 0x520, 1500 << 16);
        put(&mut raw, 0x54C, 3);
        let p = CarParams::from_bytes(raw);
        assert_eq!(p.part(CarPart::FrontLeft).radius.to_f32(), 0.5);
        assert_eq!(p.part(CarPart::FrontLeft).offset.x.raw(), 120_000);
        assert_eq!(p.part(CarPart::Chassis).mass.to_f32(), 50.0);
        assert_eq!(p.gear_count, 6);
        assert!(p.ratios[8].to_f32() < -47.0);
        assert_eq!(p.chassis_mass.to_f32(), 1500.0);
        assert_eq!(p.transmission, Transmission::Rear);
        assert_eq!(p.raw()[0x44B], 6);
    }
}
