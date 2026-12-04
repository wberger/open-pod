// SPDX-License-Identifier: GPL-3.0-or-later
//! The light of a car: computed per vertex, every tick, as the car moves.

use glam::Vec3;
use open_pod_formats::track::Track;

use crate::coords;
use crate::light_source::LightSource;

/// Weight of the highlight: `max(0, −r·dir) · 5000 >> 16`, unit vectors in 16.16.
const HIGHLIGHT_WEIGHT: f32 = 5000.0;

/// Which of the game's two light routines applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightMode {
    /// Ambient, a highlight from the track's light direction, and local lights.
    Open,
    /// Between the tunnel beacons: only local lights, or a low level without any.
    Tunnel,
}

/// A point on the car being lit, in world space (renderer axes).
#[derive(Clone, Copy, Debug)]
pub struct LitPoint {
    /// Position.
    pub position: Vec3,
    /// Unit normal.
    pub normal: Vec3,
}

/// The track's lights as they reach a car.
#[derive(Clone, Debug)]
pub struct CarLighting {
    ambient: i32,
    /// Direction the light travels, unit length.
    direction: Vec3,
    tunnel_level: i32,
    /// Light sources per sector.
    sectors: Vec<Vec<LightSource>>,
    /// The sectors whose lights reach a sector: itself and its visibility list.
    reach: Vec<Vec<usize>>,
}

impl CarLighting {
    /// Reads a track's lights.
    #[must_use]
    pub fn new(track: &Track) -> Self {
        let lighting = track.lighting.as_ref();
        let sectors = lighting.map_or_else(Vec::new, |l| {
            l.sectors
                .iter()
                .map(|list| list.iter().map(LightSource::new).collect())
                .collect()
        });
        let reach = track
            .visibility
            .iter()
            .enumerate()
            .map(|(sector, visible)| {
                let mut list = vec![sector];
                list.extend(visible);
                list
            })
            .collect();
        Self {
            ambient: lighting.map_or(0, |l| l.object_ambient),
            direction: lighting.map_or(Vec3::ZERO, |l| {
                coords::to_render(l.direction).normalize_or_zero()
            }),
            tunnel_level: lighting.map_or(0, |l| l.object_tunnel),
            sectors,
            reach,
        }
    }

    /// The local lights of `sector` to use at any point of a car there.
    #[must_use]
    pub fn sources(&self, sector: Option<usize>) -> Vec<LightSource> {
        sector
            .and_then(|s| self.reach.get(s))
            .into_iter()
            .flatten()
            .filter_map(|&s| self.sectors.get(s))
            .flatten()
            .copied()
            .collect()
    }

    /// The light index at a point. `view` is the camera's unit view direction; the highlight is the
    /// view reflected about the normal against the light direction.
    #[must_use]
    pub fn index(
        &self,
        mode: LightMode,
        sources: &[LightSource],
        point: LitPoint,
        view: Vec3,
    ) -> i32 {
        let local: i32 = sources.iter().map(|s| s.index_at(point.position)).sum();
        match mode {
            LightMode::Tunnel => {
                if local == 0 {
                    self.tunnel_level
                } else {
                    local
                }
            }
            LightMode::Open => {
                let reflected = view - point.normal * (2.0 * point.normal.dot(view));
                let facing = (-reflected.dot(self.direction)).max(0.0);
                self.ambient + (facing * HIGHLIGHT_WEIGHT) as i32 + local
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lighting() -> CarLighting {
        CarLighting {
            ambient: 5000,
            direction: Vec3::NEG_Y,
            tunnel_level: 1000,
            sectors: Vec::new(),
            reach: Vec::new(),
        }
    }

    fn up_at_origin() -> LitPoint {
        LitPoint {
            position: Vec3::ZERO,
            normal: Vec3::Y,
        }
    }

    #[test]
    fn a_tunnel_without_lights_gives_its_low_level() {
        let index = lighting().index(LightMode::Tunnel, &[], up_at_origin(), Vec3::X);
        assert_eq!(index, 1000);
    }

    #[test]
    fn in_the_open_the_highlight_follows_the_view() {
        let light = lighting();
        // Looking along the surface, the reflection misses the light: ambient alone.
        let along = light.index(LightMode::Open, &[], up_at_origin(), Vec3::X);
        assert_eq!(along, 5000);
        // Looking straight down, it is reflected straight back up, into the light.
        let down = light.index(LightMode::Open, &[], up_at_origin(), Vec3::NEG_Y);
        assert_eq!(down, 10000);
    }
}
