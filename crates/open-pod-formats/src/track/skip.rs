// SPDX-License-Identifier: GPL-3.0-or-later
//! Parts of a track file that the current tools do not use.
//!
//! The file is one sequential stream, so these parts still have to be read exactly to reach the
//! parts behind them. Each function consumes one part and keeps nothing. A wrong layout here shows
//! up as a misaligned section end in the real-data tests.

use open_pod_pbdf::Reader;

use crate::common::{Mesh, MeshFlags, TextureChapter};
use crate::{AssetVariant, Result};

/// Size of one `{int32 type, param, next}` event record.
const EVENT_SIZE: usize = 12;

/// Event list: `int32 n; {int32 type, param, next}[n]`.
pub(super) fn event_list(r: &mut Reader<'_>) -> Result<()> {
    let n = r.count(EVENT_SIZE)?;
    r.skip(n * EVENT_SIZE)?;
    Ok(())
}

/// One 2-D sprite track of an `.ani` file.
pub(super) fn sprite_track(r: &mut Reader<'_>, variant: AssetVariant) -> Result<()> {
    let _start = r.i32()?;
    let frames = r.count(0)?;
    let sprites = r.count(4)?;
    let _sprite_total = r.i32()?;
    r.pstring()?;
    // Sprite pages are 256 texels in both variants (validated by `podfmt.py` on BL4).
    TextureChapter::parse(r, variant, 256)?;
    r.skip(sprites * 5 * 4)?;
    for _ in 0..frames {
        r.vec3()?;
        let n = r.count(20)?;
        r.skip(n * 20)?;
    }
    Ok(())
}

/// `.isa` + `.csa`: flip-book meshes of whole sectors.
pub(super) fn sector_animation(r: &mut Reader<'_>) -> Result<()> {
    let n = r.count(4)?;
    for _ in 0..n {
        let _sector = r.i32()?;
        let has_material = r.i32()? != 0;
        let keys = r.count(4)?;
        for _ in 0..keys {
            Mesh::parse(
                r,
                MeshFlags {
                    has_material,
                    has_mirror: false,
                },
            )?;
        }
        let steps = r.count(8)?;
        let _duration = r.fixed()?;
        r.skip(steps * 8)?;
    }
    Ok(())
}
