// SPDX-License-Identifier: GPL-3.0-or-later
use raylib::prelude::*;

use crate::command::Command;

/// Keyboard bindings; also the source of the on-screen help.
pub(crate) const KEY_BINDINGS: &[(KeyboardKey, &str, Command)] = &[
    (KeyboardKey::KEY_RIGHT, "Right", Command::NextCar),
    (KeyboardKey::KEY_LEFT, "Left", Command::PreviousCar),
    (KeyboardKey::KEY_D, "D", Command::CycleDamage),
    (KeyboardKey::KEY_L, "L", Command::CycleDetail),
    (KeyboardKey::KEY_M, "M", Command::SwitchProfile),
    (KeyboardKey::KEY_W, "W", Command::ToggleWheels),
    (KeyboardKey::KEY_S, "S", Command::ToggleShadow),
    (KeyboardKey::KEY_F, "F", Command::ToggleWireframe),
    (KeyboardKey::KEY_G, "G", Command::ToggleGrid),
    (KeyboardKey::KEY_I, "I", Command::ToggleInfo),
    (KeyboardKey::KEY_R, "R", Command::ResetCamera),
];

/// Radians of camera rotation per pixel of mouse movement.
const ORBIT_SPEED: f32 = 0.008;
/// Fraction of the camera distance panned per pixel.
const PAN_SPEED: f32 = 0.0015;

/// Collects this frame's commands: key presses, left-drag orbit, right/middle-drag pan,
/// wheel zoom.
pub(crate) fn poll(rl: &RaylibHandle) -> Vec<Command> {
    let mut commands: Vec<Command> = KEY_BINDINGS
        .iter()
        .filter(|(key, _, _)| rl.is_key_pressed(*key))
        .map(|&(_, _, command)| command)
        .collect();

    let delta = rl.get_mouse_delta();
    if delta.x != 0.0 || delta.y != 0.0 {
        if rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT) {
            commands.push(Command::Orbit {
                yaw: -delta.x * ORBIT_SPEED,
                pitch: delta.y * ORBIT_SPEED,
            });
        } else if rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_RIGHT)
            || rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_MIDDLE)
        {
            commands.push(Command::Pan {
                x: -delta.x * PAN_SPEED,
                y: delta.y * PAN_SPEED,
            });
        }
    }

    let wheel = rl.get_mouse_wheel_move();
    if wheel != 0.0 {
        commands.push(Command::Zoom(wheel));
    }
    commands
}

/// Short description of a key-bound command for the help line.
pub(crate) fn describe(command: Command) -> &'static str {
    match command {
        Command::NextCar => "next car",
        Command::PreviousCar => "previous car",
        Command::CycleDamage => "damage",
        Command::CycleDetail => "LOD",
        Command::SwitchProfile => "renderer",
        Command::ToggleWheels => "wheels",
        Command::ToggleShadow => "shadow",
        Command::ToggleWireframe => "wireframe",
        Command::ToggleGrid => "grid",
        Command::ToggleInfo => "info",
        Command::ResetCamera => "reset camera",
        Command::Orbit { .. } | Command::Pan { .. } | Command::Zoom(_) => "camera",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn keys_are_unique() {
        let keys: HashSet<_> = KEY_BINDINGS.iter().map(|(k, _, _)| *k as i32).collect();
        assert_eq!(keys.len(), KEY_BINDINGS.len());
    }
}
