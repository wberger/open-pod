// SPDX-License-Identifier: GPL-3.0-or-later
//! Builds the scene of every shipped track (skipped when the game data is absent).

use glam::Vec3;
use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::AssetVariant;
use open_pod_formats::track::TrackDirection;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::{LayerKind, MarkerKind, SignTiming, TrackMarkers, TrackScene};

#[test]
fn every_track_builds_a_plausible_scene() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for variant in [AssetVariant::Software, AssetVariant::Voodoo] {
        for entry in data.tracks(variant).unwrap() {
            let id = &entry.id;
            let track = data.load_track(&entry).unwrap();
            let scene = TrackScene::from_track(&track, RenderProfile::Software);

            // Faces without the visible bit are not drawn.
            let faces = track
                .route
                .sectors
                .iter()
                .flat_map(|s| &s.mesh.faces)
                .filter(|f| f.property.is_visible())
                .count();
            // Texture-animated faces live in their own meshes, not in the road layer.
            let animated: usize = scene
                .animated_faces
                .iter()
                .map(|a| a.variants[0].triangle_count())
                .sum();
            let road = scene.triangle_count(LayerKind::Road) + animated;
            assert!(road >= faces, "{id}: {road} triangles for {faces} faces");
            for faces in &scene.animated_faces {
                let n = faces.variants[0].vertex_count();
                assert!(faces.variants.iter().all(|v| v.vertex_count() == n), "{id}");
            }
            assert_eq!(scene.layers[0].kind, LayerKind::Road);

            // Placed decorations must lie within the track's extent; a wrong placement
            // convention would scatter them far outside.
            let roads = || scene.layers.iter().filter(|l| l.kind == LayerKind::Road);
            let (lo, hi) = roads()
                .filter_map(|l| l.mesh.bounds(glam::Mat4::IDENTITY))
                .reduce(|(lo, hi), (l, h)| (lo.min(l), hi.max(h)))
                .unwrap();
            let margin = Vec3::splat(50.0);
            for layer in scene
                .layers
                .iter()
                .filter(|l| l.kind == LayerKind::Decoration)
            {
                let (dlo, dhi) = layer.mesh.bounds(glam::Mat4::IDENTITY).unwrap();
                assert!(
                    dlo.cmpge(lo - margin).all() && dhi.cmple(hi + margin).all(),
                    "{id}: decoration outside the track"
                );
            }

            // Animated objects, posed at any frame, stay inside the track as well.
            for object in &scene.animated_objects {
                for frame in [0, object.poses.len() / 2] {
                    let Some((olo, ohi)) = object.mesh.bounds(object.poses[frame]) else {
                        continue;
                    };
                    assert!(
                        olo.cmpge(lo - margin).all() && ohi.cmple(hi + margin).all(),
                        "{id}: animated object outside the track ({olo} {ohi})"
                    );
                }
            }

            // Colour-keyed faces carry the alpha flag; all other corners are opaque.
            let keyed_faces: usize = track
                .route
                .sectors
                .iter()
                .flat_map(|s| &s.mesh.faces)
                .filter(|f| f.property.is_transparent())
                .count();
            let flagged = roads()
                .flat_map(|l| &l.mesh.colors)
                .chain(
                    scene
                        .animated_faces
                        .iter()
                        .flat_map(|a| &a.variants[0].colors),
                )
                .filter(|c| c[3] == 0)
                .count();
            assert_eq!(flagged > 0, keyed_faces > 0, "{id}");

            for way in [TrackDirection::Forward, TrackDirection::Mirrored] {
                let markers = TrackMarkers::new(&track, track.direction(way), 0);
                let start = markers.start.expect("every track has a grid");
                assert!(start.position.cmpge(lo - margin).all(), "{id}");
                assert!(start.position.cmple(hi + margin).all(), "{id}");
                if id != "TEST" {
                    assert!(
                        markers.sets.iter().any(|s| s.kind == MarkerKind::Beacons),
                        "{id}"
                    );
                }
            }
        }
    }
}

