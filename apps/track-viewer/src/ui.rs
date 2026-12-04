// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_data::TrackEntry;
use open_pod_formats::track::{Track, TrackDirection};
use open_pod_math::Fixed;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::SkyStyle;
use open_pod_mesh::{LayerKind, TrackScene};
use raylib::prelude::*;

use crate::app_state::AppState;
use crate::input::{KEY_BINDINGS, describe};

const FONT_SIZE: i32 = 18;
const LINE_HEIGHT: i32 = 22;
const MARGIN: i32 = 12;
const PANEL_WIDTH: i32 = 470;
const PANEL_BG: Color = Color::new(0, 0, 0, 160);
const TEXT: Color = Color::RAYWHITE;
const ERROR: Color = Color::new(255, 110, 110, 255);

/// What the 2-D overlay shows about the current track.
pub(crate) enum TrackInfo<'a> {
    Loaded(&'a Track, &'a TrackScene),
    Failed(&'a str),
}

/// Draws the overlay: info panel (optional), status line and key help.
pub(crate) fn draw(
    d: &mut RaylibDrawHandle<'_>,
    entry: &TrackEntry,
    info: &TrackInfo<'_>,
    state: &AppState,
) {
    let height = d.get_screen_height();
    if state.info {
        match info {
            TrackInfo::Loaded(track, scene) => {
                draw_panel(d, &info_lines(entry, track, scene, state));
            }
            TrackInfo::Failed(message) => {
                d.draw_text(
                    &format!("{}: {message}", entry.path()),
                    MARGIN,
                    MARGIN,
                    FONT_SIZE,
                    ERROR,
                );
            }
        }
    }
    let help = help_lines();
    let bottom = height - help.len() as i32 * LINE_HEIGHT;
    d.draw_text(
        &status_line(state),
        MARGIN,
        bottom - LINE_HEIGHT,
        FONT_SIZE,
        TEXT,
    );
    for (i, line) in help.iter().enumerate() {
        d.draw_text(
            line,
            MARGIN,
            bottom + i as i32 * LINE_HEIGHT,
            FONT_SIZE - 2,
            Color::LIGHTGRAY,
        );
    }
}

fn draw_panel(d: &mut RaylibDrawHandle<'_>, lines: &[String]) {
    let panel_height = lines.len() as i32 * LINE_HEIGHT + MARGIN;
    d.draw_rectangle(MARGIN / 2, MARGIN / 2, PANEL_WIDTH, panel_height, PANEL_BG);
    for (i, line) in lines.iter().enumerate() {
        d.draw_text(
            line,
            MARGIN,
            MARGIN + i as i32 * LINE_HEIGHT,
            FONT_SIZE,
            TEXT,
        );
    }
}

/// Text lines of the info panel.
fn info_lines(
    entry: &TrackEntry,
    track: &Track,
    scene: &TrackScene,
    state: &AppState,
) -> Vec<String> {
    let route = &track.route;
    let (models, placements) = track.environment.as_ref().map_or((0, 0), |e| {
        (e.descriptors.len(), e.all_placements().count())
    });
    let direction = track.direction(state.direction);
    let mut lines = vec![
        format!("{}   [{}]", entry.id, entry.path()),
        format!(
            "Route     {} sectors, {} triangles, {} texture pages",
            route.sectors.len(),
            scene.triangle_count(LayerKind::Road) + scene.triangle_count(LayerKind::Mirror),
            route.textures.page_count()
        ),
        format!(
            "Decor     {models} models, {placements} placed, {} triangles",
            scene.triangle_count(LayerKind::Decoration)
        ),
        format!(
            "Light     ambient {}, {} light sources",
            track
                .lighting
                .as_ref()
                .map_or_else(|| "-".to_owned(), |l| l.object_ambient.to_string()),
            track
                .lighting
                .as_ref()
                .map_or(0, |l| l.sectors.iter().map(Vec::len).sum::<usize>())
        ),
        format!(
            "Sky       {}, panorama {}, sun {}; file fog from {}",
            match &scene.sky.plane {
                Some(p) if p.centred => "centred",
                Some(_) => "world-mapped",
                None => "none",
            },
            if scene.sky.panorama.is_some() {
                "on"
            } else {
                "off"
            },
            if scene.sky.sun.is_some() { "yes" } else { "no" },
            fog(track.world.fog_distance)
        ),
        format!(
            "Animated  {} objects, {} face groups",
            scene.animated_objects.len(),
            scene.animated_faces.len()
        ),
        format!(
            "{}  lap ref min {} avg {}",
            if state.direction == TrackDirection::Mirrored && track.reverse.is_some() {
                "Reverse"
            } else {
                "Forward"
            },
            lap_time(direction.lap_times.lap_min),
            lap_time(direction.lap_times.lap_avg)
        ),
    ];
    let beacons = direction.beacons.as_ref();
    lines.push(format!(
        "Grid      {} slots, {} beacons, {} lap sectors",
        direction.grid.len(),
        beacons.map_or(0, |b| b.beacons.len()),
        beacons.map_or(0, |b| b.sector_starts.len())
    ));
    let level = state
        .difficulty
        .min(direction.difficulties.len().saturating_sub(1));
    if let Some(difficulty) = direction.difficulties.get(level) {
        let (sections, trails) = difficulty.driving_lines.as_ref().map_or((0, 0), |l| {
            (
                l.sections.len(),
                l.sections.iter().map(Vec::len).sum::<usize>(),
            )
        });
        lines.push(format!(
            "AI lines  {}: {sections} sections, {trails} lines",
            difficulty.name
        ));
    }
    lines.push(format!(
        "Repair    {} zones{}",
        track.repair_zones.len(),
        track
            .repair_time
            .map(|t| format!(", {:.1} s", t.to_f32()))
            .unwrap_or_default()
    ));
    let p = state.camera.position;
    lines.push(format!("Camera    {:.0} {:.0} {:.0}", p.x, p.y, p.z));
    lines
}

