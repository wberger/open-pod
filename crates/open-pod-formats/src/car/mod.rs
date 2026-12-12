// SPDX-License-Identifier: GPL-3.0-or-later
//! Car files (`.BV3` / `.BV4`).

mod models;
mod params;
mod settings;
mod sounds;

use open_pod_math::Fixed;
use open_pod_pbdf::{BlockSize, PbdfFile, PbdfKey, Reader};

pub use models::{CarLod, CarModels, ChassisPiece, DamageState, ModelPart};
pub use params::{
    CAR_PARAMS_SIZE, CarParams, CarPart, GEAR_SLOTS, OEM_CAR_PARAMS_SIZE, PartParams, Transmission,
};
pub use settings::CarSettings;
pub use sounds::{CarSound, CarSounds};

use crate::common::Light;
use crate::{Edition, FormatError, Parse, ParseContext, Result};

/// PBDF key of car files (both variants).
pub const CAR_KEY: PbdfKey = PbdfKey(0x0F2E);
/// PBDF block size of car files.
pub const CAR_BLOCK_SIZE: usize = 0x4000;

/// A complete car: physics parameters, models, sounds and setup values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Car {
    /// Model name stored in the file (e.g. `alien`).
    pub name: String,
    /// Physics parameters (the game's in-memory struct).
    pub params: CarParams,
    /// Engine torque per 256-RPM bucket.
    pub motor_curve: Vec<Fixed>,
    /// Full-detail models and textures.
    pub models: CarModels,
    /// Two simplified models for distant cars.
    pub lods: [CarLod; 2],
    /// Sound event assignments.
    pub sounds: CarSounds,
    /// Setup-menu values (0–100 each).
    pub settings: CarSettings,
    /// Headlight cone.
    pub headlight: Light,
}

impl Car {
    /// Decrypts and parses a car file.
    pub fn from_file_bytes(bytes: &[u8], ctx: ParseContext) -> Result<Self> {
        let block_size = BlockSize::new(CAR_BLOCK_SIZE)?;
        let file = PbdfFile::decrypt_with(bytes, CAR_KEY, block_size)?;
        let mut r = file.section(0).ok_or(FormatError::MissingSection(0))?;
        Self::parse(&mut r, ctx)
    }
}

impl Parse for Car {
    fn parse(r: &mut Reader<'_>, ctx: ParseContext) -> Result<Self> {
        let name = r.pstring()?;
        let params = match ctx.edition {
            Edition::Oem => CarParams::from_oem_bytes(r.array()?),
            Edition::Retail => CarParams::from_bytes(r.array()?),
        };
        let curve_len = r.count(4)?;
        let motor_curve = (0..curve_len)
            .map(|_| r.fixed())
            .collect::<Result<Vec<_>, _>>()?;
        let models = CarModels::parse(r, ctx)?;
        let lods = [CarLod::parse(r, ctx)?, CarLod::parse(r, ctx)?];
        let sounds = CarSounds::parse(r, ctx)?;
        let settings = CarSettings::parse(r, ctx)?;
        let headlight = Light::parse(r, ctx)?;
        Ok(Self {
            name,
            params,
            motor_curve,
            models,
            lods,
            sounds,
            settings,
            headlight,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AssetVariant, fixtures};

    const SOFTWARE: ParseContext = ParseContext::new(AssetVariant::Software);

    #[test]
    fn parses_complete_car_file() {
        let bytes = fixtures::car_file(SOFTWARE);
        let car = Car::from_file_bytes(&bytes, SOFTWARE).unwrap();
        assert_eq!(car.name, "testcar");
        assert_eq!(car.motor_curve.len(), 64);
        assert_eq!(car.params.gear_count, 6);
        assert_eq!(
            car.params.part(CarPart::FrontLeft).radius,
            Fixed::from_f32(0.5)
        );
        assert_eq!(
            car.settings,
            CarSettings {
                accelerate: 97,
                brakes: 36,
                grip: 62,
                handling: 65,
                speed: 40
            }
        );
        assert!(car.models.textures.is_some());
        assert_eq!(car.lods[1].name, "lod2");
        assert!(car.sounds.get(CarSound::Engine).is_none());
    }

    /// OEM cars: 8 runtime steering bytes instead of 4 in the parameters, one shadow.
    #[test]
    fn parses_an_oem_car() {
        let oem = SOFTWARE.with_edition(Edition::Oem);
        let car = Car::from_file_bytes(&fixtures::car_file(oem), oem).unwrap();
        assert_eq!(car.params.gear_count, 6);
        assert_eq!(car.params.transmission, Transmission::Front);
        assert_eq!(car.settings.accelerate, 97);

        let shadows = &car.models.shadows;
        assert_ne!(shadows[0].faces, []);
        assert_eq!(shadows[2], shadows[0]);
        assert_eq!((shadows[1].faces.len(), shadows[3].faces.len()), (0, 0));
    }

    #[test]
    fn voodoo_variant_reads_rgb565_textures() {
        let voodoo = ParseContext::new(AssetVariant::Voodoo);
        let bytes = fixtures::car_file(voodoo);
        let car = Car::from_file_bytes(&bytes, voodoo).unwrap();
        let textures = car.models.textures.unwrap();
        assert_eq!(textures.page_size, 128);
        assert_eq!(textures.format, crate::common::ColorFormat::Rgb565);
    }

    #[test]
    fn corrupted_file_is_rejected_by_the_container() {
        let mut bytes = fixtures::car_file(SOFTWARE);
        bytes[100] ^= 0x55;
        let err = Car::from_file_bytes(&bytes, SOFTWARE).unwrap_err();
        assert!(matches!(err, FormatError::Pbdf(_)));
    }
}
