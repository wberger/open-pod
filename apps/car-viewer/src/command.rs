// SPDX-License-Identifier: GPL-3.0-or-later
/// A user action, independent of the input device that triggered it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    NextCar,
    PreviousCar,
    CycleDamage,
    CycleDetail,
    /// Switch between the PODMMX and the 3dfx renderer's look.
    SwitchProfile,
    ToggleWheels,
    ToggleShadow,
    ToggleWireframe,
    ToggleGrid,
    ToggleInfo,
    ResetCamera,
    /// Rotate the camera by yaw/pitch radians.
    Orbit {
        yaw: f32,
        pitch: f32,
    },
    /// Move the camera target; fractions of the camera distance.
    Pan {
        x: f32,
        y: f32,
    },
    /// Zoom steps; positive moves closer.
    Zoom(f32),
}
