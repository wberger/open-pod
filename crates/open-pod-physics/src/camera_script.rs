// SPDX-License-Identifier: GPL-3.0-or-later
//! The track's camera events: beacons that bring the chase camera down under a low roof and let it
//! up again (AZTHEC, MINE).

use open_pod_math::Fixed;

/// What a crossing does to the camera of the car that crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraEvent {
    /// `Camera Plafond`: the height may not exceed this.
    Ceiling(Fixed),
    /// `Camera Libre`: the limit goes, the kept height and distance return.
    Free,
}
