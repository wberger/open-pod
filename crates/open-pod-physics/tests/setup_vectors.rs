// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the generated setups of all cars at all difficulties with the original generators.
//! Needs the game data.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::Fixed;
use open_pod_physics::{Difficulty, Setup};

#[test]
fn setups_match_the_original_generators() {
    let vectors = open_pod_data::recorded_text!("setup.txt");
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for line in vectors.lines() {
        let mut fields = line.split(' ');
        let name = fields.next().expect("car");
        let difficulty = match fields.next().expect("difficulty") {
            "1" => Difficulty::Easy,
            "2" => Difficulty::Normal,
            _ => Difficulty::Hard,
        };
        let expected: Vec<i32> = fields.map(|v| v.parse().expect("number")).collect();

        let cars = data.cars(AssetVariant::Voodoo).expect("car list");
        let entry = cars.iter().find(|c| c.id == name).expect("car");
        let car = data.load_car(entry).expect("car");
        let setup = Setup::generate(&car.params, &car.settings, difficulty);

        let mut mine: Vec<i32> = setup.motor_curve.iter().map(|v| v.raw()).collect();
        mine.extend(setup.ratios.iter().map(|v| v.raw()));
        mine.extend(
            [
                setup.steer_max,
                setup.steer_speed,
                setup.steer_recall,
                setup.brake_rate,
                setup.brake_max,
            ]
            .map(Fixed::raw),
        );
        mine.extend([setup.grip.raw(); 8]);
        assert_eq!(mine.len(), expected.len(), "{name}");
        for (k, (a, b)) in mine.iter().zip(&expected).enumerate() {
            assert_eq!(a, b, "{name} difficulty {difficulty:?}, value {k}");
        }
    }
}
