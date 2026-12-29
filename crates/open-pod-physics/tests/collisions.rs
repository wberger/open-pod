// SPDX-License-Identifier: GPL-3.0-or-later
//! Replays two cars of the original, ticks and car-to-car collisions: every recorded state of
//! both must match. Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::FixedVec3;
use open_pod_physics::{
    Car, CollisionWorld, DamageMode, Difficulty, Hull, Impact, Input, TICK_DT, box_extents,
    collide_all,
};

mod common;

use common::{SLOW_TYRE, snapshot};

/// AV1 on the BELTANE grid with its hull and local damage, or `None` without game data.
fn start() -> Option<(Car, CollisionWorld)> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let entry = cars.iter().find(|c| c.id == "AV1").expect("AV1");
    let loaded = data.load_car(entry).expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let entry = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
    let track = data.load_track(entry).expect("track");
    let mut world = CollisionWorld::from_track(&track, Difficulty::Normal);
    world.graph = None;
    let mut car = Car::new(
        &loaded.params,
        &loaded.motor_curve,
        box_extents(&loaded.models),
    );
    car.hull = Hull::of(&loaded.models);
    car.set_damage_mode(DamageMode::Local);
    let grid = &track.forward.grid[0];
    car.place(grid.position, grid.forward, &world);
    Some((car, world))
}

/// Gives how many ticks the cars touched.
/// Returns the ticks the cars touched and the ticks each had a collision impact.
fn replay(trace: &[u8]) -> Option<(usize, [usize; 2])> {
    let (a, world) = start()?;
    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
    let (rows, columns, every) = (dword(0) as usize, dword(4) as usize, dword(8) as usize);
    let mut b = a.clone();
    b.place(vector(12), vector(24), &world);
    let inputs = [&trace[36..36 + rows], &trace[36 + rows..36 + 2 * rows]];
    let first_state = 36 + 2 * rows;

    let mut cars = [a, b];
    let mut touching = 0;
    let mut collisions = [0; 2];
    for row in 0..rows {
        let slow: Vec<Vec<bool>> = cars
            .iter()
            .map(|car| {
                car.parts
                    .iter()
                    .map(|p| p.vel.length() <= SLOW_TYRE)
                    .collect()
            })
            .collect();
        if row > 0 {
            for (car, input) in cars.iter_mut().zip(inputs) {
                car.tick(Input::from_bits(u32::from(input[row])), &world, TICK_DT);
            }
            collide_all(&mut cars, &world, TICK_DT);
            touching += usize::from(cars[0].ext_force != FixedVec3::ZERO);
            for (count, car) in collisions.iter_mut().zip(&cars) {
                let hit = |impact: &Impact| matches!(impact, Impact::Collision(_));
                *count += usize::from(car.impacts.iter().any(hit));
            }
        }
        if row % every != 0 {
            continue;
        }
        let at = first_state + (row / every) * 2 * columns * 4;
        for (k, car) in cars.iter().enumerate() {
            let mine = snapshot(car);
            assert_eq!(mine.len() + 1, columns, "columns");
            let base = at + k * columns * 4;
            let differing: Vec<String> = mine
                .iter()
                .enumerate()
                .filter(|(i, (name, value))| {
                    *value != dword(base + i * 4)
                        && !(name.contains(".skid")
                            && slow[k][name[1..2].parse::<usize>().unwrap_or(0)])
                })
                .map(|(i, (name, value))| format!("{name}: {value} != {}", dword(base + i * 4)))
                .collect();
            assert!(
                differing.is_empty(),
                "tick {row}, car {k}, port != original, {} fields:\n{}",
                differing.len(),
                differing[..differing.len().min(24)].join("\n")
            );
        }
    }
    println!("{rows} ticks of two cars identical, touching in {touching}, impacts {collisions:?}");
    Some((touching, collisions))
}

/// One car rams the other again and again: hits from every side, damage and pushes.
#[test]
fn ramming_matches() {
    let Some((touching, collisions)) = replay(&open_pod_data::recorded!("pair_ram.bin")) else {
        return;
    };
    assert!(touching > 20, "{touching}");
    assert!(collisions.iter().all(|&ticks| ticks > 0), "{collisions:?}");
}
