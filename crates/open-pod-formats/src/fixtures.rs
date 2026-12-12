// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic byte streams for unit tests, written with the same layout the parsers expect.

use open_pod_math::{Fixed, FixedVec3};
use open_pod_pbdf::{BlockSize, PbdfBuilder, Writer};

use crate::car::{CAR_BLOCK_SIZE, CAR_KEY, CAR_PARAMS_SIZE};
use crate::{AssetVariant, Edition, ParseContext};

pub(crate) fn chapter(variant: AssetVariant, page_size: usize, pages: usize) -> Vec<u8> {
    let mut w = Writer::new();
    write_chapter(&mut w, variant, page_size, pages);
    w.into_bytes()
}

fn write_chapter(w: &mut Writer, variant: AssetVariant, page_size: usize, pages: usize) {
    w.i32(pages as i32).i32(1);
    for page in 0..pages {
        w.i32(1);
        let mut name = format!("page{page}.tga").into_bytes();
        name.resize(32, 0);
        w.bytes(&name)
            .i32(0)
            .i32(0)
            .i32(page_size as i32 - 1)
            .i32(page_size as i32 - 1)
            .i32(1);
    }
    let bpp = match variant {
        AssetVariant::Software => {
            for i in 0..=255u8 {
                w.bytes(&[i, i.wrapping_mul(2), i.wrapping_mul(3)]);
            }
            1
        }
        AssetVariant::Voodoo => 2,
    };
    for page in 0..pages {
        w.bytes(&vec![page as u8; page_size * page_size * bpp]);
    }
}

pub(crate) fn mesh(has_material: bool) -> Vec<u8> {
    let mut w = Writer::new();
    write_mesh(&mut w, has_material);
    w.into_bytes()
}

fn write_mesh(w: &mut Writer, has_material: bool) {
    let one = Fixed::ONE;
    let zero = Fixed::ZERO;
    let vertices = [
        FixedVec3::new(zero, zero, zero),
        FixedVec3::new(one, zero, zero),
        FixedVec3::new(one, one, zero),
        FixedVec3::new(zero, one, zero),
    ];
    w.i32(4);
    for v in vertices {
        w.vec3(v);
    }
    w.i32(2).i32(1).i32(1); // faces, tris, quads
    let up = FixedVec3::new(zero, zero, one);

    // Textured quad.
    if has_material {
        w.pstring("T_TEST");
    }
    w.i32(4)
        .u32(0)
        .u32(1)
        .u32(2)
        .u32(3)
        .vec3(up)
        .pstring("TEXGOU")
        .u32(1);
    for uv in [[0, 0], [63, 0], [63, 63], [0, 63]] {
        w.u32(uv[0]).u32(uv[1]);
    }
    w.i32(-1).i32(-1).i32(-1).i32(-1).u32(0x01);

    // Gouraud triangle on the road.
    if has_material {
        w.pstring("G_200_200_200_A");
    }
    w.i32(3)
        .u32(0)
        .u32(1)
        .u32(2)
        .u32(0)
        .vec3(up)
        .pstring("GOURAUD")
        .u32(0x18_1818);
    for _ in 0..4 {
        w.u32(0).u32(0);
    }
    w.i32(0).u32(0x09);

    for _ in 0..4 {
        w.vec3(up);
    }
    w.fixed(Fixed::from_f32(1.5));
}

fn write_prism(w: &mut Writer) {
    let half = Fixed::from_f32(0.5);
    w.vec3(FixedVec3::new(half, half, half))
        .fixed(Fixed::ONE)
        .vec3(FixedVec3::ZERO);
}

fn write_decor(w: &mut Writer) {
    w.i32(1);
    write_mesh(w, true);
    write_prism(w);
    w.i32(1000).vec3(FixedVec3::ZERO).i32(100).i32(0).i32(1);
    w.fixed(Fixed::ONE)
        .vec3(FixedVec3::ZERO)
        .bytes(&[0; 12])
        .i32(10)
        .bytes(&[0; 32]);
}

/// A complete, encrypted car file with tiny meshes.
/// OEM files keep 4 more runtime steering bytes from here, and one shadow.
pub(crate) fn car_file(ctx: ParseContext) -> Vec<u8> {
    const OEM_STEER_FLAGS: usize = 0x490;
    const OEM_EXTRA: usize = 4;
    const TRANSMISSION: usize = 0x54C;
    const FRONT: u8 = 2;
    let variant = ctx.variant;
    let mut params = vec![0u8; CAR_PARAMS_SIZE];
    params[0x44B] = 6;
    let radius = Fixed::from_f32(0.5).raw().to_le_bytes();
    params[0x1B0 + 0x54..0x1B0 + 0x58].copy_from_slice(&radius);
    params[TRANSMISSION] = FRONT;
    let shadows = match ctx.edition {
        Edition::Oem => {
            params.splice(OEM_STEER_FLAGS..OEM_STEER_FLAGS, [0; OEM_EXTRA]);
            1
        }
        Edition::Retail => 4,
    };

    let mut w = Writer::new();
    w.pstring("testcar").bytes(&params).i32(64);
    for i in 0..64 {
        w.i32(i * 100);
    }
    w.pstring("TESTCAR");
    write_chapter(&mut w, variant, variant.object_page_size(), 1);
    w.i32(1);
    for _ in 0..22 {
        write_mesh(&mut w, true);
        write_prism(&mut w);
    }
    for _ in 0..shadows {
        write_mesh(&mut w, true);
    }
    for name in ["lod1", "lod2"] {
        w.pstring(name);
        write_decor(&mut w);
    }
    w.bytes(&[0; 4]);
    for _ in 0..15 {
        w.u16(0xFFFF);
    }
    w.bytes(&[0; 2]);
    for v in [97, 36, 62, 65, 40] {
        w.i32(v);
    }
    w.i32(2).vec3(FixedVec3::ZERO);
    for _ in 0..3 {
        w.vec3(FixedVec3::ZERO);
    }
    w.fixed(Fixed::ONE)
        .fixed(Fixed::ONE)
        .i32(1)
        .fixed(Fixed::ONE);

    PbdfBuilder::new(
        CAR_KEY,
        BlockSize::new(CAR_BLOCK_SIZE).expect("valid block size"),
    )
    .section(w.into_bytes())
    .build()
}
