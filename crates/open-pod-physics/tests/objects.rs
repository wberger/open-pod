// SPDX-License-Identifier: GPL-3.0-or-later
//! Replays a car among ALDERON's objects: the car's tick, the car↔object and
//! object↔object collisions and the objects' steps; every recorded state must match.
//! Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

mod common;

use common::{SLOW_TYRE, snapshot};
use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::track::Track;
use open_pod_math::FixedVec3;
use open_pod_physics::{
    Car, CollisionWorld, DamageMode, Difficulty, Hull, Impact, Input, NormalRef, TICK_DT,
    TrackObject, TrackObjects, box_extents, collide_all,
};

/// Words of `make_object_vectors.object_state`.
const OBJECT_COLUMNS: usize = 33;
/// The car's last word, a skid flag the port does not keep.
const CAR_UNCOMPARED: usize = 1;

/// AV1 on ALDERON's grid with its hull and local damage, the track, or `None` without game
/// data.
fn start() -> Option<(Car, CollisionWorld, Track)> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let cars = data.cars(AssetVariant::Voodoo).expect("car list");
    let loaded = data
        .load_car(cars.iter().find(|c| c.id == "AV1").expect("AV1"))
        .expect("car");
    let tracks = data.tracks(AssetVariant::Voodoo).expect("track list");
    let track = data
        .load_track(tracks.iter().find(|t| t.id == "ALDERON").expect("ALDERON"))
        .expect("track");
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
    Some((car, world, track))
}

/// The fields of `object_state`.
fn object_state(objects: &TrackObjects, k: usize, world: &CollisionWorld) -> Vec<(String, i32)> {
    let o = &objects.objects[k];
    let mut out = Vec::new();
    let mut vec = |name: &str, v: FixedVec3| {
        for (axis, c) in ["x", "y", "z"].iter().zip([v.x, v.y, v.z]) {
            out.push((format!("{name}.{axis}"), c.raw()));
        }
    };
    vec("pos", o.pos);
    vec("row0", o.rot[0]);
    vec("row1", o.rot[1]);
    vec("row2", o.rot[2]);
    vec("vel", o.vel);
    vec("spin", o.spin);
    vec("force", o.force);
    vec("torque", o.torque);
    let (point, normal) = o.support.map_or((FixedVec3::ZERO, FixedVec3::ZERO), |s| {
        let normal = match s.normal {
            NormalRef::Face { sector, face } => world.sectors[sector].faces[face].normal,
            NormalRef::Slot(slot) => objects.stored_normal(slot),
        };
        (s.point, normal)
    });
    vec("support", point);
    vec("supportNormal", normal);
    let mut out: Vec<(String, i32)> = out;
    out.insert(24, ("hp".into(), o.hit_points));
    out.insert(25, ("moving".into(), i32::from(objects.moving[k])));
    out.insert(26, ("supported".into(), i32::from(o.support.is_some())));
    out
}

/// What a replay went through.
#[derive(Debug, Default)]
struct Coverage {
    /// Frames the car hit something.
    car_hits: usize,
    /// Frames with a collision impact on the car.
    collisions: usize,
    /// Frames a sphere touched a wall.
    walls: usize,
    /// Frames an object rested on a normal an object hit stored.
    stored_supports: usize,
    /// Objects fallen out of the track.
    deleted: usize,
}

