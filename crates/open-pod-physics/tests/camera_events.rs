// SPDX-License-Identifier: GPL-3.0-or-later
//! The track's camera events: AZTHEC brings the chase camera down under its low roof. Needs the
//! game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_math::Fixed;
use open_pod_physics::{
    Action, BeaconCrossing, Camera, CameraEvent, CameraMode, Car, CrossingDirection, Racer,
    RacerKind, Script, ScriptState, box_extents, rear_pose,
};

/// AZTHEC's script and a car to look at.
fn azthec() -> Option<(Script, Car)> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let tracks = data.tracks(AssetVariant::Voodoo).ok()?;
    let track = data
        .load_track(tracks.iter().find(|t| t.id == "AZTHEC")?)
        .ok()?;
    let cars = data.cars(AssetVariant::Voodoo).ok()?;
    let loaded = data.load_car(cars.iter().find(|c| c.id == "AV1")?).ok()?;
    let car = Car::new(
        &loaded.params,
        &loaded.motor_curve,
        box_extents(&loaded.models),
    );
    Some((Script::new(&track), car))
}

/// The camera events of a crossing's chain.
fn camera_events(script: &Script, beacon: usize, direction: CrossingDirection) -> Vec<CameraEvent> {
    let racer = Racer {
        kind: RacerKind::Human,
        lap: 1,
    };
    let mut state = ScriptState::new(script);
    let crossing = BeaconCrossing { beacon, direction };
    (script.crossing(crossing, racer, &mut state).into_iter())
        .filter_map(|action| match action {
            Action::Camera(event) => Some(event),
            _ => None,
        })
        .collect()
}

#[test]
fn azthec_beacons_cap_and_free_the_camera() {
    let Some((script, _)) = azthec() else {
        eprintln!("POD data not found; skipping");
        return;
    };
    assert_eq!(
        camera_events(&script, 12, CrossingDirection::Forward),
        [CameraEvent::Ceiling(Fixed::ZERO)]
    );
    assert_eq!(
        camera_events(&script, 3, CrossingDirection::Backward),
        [CameraEvent::Free]
    );
    assert_eq!(camera_events(&script, 0, CrossingDirection::Forward), []);
}

/// The ceiling lowers the height and keeps what it was; freeing restores it. A second ceiling keeps
/// the lowered height, as the game does.
#[test]
fn a_ceiling_lowers_the_camera_until_freed() {
    let Some((_, car)) = azthec() else {
        return;
    };
    let mut camera = Camera::behind(&car);
    let (height, distance) = (camera.height(), camera.distance());

    camera.apply(CameraEvent::Ceiling(Fixed::from_int(10)));
    assert_eq!(camera.height(), height);

    camera.apply(CameraEvent::Ceiling(Fixed::ZERO));
    assert_eq!(camera.height(), Fixed::ZERO);
    camera.apply(CameraEvent::Free);
    assert_eq!((camera.height(), camera.distance()), (height, distance));

    camera.apply(CameraEvent::Ceiling(Fixed::ZERO));
    camera.apply(CameraEvent::Ceiling(Fixed::ZERO));
    camera.apply(CameraEvent::Free);
    assert_eq!(camera.height(), Fixed::ZERO);
}

/// `RETRO`'s mirror sits where the bonnet camera does and looks the other way.
#[test]
fn the_mirror_looks_back_from_the_bonnet() {
    let Some((_, car)) = azthec() else {
        return;
    };
    let data = GameData::new(DirSource::new(locate_data_dir(None).expect("data")));
    let tracks = data.tracks(AssetVariant::Voodoo).expect("tracks");
    let track = data
        .load_track(tracks.iter().find(|t| t.id == "AZTHEC").expect("AZTHEC"))
        .expect("track");
    let world =
        open_pod_physics::CollisionWorld::from_track(&track, open_pod_physics::Difficulty::Normal);
    let mut bonnet = Camera::behind(&car);
    bonnet.set_mode(CameraMode::Bonnet, None);
    for _ in 0..200 {
        bonnet.update(&car, &world, Fixed::from_raw(0x444));
    }
    let rear = rear_pose(&car);
    assert_eq!(rear.pos, bonnet.pose.pos);
    assert_eq!(rear.forward, -bonnet.pose.forward);
    assert_eq!(rear.right, -bonnet.pose.right);
    assert_eq!(rear.up, bonnet.pose.up);
}
