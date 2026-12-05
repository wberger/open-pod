// SPDX-License-Identifier: GPL-3.0-or-later
//! A style's assets and look (`graphics_settings::Style`): which files a race loads and how it
//! draws them.
//!
//! | Style | Files | Renderer | Sky | Flare |
//! |---|---|---|---|---|
//! | Software | BL3, BV3 | PODMMX's tables | as drawn | untextured |
//! | 3dfx | BL4, BV4 | Glide's | extended | BL4's page |
//! | Optimized | both, the richer part each, BL3's sky and panorama (`open_pod_formats::compose`) | Glide's | extended | BL4's page |

use anyhow::Result;
use open_pod_data::{AssetSource, CarEntry, GameData, TrackEntry};
use open_pod_formats::AssetVariant;
use open_pod_formats::car::Car;
use open_pod_formats::track::Track;
use open_pod_menu::Style;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::SkyStyle;

/// The files a style lists its tracks and cars from: Optimized adds BL3/BV3 to BL4/BV4's.
pub(crate) const fn variant(style: Style) -> AssetVariant {
    match style {
        Style::Software => AssetVariant::Software,
        Style::Voodoo | Style::Optimized => AssetVariant::Voodoo,
    }
}

/// How a style turns light into colour.
pub(crate) const fn profile(style: Style) -> RenderProfile {
    match style {
        Style::Software => RenderProfile::Software,
        Style::Voodoo | Style::Optimized => RenderProfile::Glide,
    }
}

/// How a style draws the sky: PODMMX's as drawn; the 3dfx looks without Glide's hard borders.
pub(crate) const fn sky_style(style: Style) -> SkyStyle {
    match style {
        Style::Software => SkyStyle::Original,
        Style::Voodoo | Style::Optimized => SkyStyle::Extended,
    }
}

/// A track of [`variant`]'s list, loaded in the style.
pub(crate) fn load_track<S: AssetSource>(
    data: &GameData<S>,
    style: Style,
    entry: &TrackEntry,
) -> Result<Track> {
    Ok(match style {
        Style::Optimized => data.load_track_optimized(&entry.id)?,
        Style::Software | Style::Voodoo => data.load_track(entry)?,
    })
}

/// A car of [`variant`]'s list, loaded in the style, its shadow faces all flat
/// (`CarModels::flatten_shadows`).
pub(crate) fn load_car<S: AssetSource>(
    data: &GameData<S>,
    style: Style,
    entry: &CarEntry,
) -> Result<Car> {
    let mut car = match style {
        Style::Optimized => data.load_car_optimized(&entry.id)?,
        Style::Software | Style::Voodoo => data.load_car(entry)?,
    };
    car.models.flatten_shadows();
    Ok(car)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::game_data;
    use open_pod_formats::common::Shading;

    /// JAERO's shadow faces, and one of BAKAR's, are Gouraud: drawn solid where every other
    /// car's stipple. The game draws them all flat.
    #[test]
    fn every_shadow_face_is_flat() {
        let Some(data) = game_data() else { return };
        for style in [Style::Software, Style::Voodoo] {
            for entry in data.cars(variant(style)).unwrap() {
                let car = load_car(&data, style, &entry).unwrap();
                let faces = car.models.shadows.iter().flat_map(|mesh| &mesh.faces);
                for face in faces {
                    assert_eq!(face.shading, Shading::Flat, "{style:?} {}", entry.id);
                }
            }
        }
    }

    /// Software is PODMMX's throughout; 3dfx and Optimized Glide's with the extended sky.
    #[test]
    fn each_style_has_its_files_and_look() {
        assert_eq!(
            (
                variant(Style::Software),
                profile(Style::Software),
                sky_style(Style::Software)
            ),
            (
                AssetVariant::Software,
                RenderProfile::Software,
                SkyStyle::Original
            )
        );
        assert_eq!(
            (profile(Style::Voodoo), sky_style(Style::Voodoo)),
            (RenderProfile::Glide, SkyStyle::Extended)
        );
        assert_eq!(
            (
                variant(Style::Optimized),
                profile(Style::Optimized),
                sky_style(Style::Optimized)
            ),
            (
                AssetVariant::Voodoo,
                RenderProfile::Glide,
                SkyStyle::Extended
            )
        );
    }
}
