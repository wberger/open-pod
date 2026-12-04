// SPDX-License-Identifier: GPL-3.0-or-later
/// Something that can be switched on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Toggle {
    Road,
    Decorations,
    Grid,
    Beacons,
    DrivingLines,
    RepairZones,
    /// Sky plane, background panorama, sun and lens flare.
    Sky,
    /// Play or pause the animations.
    Animations,
    /// The game's view: race fog and the 418-unit far plane.
    GameView,
    Wireframe,
    Info,
}

/// A user action, independent of the input device that triggered it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    NextTrack,
    PreviousTrack,
    /// Switch between the forward and the reverse direction.
    FlipDirection,
    CycleDifficulty,
    /// Switch between the PODMMX and the 3dfx renderer's look.
    SwitchProfile,
    /// Switch between the game's sky and the one without hard borders.
    SwitchSkyStyle,
    Toggle(Toggle),
    /// Back to the view from behind the first grid slot.
    StartView,
    /// View of the whole track from above.
    TopView,
    /// Turn the camera by yaw/pitch radians.
    Look {
        yaw: f32,
        pitch: f32,
    },
    /// Move the camera; distances in world units.
    Move {
        forward: f32,
        right: f32,
        up: f32,
    },
}