/// `m:ss.cc` of a time in seconds.
fn lap_time(time: Option<Fixed>) -> String {
    time.map_or_else(
        || "-".to_owned(),
        |t| {
            let centis = (t.to_f64() * 100.0).round() as i64;
            format!(
                "{}:{:02}.{:02}",
                centis / 6000,
                centis / 100 % 60,
                centis % 100
            )
        },
    )
}

/// The fog start; `i32::MAX` (shipped on most tracks) means no fog.
fn fog(distance: Fixed) -> String {
    if distance == Fixed::from_raw(i32::MAX) {
        "never".to_owned()
    } else {
        format!("{:.0}", distance.to_f32())
    }
}

fn status_line(state: &AppState) -> String {
    let on_off = |b: bool| if b { "on" } else { "off" };
    let s = &state.show;
    format!(
        "{} | difficulty {} | {} | {} | road {} decor {} sky {} grid {} beacons {} AI lines {} repair {} | anim {} game view {} wireframe {}",
        match state.direction {
            TrackDirection::Forward => "forward",
            TrackDirection::Mirrored => "reverse",
        },
        ["easy", "medium", "hard"][state.difficulty.min(2)],
        match state.profile {
            RenderProfile::Software => "MMX look",
            RenderProfile::Glide => "3dfx look",
        },
        match state.sky_style {
            SkyStyle::Original => "game sky",
            SkyStyle::Extended => "extended sky",
        },
        on_off(s.road),
        on_off(s.decorations),
        on_off(s.sky),
        on_off(s.grid),
        on_off(s.beacons),
        on_off(s.driving_lines),
        on_off(s.repair_zones),
        on_off(state.animate),
        on_off(state.game_view),
        on_off(state.wireframe)
    )
}

/// Bindings per help line, so the help fits a 1280-pixel window.
const BINDINGS_PER_LINE: usize = 8;

/// The key help: the bindings, then the camera controls.
fn help_lines() -> Vec<String> {
    let mut lines: Vec<String> = KEY_BINDINGS
        .chunks(BINDINGS_PER_LINE)
        .map(|chunk| {
            chunk
                .iter()
                .map(|&(_, key, command)| format!("{key}: {}", describe(command)))
                .collect::<Vec<_>>()
                .join("  ")
        })
        .collect();
    if let Some(last) = lines.last_mut() {
        last.push_str("  |  WASD QE move (Shift fast, Ctrl slow), drag look, wheel forward");
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lap_times_are_minutes_seconds_hundredths() {
        assert_eq!(lap_time(Some(Fixed::from_f32(30.0))), "0:30.00");
        assert_eq!(lap_time(Some(Fixed::from_f32(69.75))), "1:09.75");
        assert_eq!(lap_time(None), "-");
    }

    #[test]
    fn fog_max_means_never() {
        assert_eq!(fog(Fixed::from_raw(i32::MAX)), "never");
        assert_eq!(fog(Fixed::from_f32(250.0)), "250");
    }

    #[test]
    fn help_mentions_every_binding() {
        let help = help_lines().join(" ");
        for (_, key, _) in KEY_BINDINGS {
            assert!(help.contains(key));
        }
    }
}