/// Every recorded state must match; gives what the replay went through.
fn replay(trace: &[u8]) -> Option<Coverage> {
    let (car, world, alderon) = start()?;
    let dword = |at: usize| i32::from_le_bytes(trace[at..at + 4].try_into().expect("word"));
    let vector = |at: usize| FixedVec3::from_raw(dword(at), dword(at + 4), dword(at + 8));
    let (rows, columns, count) = (dword(0) as usize, dword(4) as usize, dword(8) as usize);

    let environment = alderon.environment.as_ref().expect("environment");
    let global = &environment.placements[0];
    let placed = (0..count)
        .map(|k| {
            let at = 12 + k * 52;
            let index = dword(at) as usize;
            let decor = &environment.descriptors[global[index].descriptor].decor;
            let rot = [vector(at + 16), vector(at + 28), vector(at + 40)];
            TrackObject::new(index, decor, rot, vector(at + 4), &world)
        })
        .collect();
    let mut objects = TrackObjects::of(placed);
    objects.moving.fill(true);
    let inputs = &trace[12 + count * 52..12 + count * 52 + rows];
    let first_state = 12 + count * 52 + rows;
    let car_columns = columns - count * OBJECT_COLUMNS;

    let mut cars = [car];
    let mut coverage = Coverage::default();
    for (row, &input) in inputs.iter().enumerate() {
        let slow: Vec<bool> = cars[0]
            .parts
            .iter()
            .map(|p| p.vel.length() <= SLOW_TYRE)
            .collect();
        if row > 0 {
            cars[0].tick(Input::from_bits(u32::from(input)), &world, TICK_DT);
            collide_all(&mut cars, &world, TICK_DT);
            let before = objects.objects.len();
            objects.update(&mut cars, &world, TICK_DT);
            coverage.deleted += before - objects.objects.len();
            coverage.car_hits += usize::from(cars[0].ext_force != FixedVec3::ZERO);
            let hit = |impact: &Impact| matches!(impact, Impact::Collision(_));
            coverage.collisions += usize::from(cars[0].impacts.iter().any(hit));
            let all = || objects.objects.iter();
            coverage.walls += usize::from(all().any(|o| o.spheres.iter().any(|s| s.on_wall)));
            coverage.stored_supports += usize::from(all().any(|o| {
                o.support
                    .is_some_and(|s| matches!(s.normal, NormalRef::Slot(_)))
            }));
        }
        let base = first_state + row * columns * 4;
        let mine = snapshot(&cars[0]);
        assert_eq!(mine.len() + CAR_UNCOMPARED, car_columns, "car columns");
        let mut differing: Vec<String> = mine
            .iter()
            .enumerate()
            .filter(|(i, (name, value))| {
                *value != dword(base + i * 4)
                    && !(name.contains(".skid") && slow[name[1..2].parse::<usize>().unwrap_or(0)])
            })
            .map(|(i, (name, value))| format!("car {name}: {value} != {}", dword(base + i * 4)))
            .collect();
        for k in 0..objects.objects.len() {
            let at = base + (car_columns + k * OBJECT_COLUMNS) * 4;
            let state = object_state(&objects, k, &world);
            assert_eq!(state.len(), OBJECT_COLUMNS, "object columns");
            differing.extend(
                state
                    .iter()
                    .enumerate()
                    .filter(|(i, (_, value))| *value != dword(at + i * 4))
                    .map(|(i, (name, value))| {
                        format!("object {k} {name}: {value} != {}", dword(at + i * 4))
                    }),
            );
        }
        // The original's slots past its count are empty in the trace.
        for k in objects.objects.len()..count {
            let at = base + (car_columns + k * OBJECT_COLUMNS) * 4;
            if (0..OBJECT_COLUMNS).any(|i| dword(at + i * 4) != 0) {
                differing.push(format!("object {k}: deleted in the port only"));
            }
        }
        assert!(
            differing.is_empty(),
            "tick {row}, port != original, {} fields:\n{}",
            differing.len(),
            differing[..differing.len().min(30)].join("\n")
        );
    }
    println!("{rows} ticks identical: {coverage:?}");
    Some(coverage)
}

/// Scattered on the car's way, some falling: hits, falls, rests.
#[test]
fn a_car_driving_through_objects_matches() {
    let Some(coverage) = replay(&open_pod_data::recorded!("objects_drive.bin")) else {
        return;
    };
    assert!(coverage.car_hits > 5, "{coverage:?}");
    assert!(coverage.collisions > 0, "{coverage:?}");
}

/// Dropped on each other, and pushed against the road's edge.
#[test]
fn stacked_objects_and_walls_match() {
    let Some(coverage) = replay(&open_pod_data::recorded!("objects_stack.bin")) else {
        return;
    };
    assert!(
        coverage.walls > 0 && coverage.stored_supports > 0,
        "{coverage:?}"
    );
}

/// Two dropped off the track's side: one falls out of it and is deleted, the ones after it move
/// down a slot.
#[test]
fn objects_falling_out_of_the_track_match() {
    let Some(coverage) = replay(&open_pod_data::recorded!("objects_fall.bin")) else {
        return;
    };
    assert!(coverage.deleted > 0, "{coverage:?}");
}
