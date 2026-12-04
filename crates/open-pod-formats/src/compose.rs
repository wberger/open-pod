// SPDX-License-Identifier: GPL-3.0-or-later
//! The Optimized style's assets: of a BL4/BV4 file and its BL3/BV3 twin, each part from the richer
//! one. A texture chapter with the larger pages wins, a mesh with more vertices; on a tie the 3dfx
//! file's, the newer edit with 16-bit colour. The sky and the panorama are BL3's whatever their
//! size: BL4's lack pictures (own skies, haze, colours). Face UVs address 256-texel pages in both,
//! so chapters swap without remapping.
//!
//! ```text
//!  BL4 track ──┬─ route, sectors, events, lines … (ties: BL4)   ─┐
//!  BL3 track ──┴─ decor (256² against 128²); sky, panorama         ─┴─▶ composed, BL4's flare
//!  BV4 car   ──┬─ models, LODs, shadows (ties: BV4)              ─┐
//!  BV3 car   ──┴─ textures (256² against 128²)                   ─┴─▶ composed
//! ```

use crate::car::{Car, ModelPart};
use crate::common::{Decor, Mesh, TextureChapter};
use crate::track::{Sector, Track};

/// How much detail a part holds.
trait Detail {
    fn detail(&self) -> usize;
}

impl Detail for TextureChapter {
    fn detail(&self) -> usize {
        self.page_size
    }
}

impl Detail for Mesh {
    fn detail(&self) -> usize {
        self.vertices.len()
    }
}

impl Detail for Sector {
    fn detail(&self) -> usize {
        self.mesh.detail()
    }
}

impl Detail for Decor {
    fn detail(&self) -> usize {
        self.mesh.detail()
    }
}

impl Detail for ModelPart {
    fn detail(&self) -> usize {
        self.mesh.detail()
    }
}

/// The software part if it holds more, else the 3dfx one.
fn richer<T: Detail>(voodoo: T, software: T) -> T {
    if software.detail() > voodoo.detail() {
        software
    } else {
        voodoo
    }
}

/// Part by part, the richer of two lists of the same length; the 3dfx list if they differ.
fn richer_each<T: Detail>(voodoo: Vec<T>, software: Vec<T>) -> Vec<T> {
    if voodoo.len() != software.len() {
        return voodoo;
    }
    voodoo
        .into_iter()
        .zip(software)
        .map(|(v, s)| richer(v, s))
        .collect()
}

/// A track from its BL4 and BL3 files: BL3's sky picture and panorama. The rest of the track
/// (events, lines, lights, the flare page, which BL3 lacks) is BL4's.
#[must_use]
pub fn track(mut voodoo: Track, software: Track) -> Track {
    let route = &mut voodoo.route;
    route.textures = richer(route.textures.clone(), software.route.textures);
    route.sectors = richer_each(std::mem::take(&mut route.sectors), software.route.sectors);

    if let (Some(environment), Some(other)) = (&mut voodoo.environment, software.environment)
        && environment.descriptors.len() == other.descriptors.len()
    {
        for (descriptor, other) in environment.descriptors.iter_mut().zip(other.descriptors) {
            descriptor.textures = richer(descriptor.textures.clone(), other.textures);
            descriptor.decor = richer(descriptor.decor.clone(), other.decor);
        }
    }
    // The same parameters in both: only the pictures differ.
    voodoo.sky.textures = software.sky.textures;
    voodoo.background = software.background;
    voodoo
}

/// A car from its BV4 and BV3 files. Its parameters, sounds and settings are BV4's (the same in
/// both).
#[must_use]
pub fn car(mut voodoo: Car, software: Car) -> Car {
    let models = &mut voodoo.models;
    let other = software.models;
    models.textures = match (models.textures.take(), other.textures) {
        (Some(v), Some(s)) => Some(richer(v, s)),
        (v, s) => v.or(s),
    };
    for (states, other) in models.chassis.iter_mut().zip(other.chassis) {
        for (part, other) in states.iter_mut().zip(other) {
            *part = richer(part.clone(), other);
        }
    }
    for (wheel, other) in models.wheels.iter_mut().zip(other.wheels) {
        *wheel = richer(wheel.clone(), other);
    }
    for (shadow, other) in models.shadows.iter_mut().zip(other.shadows) {
        *shadow = richer(shadow.clone(), other);
    }
    for (lod, other) in voodoo.lods.iter_mut().zip(software.lods) {
        lod.decor = richer(lod.decor.clone(), other.decor);
    }
    voodoo
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_pod_math::Fixed;

    fn mesh(vertices: usize) -> Mesh {
        Mesh {
            vertices: vec![open_pod_math::FixedVec3::ZERO; vertices],
            faces: Vec::new(),
            vertex_normals: Vec::new(),
            radius: Fixed::ZERO,
        }
    }

    /// The larger count wins; a tie keeps the 3dfx part.
    #[test]
    fn the_richer_part_wins_and_a_tie_keeps_the_3dfx_one() {
        assert_eq!(richer(mesh(3), mesh(5)).vertices.len(), 5);
        assert_eq!(richer(mesh(5), mesh(3)).vertices.len(), 5);
        let (voodoo, software) = (mesh(4), mesh(4));
        let mut tagged = voodoo.clone();
        tagged.radius = Fixed::ONE;
        assert_eq!(richer(tagged.clone(), software).radius, Fixed::ONE);
    }

    /// Lists of another length stay the 3dfx file's.
    #[test]
    fn lists_of_another_length_stay() {
        let kept = richer_each(vec![mesh(1)], vec![mesh(9), mesh(9)]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].vertices.len(), 1);
        let each = richer_each(vec![mesh(1), mesh(7)], vec![mesh(2), mesh(3)]);
        assert_eq!(
            each.iter().map(|m| m.vertices.len()).collect::<Vec<_>>(),
            [2, 7]
        );
    }
}
