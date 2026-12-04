// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's view angle.
//!
//! The scales are `ky = fov · H / 1.7391` and, equal for 4:3, `kx`; so the vertical view is
//! `2·atan(1.7391 / (2·fov))`, whatever the resolution. Wider screens see more at the sides.

use open_pod_math::Fixed;
use open_pod_mesh::light::RenderProfile;

/// The height divisor of the scale (`0x1BD37`, 16.16).
const HEIGHT_DIVISOR: f32 = Fixed::from_raw(0x1_BD37).to_f32();
/// The FOV factor of the race's video modes: PODMMX.
const SOFTWARE_FOV: f32 = Fixed::from_raw(0xD8F0).to_f32();
/// PODX3DFX: it sees more.
const GLIDE_FOV: f32 = Fixed::from_raw(0xB1E0).to_f32();

/// The vertical view angle of the game's race view.
#[must_use]
pub fn game_fov_degrees(profile: RenderProfile) -> f32 {
    let fov = match profile {
        RenderProfile::Software => SOFTWARE_FOV,
        RenderProfile::Glide => GLIDE_FOV,
    };
    2.0 * (HEIGHT_DIVISOR / (2.0 * fov)).atan().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PODMMX's 640×480 scale is 234 (`0xD8F0`), PODX3DFX's 192 (`0xB1E0`): the 3dfx build
    /// sees more, as its recordings show.
    #[test]
    fn each_build_has_its_view_angle() {
        let close = |a: f32, b: f32| (a - b).abs() < 0.05;
        assert!(close(game_fov_degrees(RenderProfile::Software), 91.47));
        assert!(close(game_fov_degrees(RenderProfile::Glide), 102.75));
    }
}