#[test]
fn animations_and_sky_match_the_data() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let tracks = data.tracks(AssetVariant::Software).unwrap();
    let scene = |id: &str| {
        let entry = tracks.iter().find(|t| t.id == id).unwrap();
        TrackScene::from_track(&data.load_track(entry).unwrap(), RenderProfile::Software)
    };
    // FACTORY: gruplane (4 objects) + 2 shells; the wrong-way sign is left out.
    let factory = scene("FACTORY");
    assert_eq!(factory.animated_objects.len(), 6);
    assert!(factory.animated_objects.iter().all(|o| o.atlas == 0));
    assert!(
        factory
            .animated_objects
            .iter()
            .any(|o| o.poses.len() == 900)
    );
    // CANYON: centred sky with sun; ALDERON: world-mapped sky, panorama on.
    let canyon = scene("CANYON");
    assert!(canyon.sky.plane.as_ref().unwrap().centred && canyon.sky.sun.is_some());
    let alderon = scene("ALDERON");
    assert!(!alderon.sky.plane.as_ref().unwrap().centred && alderon.sky.sun.is_none());
    assert!(alderon.sky.panorama.is_some());
    // CANYON's 2 texture animations drive faces of sectors 24, 25, 27 and 39: one group per
    // animation and sector, drawn with it as the game draws them with the sector's mesh.
    let sectors: Vec<usize> = scene("CANYON")
        .animated_faces
        .iter()
        .map(|f| f.sector)
        .collect();
    assert_eq!(sectors.len(), 2 * 4, "{sectors:?}");
    assert!(sectors.iter().all(|s| [24, 25, 27, 39].contains(s)));
    // The game shows black where nothing is drawn, whatever bgColor says (POMPEII: 7).
    assert_eq!(scene("POMPEII").sky.clear, [0, 0, 0, 255]);
}

/// A track with its textures and the 3dfx-only `mirror` values blanked, for comparing BL3
/// with BL4.
fn without_textures(mut track: open_pod_formats::track::Track) -> open_pod_formats::track::Track {
    let blank = |c: &mut open_pod_formats::common::TextureChapter| {
        c.pages.clear();
        c.regions.clear();
        c.page_size = 0;
        c.format = open_pod_formats::common::ColorFormat::Rgb565;
    };
    blank(&mut track.route.textures);
    blank(&mut track.background.textures);
    // The reference part times past a track's sectors are leftovers: ALDERON's BL4 `.tim` keeps a
    // fourth. Only the track's sectors are read.
    for direction in std::iter::once(&mut track.forward).chain(track.reverse.as_mut()) {
        direction.lap_times.part_avg = None;
    }
    blank(&mut track.sky.textures);
    track.sky.flare = None;
    if let Some(env) = &mut track.environment {
        for d in &mut env.descriptors {
            blank(&mut d.textures);
        }
    }
    // Editor leftovers that differ at random: the `unknown` dwords and a triangle's fourth UV.
    let clean = |mesh: &mut open_pod_formats::common::Mesh| {
        for f in &mut mesh.faces {
            f.mirror = None;
            f.unknown = [0; 4];
            if let (
                open_pod_formats::common::FaceIndices::Tri(_),
                open_pod_formats::common::FaceFill::Texture { uv, .. },
            ) = (&f.indices, &mut f.fill)
            {
                uv[3] = [0, 0];
            }
        }
    };
    for s in &mut track.route.sectors {
        clean(&mut s.mesh);
    }
    if let Some(env) = &mut track.environment {
        for d in &mut env.descriptors {
            clean(&mut d.decor.mesh);
        }
    }
    if let Some(anims) = &mut track.animations {
        for t in anims.files.iter_mut().flat_map(|f| &mut f.tracks) {
            t.objects.iter_mut().for_each(clean);
        }
    }
    track
}

/// Tracks whose BL4 file is a slightly newer edit than the BL3 one ("BL4 differences"): face fills
/// and properties, visibility, and on SKYRACE fog and panorama.
const REEDITED_IN_BL4: [&str; 5] = ["LOON", "PLANT21", "SEWER", "SKYRACE", "SPIN"];

