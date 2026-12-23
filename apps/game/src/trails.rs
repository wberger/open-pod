// SPDX-License-Identifier: GPL-3.0-or-later
//! Skid marks and smoke as drawn. The humans' belong to the race; the computer drivers' follow
//! their cars for the display only.

use open_pod_math::FixedVec3;
use open_pod_physics::{Car, SkidMarks, TyreSmoke};

/// A quad's corners in POD axes.
pub(crate) type MarkQuad = [[f32; 3]; 4];
/// The same, each with its alpha.
pub(crate) type SmokeQuad = [([f32; 3], u8); 4];

/// A car's trails that show, to draw.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct VisibleTrails<'a> {
    pub(crate) marks: Option<&'a SkidMarks>,
    pub(crate) smoke: Option<&'a TyreSmoke>,
}

impl<'a> VisibleTrails<'a> {
    /// Those of these marks and smoke that show.
    pub(crate) fn new(marks: Option<&'a SkidMarks>, smoke: Option<&'a TyreSmoke>) -> Self {
        Self {
            marks: marks.filter(|marks| marks.is_visible()),
            smoke: smoke.filter(|smoke| smoke.is_visible()),
        }
    }
}

/// A human's trails as of the tick's start, the older interpolation state: newer ones would show
/// ahead of the wheels.
#[derive(Clone, Debug, Default)]
pub(crate) struct CachedTrails {
    marks: Option<SkidMarks>,
    smoke: Option<TyreSmoke>,
}

impl CachedTrails {
    /// Caches what of `car`'s trails shows; copied only when stale, which marks rarely are.
    pub(crate) fn refresh(&mut self, car: &Car) {
        let now = VisibleTrails::new(car.skid_marks.as_ref(), car.smoke.as_ref());
        refresh_cache(&mut self.marks, now.marks);
        refresh_cache(&mut self.smoke, now.smoke);
    }

    pub(crate) fn visible(&self) -> VisibleTrails<'_> {
        VisibleTrails {
            marks: self.marks.as_ref(),
            smoke: self.smoke.as_ref(),
        }
    }
}

/// Equality of what is drawn, unlike `PartialEq`: the rest, such as the last sectors, only lays
/// the trails.
pub(crate) trait VisualEq {
    fn visual_eq(&self, other: &Self) -> bool;
}

impl VisualEq for SkidMarks {
    fn visual_eq(&self, other: &Self) -> bool {
        (self.ribbons.iter().zip(&other.ribbons)).all(|(a, b)| a.trail == b.trail)
    }
}

impl VisualEq for TyreSmoke {
    fn visual_eq(&self, other: &Self) -> bool {
        (self.plumes.iter().zip(&other.plumes))
            .all(|(a, b)| a.trail == b.trail && a.lights == b.lights)
    }
}

/// Copies `now` into `cache` unless they are visually equal. Returns whether the cache was stale.
pub(crate) fn refresh_cache<T: Clone + VisualEq>(cache: &mut Option<T>, now: Option<&T>) -> bool {
    let stale = match (cache.as_ref(), now) {
        (Some(cached), Some(now)) => !cached.visual_eq(now),
        (cached, now) => cached.is_some() || now.is_some(),
    };
    if stale {
        *cache = now.cloned();
    }
    stale
}

/// The skid marks' quads, corners in POD axes.
pub(crate) fn mark_quads(marks: &SkidMarks) -> impl Iterator<Item = MarkQuad> + '_ {
    marks.quads().map(|quad| quad.map(FixedVec3::to_f32_array))
}

/// The smoke's quads, corners in POD axes with their alphas.
pub(crate) fn smoke_quads(smoke: &TyreSmoke) -> impl Iterator<Item = SmokeQuad> + '_ {
    (smoke.quads()).map(|quad| quad.map(|(position, alpha)| (position.to_f32_array(), alpha)))
}
