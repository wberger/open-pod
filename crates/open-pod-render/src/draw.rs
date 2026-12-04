// SPDX-License-Identifier: GPL-3.0-or-later
//! Debug-drawing helpers for 3-D views.

use open_pod_mesh::MarkerSet;
use raylib::prelude::*;

use crate::convert;

/// Draws the X (red), Y (green) and Z (blue) axes from the origin.
pub fn axes(d: &mut impl RaylibDraw3D, length: f32) {
    let origin = Vector3::zero();
    d.draw_line3D(origin, Vector3::new(length, 0.0, 0.0), Color::RED);
    d.draw_line3D(origin, Vector3::new(0.0, length, 0.0), Color::GREEN);
    d.draw_line3D(origin, Vector3::new(0.0, 0.0, length), Color::BLUE);
}

/// Draws a ground grid of `size` × `size` metres with 1 m cells.
pub fn ground_grid(d: &mut impl RaylibDraw3D, size: i32) {
    d.draw_grid(size, 1.0);
}

/// Draws the line segments of a marker set.
pub fn markers(d: &mut impl RaylibDraw3D, set: &MarkerSet) {
    let color = convert::color(set.color);
    for [a, b] in &set.segments {
        d.draw_line3D(convert::vec3(*a), convert::vec3(*b), color);
    }
}