#[test]
fn bl3_and_bl4_differ_only_in_textures() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let bl4 = data.tracks(AssetVariant::Voodoo).unwrap();
    for entry in data.tracks(AssetVariant::Software).unwrap() {
        let id = entry.id.as_str();
        let other = bl4.iter().find(|t| t.id == id).unwrap();
        let a = data.load_track(&entry).unwrap();
        let b = data.load_track(other).unwrap();
        // Only BL4 carries the 128² RGB565 lens-flare page.
        assert!(a.sky.flare.is_none(), "{id}");
        assert_eq!(
            b.sky.flare.as_ref().map(Vec::len),
            Some(128 * 128 * 2),
            "{id}"
        );
        let a = without_textures(a);
        let b = without_textures(b);

        if !REEDITED_IN_BL4.contains(&id) {
            assert_eq!(a, b, "{id}");
            continue;
        }

        // Re-edited tracks keep their geometry (vertex light and normals differ in a few
        // places on LOON and SKYRACE).
        assert_eq!(a.route.sectors.len(), b.route.sectors.len(), "{id}");
        for (p, q) in a.route.sectors.iter().zip(&b.route.sectors) {
            assert_eq!(p.mesh.vertices, q.mesh.vertices, "{id}");
            let corners = |m: &open_pod_formats::common::Mesh| {
                m.faces.iter().map(|f| f.indices).collect::<Vec<_>>()
            };
            assert_eq!(corners(&p.mesh), corners(&q.mesh), "{id}");
        }
    }
}

#[test]
fn mirror_faces_leave_the_road_only_in_the_glide_profile() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let entry = data
        .tracks(AssetVariant::Voodoo)
        .unwrap()
        .into_iter()
        .find(|e| e.id == "PLANT21")
        .unwrap();
    let track = data.load_track(&entry).unwrap();

    let software = TrackScene::from_track(&track, RenderProfile::Software);
    let glide = TrackScene::from_track(&track, RenderProfile::Glide);

    // PLANT21's floor: 16 triangles of sector 2.
    assert_eq!(software.triangle_count(LayerKind::Mirror), 0);
    assert_eq!(glide.triangle_count(LayerKind::Mirror), 16);
    assert_eq!(
        glide.triangle_count(LayerKind::Road) + 16,
        software.triangle_count(LayerKind::Road)
    );
}

/// ROAD70's propeller (`Helice.ani`) names the chapter `SEWER`, which ROAD70 lacks: the 3dfx build
/// draws it flat white. Its restart lies past its last frame, so it plays once and vanishes. Every
/// other animation of every track loops.
#[test]
fn road70_propeller_is_white() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for entry in data.tracks(AssetVariant::Voodoo).unwrap() {
        let track = data.load_track(&entry).unwrap();
        let scene = TrackScene::from_track(&track, RenderProfile::Glide);
        let Some(animations) = track.animations.as_ref() else {
            continue;
        };
        // Every part of every placed animation except the wrong-way sign.
        let files = || {
            animations
                .placements
                .iter()
                .flatten()
                .map(|p| &animations.files[p.descriptor])
                .filter(|f| f.file != "wrongway.ani")
        };
        let parts = |f: &open_pod_formats::track::AnimationFile| -> usize {
            f.tracks.iter().map(|t| t.objects.len()).sum()
        };
        assert_eq!(
            scene.animated_objects.len(),
            files().map(parts).sum::<usize>(),
            "{}",
            entry.id
        );

        // Each part names its placement, counted over the lists in order.
        let placements: Vec<_> = animations.placements.iter().flatten().collect();
        let propeller: Vec<_> = scene
            .animated_objects
            .iter()
            .filter(|o| {
                let file = &animations.files[placements[o.placement].descriptor].file;
                file.eq_ignore_ascii_case("Helice.ani")
            })
            .collect();
        // Drawn with the sector of their list: ROAD70's propeller with 67.
        let sectors = track.route.sectors.len();
        assert!(
            scene
                .animated_objects
                .iter()
                .all(|o| o.sector.is_none_or(|s| s < sectors))
        );
        if entry.id == "ROAD70" {
            assert!(propeller.iter().all(|o| o.sector == Some(67)));
            assert_eq!(propeller.len(), 2);
            for part in propeller {
                // The plain colour, halved for the shader, without light.
                const PLAIN_WHITE: [u8; 4] = [128, 128, 128, open_pod_mesh::UNLIT_ALPHA];
                assert!(part.mesh.colors.iter().all(|&c| c == PLAIN_WHITE));
            }
        }
    }
}

