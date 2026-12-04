// SPDX-License-Identifier: GPL-3.0-or-later
use raylib::prelude::*;

use crate::command::{Command, Toggle};

/// Keyboard bindings for one-shot actions; also the source of the on-screen help.
pub(crate) const KEY_BINDINGS: &[(KeyboardKey, &str, Command)] = &[
    (KeyboardKey::KEY_PAGE_DOWN, "PgDn", Command::NextTrack),
    (KeyboardKey::KEY_PAGE_UP, "PgUp", Command::PreviousTrack),
    (KeyboardKey::KEY_V, "V", Command::FlipDirection),
    (KeyboardKey::KEY_K, "K", Command::CycleDifficulty),
    (KeyboardKey::KEY_M, "M", Command::SwitchProfile),
    (KeyboardKey::KEY_N, "N", Command::SwitchSkyStyle),
    (KeyboardKey::KEY_ONE, "1", Command::Toggle(Toggle::Road)),
    (
        KeyboardKey::KEY_TWO,
        "2",
        Command::Toggle(Toggle::Decorations),
    ),
    (KeyboardKey::KEY_THREE, "3", Command::Toggle(Toggle::Sky)),
    (
        KeyboardKey::KEY_FOUR,
        "4",
        Command::Toggle(Toggle::Animations),
    ),
    (
        KeyboardKey::KEY_FIVE,
        "5",
        Command::Toggle(Toggle::GameView),
    ),
    (KeyboardKey::KEY_G, "G", Command::Toggle(Toggle::Grid)),
    (KeyboardKey::KEY_B, "B", Command::Toggle(Toggle::Beacons)),
    (
        KeyboardKey::KEY_L,
        "L",
        Command::Toggle(Toggle::DrivingLines),
    ),
    (
        KeyboardKey::KEY_Z,
        "Z",
        Command::Toggle(Toggle::RepairZones),
    ),
    (KeyboardKey::KEY_F, "F", Command::Toggle(Toggle::Wireframe)),
    (KeyboardKey::KEY_I, "I", Command::Toggle(Toggle::Info)),
    (KeyboardKey::KEY_R, "R", Command::StartView),
    (KeyboardKey::KEY_T, "T", Command::TopView),
];

/// Held keys that move the camera: key, (forward, right, up) direction.
const MOVE_KEYS: &[(KeyboardKey, [f32; 3])] = &[
    (KeyboardKey::KEY_W, [1.0, 0.0, 0.0]),
    (KeyboardKey::KEY_S, [-1.0, 0.0, 0.0]),
    (KeyboardKey::KEY_D, [0.0, 1.0, 0.0]),
    (KeyboardKey::KEY_A, [0.0, -1.0, 0.0]),
    (KeyboardKey::KEY_E, [0.0, 0.0, 1.0]),
    (KeyboardKey::KEY_Q, [0.0, 0.0, -1.0]),
];

/// World units per second.
const MOVE_SPEED: f32 = 40.0;
/// Speed factors while Shift (fast) or Ctrl (slow) is held.
const FAST: f32 = 5.0;
const SLOW: f32 = 0.2;
/// Radians of view rotation per pixel of mouse movement.
const LOOK_SPEED: f32 = 0.004;
/// World units per mouse-wheel step.
const WHEEL_STEP: f32 = 10.0;

/// Collects this frame's commands. Movement is scaled by the frame time, so the speed does
/// not depend on the frame rate.
pub(crate) fn poll(rl: &RaylibHandle) -> Vec<Command> {
    let mut commands: Vec<Command> = KEY_BINDINGS
        .iter()
        .filter(|(key, _, _)| rl.is_key_pressed(*key))
        .map(|&(_, _, command)| command)
        .collect();

    let mut speed = MOVE_SPEED * rl.get_frame_time();
    if rl.is_key_down(KeyboardKey::KEY_LEFT_SHIFT) || rl.is_key_down(KeyboardKey::KEY_RIGHT_SHIFT) {
        speed *= FAST;
    }
    if rl.is_key_down(KeyboardKey::KEY_LEFT_CONTROL)
        || rl.is_key_down(KeyboardKey::KEY_RIGHT_CONTROL)
    {
        speed *= SLOW;
    }
    let [forward, right, up] = MOVE_KEYS
        .iter()
        .filter(|(key, _)| rl.is_key_down(*key))
        .fold([0.0; 3], |acc, (_, d)| {
            [acc[0] + d[0], acc[1] + d[1], acc[2] + d[2]]
        });
    let wheel = rl.get_mouse_wheel_move() * WHEEL_STEP;
    if forward != 0.0 || right != 0.0 || up != 0.0 || wheel != 0.0 {
        commands.push(Command::Move {
            forward: forward * speed + wheel,
            right: right * speed,
            up: up * speed,
        });
    }

    let delta = rl.get_mouse_delta();
    let looking = rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT)
        || rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_RIGHT);
    if looking && (delta.x != 0.0 || delta.y != 0.0) {
        commands.push(Command::Look {
            yaw: -delta.x * LOOK_SPEED,
            pitch: -delta.y * LOOK_SPEED,
        });
    }
    commands
}

/// Short description of a key-bound command for the help line.
pub(crate) fn describe(command: Command) -> &'static str {
    match command {
        Command::NextTrack => "next track",
        Command::PreviousTrack => "previous",
        Command::FlipDirection => "direction",
        Command::CycleDifficulty => "difficulty",
        Command::SwitchProfile => "renderer",
        Command::SwitchSkyStyle => "sky style",
        Command::Toggle(Toggle::Road) => "road",
        Command::Toggle(Toggle::Decorations) => "decor",
        Command::Toggle(Toggle::Grid) => "grid",
        Command::Toggle(Toggle::Beacons) => "beacons",
        Command::Toggle(Toggle::DrivingLines) => "AI lines",
        Command::Toggle(Toggle::RepairZones) => "repair",
        Command::Toggle(Toggle::Sky) => "sky",
        Command::Toggle(Toggle::Animations) => "animate",
        Command::Toggle(Toggle::GameView) => "game view",
        Command::Toggle(Toggle::Wireframe) => "wireframe",
        Command::Toggle(Toggle::Info) => "info",
        Command::StartView => "start",
        Command::TopView => "top view",
        Command::Look { .. } | Command::Move { .. } => "camera",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn keys_are_unique_across_actions_and_movement() {
        let keys: HashSet<_> = KEY_BINDINGS
            .iter()
            .map(|(k, _, _)| *k as i32)
            .chain(MOVE_KEYS.iter().map(|(k, _)| *k as i32))
            .collect();
        assert_eq!(keys.len(), KEY_BINDINGS.len() + MOVE_KEYS.len());
    }
}
