// SPDX-License-Identifier: GPL-3.0-or-later
//! Track light sources (`.lum` lists) and their contribution to a light index.
//!
//! The game sums the evaluators of all lights in a list. At load each light gets the evaluator
//! for its shape and diffusion, with `1/r²` (+0x20), `tan²θ` (+0x28) and
//! `1/(r²·tan²θ)` (+0x30). The formulas below were transcribed from the nine evaluators.
//!
//! In light-local terms, with `d = p − position` and the light's rows as axes: `x = row0·d`,
//! `y = row1·d`, `a = row2·d` (the beam axis), `I` = raw 16.16 intensity:
//!
//! | Shape | inside when | none | linear | square |
//! |---|---|---|---|---|
//! | sphere | `q = |d|²/r² < 1` | `I` | `I·(1 − 1.5q + 0.5q²)` | `I·(1 − q)` |
//! | cylinder | `q = (x²+y²)/r² < 1` | `I` | as sphere | as sphere |
//! | cone | `0 < a < r` and `w = a²tan²θ − x² − y² > 0` | `I·w/(r²tan²θ)` | `… · (1 − a/r)` | `… · (1 − a²/r²)` |
//!
//! Everything is evaluated in renderer space; the dot products are the same in both.

use glam::Vec3;
use open_pod_formats::common::{Light, LightDiffusion, LightKind};

use crate::coords;

/// A light prepared for evaluation in renderer space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSource {
    kind: LightKind,
    diffusion: LightDiffusion,
    position: Vec3,
    /// The light's X, Y and Z axes (rows of its matrix); Z is the beam axis.
    axes: [Vec3; 3],
    radius: f32,
    /// Raw 16.16 value; it is added to the light index as is.
    intensity: f32,
    tan2: f32,
}

impl LightSource {
    /// Prepares a parsed light.
    pub fn new(light: &Light) -> Self {
        let tan = light.angle.to_f32().tan();
        Self {
            kind: light.kind,
            diffusion: light.diffusion,
            position: coords::to_render(light.position),
            axes: light.rotation.rows.map(coords::to_render),
            radius: light.radius.to_f32(),
            intensity: light.intensity.raw() as f32,
            tan2: tan * tan,
        }
    }

    /// The light-index contribution at `point` (renderer space), rounded like the game.
    pub fn index_at(&self, point: Vec3) -> i32 {
        let d = point - self.position;
        let r2 = self.radius * self.radius;
        if r2 <= 0.0 {
            return 0;
        }
        let [x, y, a] = self.axes.map(|axis| axis.dot(d));
        let factor = match self.kind {
            LightKind::Sphere => falloff(d.length_squared() / r2, self.diffusion),
            LightKind::Cylinder => falloff((x * x + y * y) / r2, self.diffusion),
            LightKind::Cone => self.cone(x, y, a, r2),
            LightKind::Unknown(_) => None,
        };
        factor.map_or(0, |f| (self.intensity * f).round() as i32)
    }

    fn cone(&self, x: f32, y: f32, a: f32, r2: f32) -> Option<f32> {
        if a <= 0.0 || a >= self.radius || self.tan2 <= 0.0 {
            return None;
        }
        let w = a * a * self.tan2 - x * x - y * y;
        if w <= 0.0 {
            return None;
        }
        let base = w / (r2 * self.tan2);
        Some(match self.diffusion {
            LightDiffusion::None | LightDiffusion::Unknown(_) => base,
            LightDiffusion::Linear => base * (1.0 - a / self.radius),
            LightDiffusion::Square => base * (1.0 - a * a / r2),
        })
    }
}

/// Sphere and cylinder fall-off for `q = distance² / radius²`; `None` outside.
fn falloff(q: f32, diffusion: LightDiffusion) -> Option<f32> {
    if q >= 1.0 {
        return None;
    }
    Some(match diffusion {
        LightDiffusion::None | LightDiffusion::Unknown(_) => 1.0,
        LightDiffusion::Linear => 1.0 - (1.5 - 0.5 * q) * q,
        LightDiffusion::Square => 1.0 - q,
    })
}

/// Sum of the contributions of `lights` at `point`.
pub fn sum_at(lights: &[LightSource], point: Vec3) -> i32 {
    lights.iter().map(|l| l.index_at(point)).sum()
}

#[cfg(test)]
mod tests {
    use open_pod_math::{Fixed, FixedMat3, FixedVec3};

    use super::*;

    fn light(kind: LightKind, diffusion: LightDiffusion) -> LightSource {
        LightSource::new(&Light {
            kind,
            position: FixedVec3::ZERO,
            rotation: FixedMat3::IDENTITY,
            radius: Fixed::from_f32(10.0),
            intensity: Fixed::from_raw(4000),
            diffusion,
            angle: Fixed::from_f32(std::f32::consts::FRAC_PI_4),
        })
    }

    /// A POD point as renderer point.
    fn p(x: f32, y: f32, z: f32) -> Vec3 {
        coords::from_pod_f32([x, y, z])
    }

    #[test]
    fn sphere_falloffs() {
        let none = light(LightKind::Sphere, LightDiffusion::None);
        assert_eq!(none.index_at(p(9.0, 0.0, 0.0)), 4000);
        assert_eq!(none.index_at(p(10.0, 0.0, 0.0)), 0);
        let square = light(LightKind::Sphere, LightDiffusion::Square);
        assert_eq!(square.index_at(p(5.0, 0.0, 0.0)), 3000); // q = 0.25
        let linear = light(LightKind::Sphere, LightDiffusion::Linear);
        // 1 − 1.5·0.25 + 0.5·0.0625 = 0.65625
        assert_eq!(linear.index_at(p(0.0, 0.0, 5.0)), 2625);
    }

    #[test]
    fn cylinder_ignores_the_axis_distance() {
        let cyl = light(LightKind::Cylinder, LightDiffusion::None);
        assert_eq!(cyl.index_at(p(0.0, 0.0, 500.0)), 4000);
        assert_eq!(cyl.index_at(p(11.0, 0.0, 0.0)), 0);
    }

    #[test]
    fn cone_points_along_its_z_axis() {
        let cone = light(LightKind::Cone, LightDiffusion::None);
        // On the axis at a = 5: w = 25·tan²45° = 25, r²·tan² = 100.
        assert_eq!(cone.index_at(p(0.0, 0.0, 5.0)), 1000);
        // Behind the light, beyond the radius, or outside the cone: nothing.
        assert_eq!(cone.index_at(p(0.0, 0.0, -5.0)), 0);
        assert_eq!(cone.index_at(p(0.0, 0.0, 11.0)), 0);
        assert_eq!(cone.index_at(p(6.0, 0.0, 5.0)), 0);
        let linear = light(LightKind::Cone, LightDiffusion::Linear);
        assert_eq!(linear.index_at(p(0.0, 0.0, 5.0)), 500);
        let square = light(LightKind::Cone, LightDiffusion::Square);
        assert_eq!(square.index_at(p(0.0, 0.0, 5.0)), 750);
    }
}