/// The game draws a sector's road and decorations only from the sectors that see it, so every layer
/// belongs to one sector and stays within its box.
#[test]
fn layers_belong_to_the_sector_the_game_draws_them_with() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for entry in data.tracks(AssetVariant::Voodoo).unwrap() {
        let track = data.load_track(&entry).unwrap();
        let scene = TrackScene::from_track(&track, RenderProfile::Glide);
        let sectors = &track.route.sectors;

        for layer in scene
            .layers
            .iter()
            .filter(|l| l.kind != LayerKind::Decoration)
        {
            let sector = &sectors[layer.sector];
            let (a, b) = (
                open_pod_mesh::coords::to_render(sector.bbox_min),
                open_pod_mesh::coords::to_render(sector.bbox_max),
            );
            let (lo, hi) = layer.mesh.bounds(glam::Mat4::IDENTITY).unwrap();
            let slack = Vec3::splat(0.01);
            assert!(
                lo.cmpge(a.min(b) - slack).all() && hi.cmple(a.max(b) + slack).all(),
                "{}: sector {} outside its box",
                entry.id,
                layer.sector
            );
        }

        // Seen from a sector: itself and its visibility list.
        for (viewed, visible) in track.visibility.iter().enumerate() {
            for s in 0..sectors.len() {
                assert_eq!(
                    scene.draws(viewed, s),
                    s == viewed || visible.contains(&s),
                    "{}: sector {s} from {viewed}",
                    entry.id
                );
            }
        }
    }
}

/// Every track has the wrong-way sign: 8 textured parts over 99 frames at 32 a second, looping 30
/// to 69.
#[test]
fn every_track_has_the_wrong_way_sign() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for entry in data.tracks(AssetVariant::Voodoo).unwrap() {
        let track = data.load_track(&entry).unwrap();
        let scene = TrackScene::from_track(&track, RenderProfile::Glide);
        let sign = scene.wrong_way.as_ref().expect(&entry.id);
        assert_eq!(
            sign.timing,
            SignTiming {
                frames_per_second: 32,
                loop_start: 30,
                loop_end: 69,
                last: 98,
            },
            "{}",
            entry.id
        );
        assert_eq!(sign.parts.len(), 8, "{}", entry.id);
        for part in &sign.parts {
            assert_eq!(part.poses.len(), 99, "{}", entry.id);
            assert!(part.mesh.triangle_count() > 0, "{}", entry.id);
        }
    }
}

/// Every object's corners line up with its vertices, so it can be relit as the view moves.
#[test]
fn every_object_can_be_relit() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return;
    };
    let data = GameData::new(DirSource::new(root));
    for entry in data.tracks(AssetVariant::Voodoo).unwrap() {
        let id = &entry.id;
        let track = data.load_track(&entry).unwrap();
        let scene = TrackScene::from_track(&track, RenderProfile::Glide);
        let relit = |lit: &open_pod_mesh::ViewLit, mesh: &open_pod_mesh::TriMesh| {
            let colors = lit.colors(mesh, glam::Mat4::IDENTITY, scene.object_light, Vec3::X);
            assert_eq!(colors.len(), mesh.vertex_count(), "{id}");
        };
        for layer in &scene.layers {
            if let Some(lit) = &layer.lit {
                relit(lit, &layer.mesh);
            }
        }
        for object in &scene.movable_objects {
            relit(&object.lit, &object.mesh);
        }
        for object in &scene.animated_objects {
            relit(&object.lit, &object.mesh);
        }
    }
}
