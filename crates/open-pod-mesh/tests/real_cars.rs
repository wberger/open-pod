// SPDX-License-Identifier: GPL-3.0-or-later
//! Builds the scene of every shipped car (skipped when the game data is absent).

use open_pod_data::{CarEntry, DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::common::FaceFill;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{Detail, PartKind, STIPPLE_ALPHA, SceneOptions, TextureAtlas, VehicleScene};

#[test]
fn every_car_builds_a_plausible_scene() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
        for entry in data.cars(variant).unwrap() {
            let car = data.load_car(&entry).unwrap();
            let scene = VehicleScene::from_car(&car, RenderProfile::Software);
            assert_eq!(
                scene.atlas.page_count(),
                car.models.textures.as_ref().unwrap().page_count()
            );

            let options = SceneOptions::default();
            let triangles: usize = scene
                .visible(&options)
                .map(|p| p.mesh.triangle_count())
                .sum();
            assert!(triangles > 50, "{}: only {triangles} triangles", entry.id);

            // A car is a few metres long (SABER is the longest at 8.2), about two wide and above the ground plane.
            let (lo, hi) = scene.bounds(&options).unwrap();
            let size = hi - lo;
            assert!(
                (2.0..10.0).contains(&size.x),
                "{}: length {}",
                entry.id,
                size.x
            );
            assert!(
                (1.0..5.0).contains(&size.z),
                "{}: width {}",
                entry.id,
                size.z
            );

            // The car stands on its wheels: the body stays above the ground they touch (the
            // shadow plane) and the wheel meshes reach down to it.
            let ground = scene
                .visible(&options)
                .find(|p| matches!(p.kind, PartKind::Shadow { .. }))
                .map(|p| p.transform.w_axis.y)
                .unwrap();
            let lowest = |wheels: bool| {
                scene
                    .visible(&options)
                    .filter(|p| matches!(p.kind, PartKind::Wheel(_)) == wheels)
                    .filter(|p| !matches!(p.kind, PartKind::Shadow { .. }))
                    .filter_map(|p| p.mesh.bounds(p.transform))
                    .map(|(lo, _)| lo.y)
                    .fold(f32::INFINITY, f32::min)
            };
            let (wheels, body) = (lowest(true), lowest(false));
            assert!(
                body > ground && wheels - ground < 0.3,
                "{}: ground {ground}, wheels {wheels}, body {body}",
                entry.id
            );

            for detail in [Detail::Lod1, Detail::Lod2] {
                assert!(
                    scene
                        .parts
                        .iter()
                        .any(|p| p.kind == PartKind::Lod(detail) && !p.mesh.is_empty())
                );
            }
            assert!(
                scene
                    .parts
                    .iter()
                    .all(|p| u16::try_from(p.mesh.vertex_count()).is_ok())
            );
        }
    }
}

/// ALIEN's wheel side faces are squares around a round tyre picture. Their corner texel is
/// black (palette index 0 / RGB565 `0x0000`) and must stay opaque: the faces do not set the
/// "transparent" bit. Hitting black in BV4 also pins down its 256-texel UV space.
#[test]
fn wheel_cap_corners_are_opaque_black_in_both_variants() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
        let car = data
            .load_car(&CarEntry {
                id: "ALIEN".into(),
                variant,
            })
            .unwrap();
        let atlas = TextureAtlas::from_chapter(car.models.textures.as_ref());
        let caps: Vec<_> = car.models.wheels[0]
            .mesh
            .faces
            .iter()
            .filter_map(|f| match f.fill {
                FaceFill::Texture { page, uv } => Some((page, uv)),
                FaceFill::Color(_) => None,
            })
            .collect();
        assert_eq!(caps.len(), 2, "{variant:?}");
        for (page, uv) in caps {
            let corner = [
                uv.iter().map(|t| t[0]).min().unwrap(),
                uv.iter().map(|t| t[1]).min().unwrap(),
            ];
            let at = atlas.uv(page as usize, corner).unwrap();
            let image = atlas.image();
            let texel = image.get(
                (at.x * image.width() as f32) as usize,
                (at.y * image.height() as f32) as usize,
            );
            assert_eq!(texel, [0, 0, 0, 255], "{variant:?}: corner {corner:?}");
        }
    }
}

/// PODMMX clears the colour of shadow faces, so all flat ones are stippled: every shadow of
/// FRAZER (`0x100800` in the file), as the reference recording shows, but JAERO's Gouraud ones
/// are not.
#[test]
fn flat_shadow_faces_are_stippled_whatever_their_colour() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let stippled_share = |id: &str| {
        let car = data
            .load_car(&CarEntry {
                id: id.into(),
                variant: AssetVariant::Software,
            })
            .unwrap();
        let scene = VehicleScene::from_car(&car, RenderProfile::Software);
        let corners: Vec<_> = scene
            .parts
            .iter()
            .filter(|p| matches!(p.kind, PartKind::Shadow { .. }))
            .flat_map(|p| &p.mesh.colors)
            .collect();
        let stippled = corners.iter().filter(|c| c[3] == STIPPLE_ALPHA).count();
        stippled as f32 / corners.len() as f32
    };
    assert_eq!(stippled_share("FRAZER"), 1.0);
    assert_eq!(stippled_share("ALIEN"), 1.0);
    assert_eq!(stippled_share("JAERO"), 0.0);
}

/// Chromed, every car keeps its own pages before the chrome page, and each chromed corner is
/// a vertex of its built part, where that vertex stands.
#[test]
fn every_car_chromes_its_textured_corners() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
        let page = data.load_chrome(variant).unwrap();
        for entry in data.cars(variant).unwrap() {
            let car = data.load_car(&entry).unwrap();
            let scene = VehicleScene::from_car_chromed(&car, RenderProfile::Glide, &page);
            let pages = car.models.textures.as_ref().unwrap().page_count();
            let chrome = scene.chrome.as_ref().expect("chrome");
            assert_eq!(chrome.page, pages, "{}", entry.id);
            let mut chromed = 0;
            for (kind, corners) in &chrome.parts {
                let part = scene.parts.iter().find(|p| p.kind == *kind).unwrap();
                for corner in corners {
                    assert_eq!(part.mesh.positions[corner.vertex], corner.position);
                }
                chromed += corners.len();
            }
            assert!(chromed > 0, "{}: nothing chromed", entry.id);
        }
    }
}

/// Welded (`MeltTab`), a vertex of every car's chassis meshes has the normal of the first
/// vertex at its place, and welding again changes nothing.
#[test]
fn welded_chassis_vertices_share_their_normals() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for entry in data.cars(AssetVariant::Voodoo).unwrap() {
        let mut car = data.load_car(&entry).unwrap();
        open_pod_mesh::chrome::melt_normals(&mut car.models);
        let welded = car.models.clone();
        open_pod_mesh::chrome::melt_normals(&mut car.models);
        assert_eq!(car.models, welded, "{}", entry.id);

        let points: Vec<_> = welded
            .chassis
            .iter()
            .flatten()
            .flat_map(|part| part.mesh.vertices.iter().zip(&part.mesh.vertex_normals))
            .collect();
        let (first, normal) = points[0];
        for (place, other) in &points {
            if *place == first {
                assert_eq!(*other, normal, "{}", entry.id);
            }
        }
    }
}
