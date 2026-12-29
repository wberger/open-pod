// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_data::{AssetSource, GameData, Language};
use open_pod_input::{Bindings, Pad, Player};
use open_pod_math::Fixed;
use raylib::prelude::*;

use crate::human::Driving;
use crate::pads::{Devices, Pads};

/// Each player's next-camera key: F2 view 1, Insert view 2.
const CAMERA_KEYS: [KeyboardKey; 2] = [KeyboardKey::KEY_F2, KeyboardKey::KEY_INSERT];
/// Each player's back-on-the-track key: the port's own; player 2 has none, the stuck watchdog puts
/// the car back, as the original's for everyone.
const RESPAWN_KEYS: [Option<KeyboardKey>; 2] = [Some(KeyboardKey::KEY_BACKSPACE), None];

/// A camera key's move per tick: the original's 0.1 a frame as at 30 frames a second *(port: a
/// rate; the original's follows the frame rate)*.
const NUDGE_STEP: Fixed = Fixed::from_raw(6553 / 2);

/// The view keys with Ctrl, read by key position as the original's `DirectInput` codes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ViewKeys {
    /// Ctrl+E pressed: the first view watches the next racer.
    pub(crate) watch_first: bool,
    /// Ctrl+R pressed: the second view watches the next racer.
    pub(crate) watch_second: bool,
    /// Ctrl+F / V and Ctrl+G / B held: the lone camera's distance and height per tick.
    pub(crate) nudge: (Fixed, Fixed),
    /// Ctrl and the restart key held.
    pub(crate) restart: bool,
}

/// The move per tick of a pair of keys: a step up with `more`, down with `less`, none with
/// both or neither.
fn step(more: KeyboardKey, less: KeyboardKey, held: impl Fn(KeyboardKey) -> bool) -> Fixed {
    match (held(more), held(less)) {
        (true, false) => NUDGE_STEP,
        (false, true) => -NUDGE_STEP,
        _ => Fixed::ZERO,
    }
}

/// The restart key: the layout's Y, German's where English has Z.
fn restart_key(language: Language) -> KeyboardKey {
    match language {
        Language::German => KeyboardKey::KEY_Z,
        _ => KeyboardKey::KEY_Y,
    }
}

/// Shift+F, as the original's force-feedback switch: rumble off or on.
pub(crate) fn rumble_key(rl: &RaylibHandle) -> bool {
    let held = |keys: [KeyboardKey; 2]| keys.iter().any(|&key| rl.is_key_down(key));
    let shift = held([KeyboardKey::KEY_LEFT_SHIFT, KeyboardKey::KEY_RIGHT_SHIFT]);
    let ctrl = held([
        KeyboardKey::KEY_LEFT_CONTROL,
        KeyboardKey::KEY_RIGHT_CONTROL,
    ]);
    shift && !ctrl && rl.is_key_pressed(KeyboardKey::KEY_F)
}

/// Reads the view keys; none without Ctrl.
pub(crate) fn view_keys(rl: &RaylibHandle, language: Language) -> ViewKeys {
    let ctrl = rl.is_key_down(KeyboardKey::KEY_LEFT_CONTROL)
        || rl.is_key_down(KeyboardKey::KEY_RIGHT_CONTROL);
    if !ctrl {
        return ViewKeys::default();
    }
    let held = |key| rl.is_key_down(key);
    ViewKeys {
        watch_first: rl.is_key_pressed(KeyboardKey::KEY_E),
        watch_second: rl.is_key_pressed(KeyboardKey::KEY_R),
        // V back, F forward; G up, B down.
        nudge: (
            step(KeyboardKey::KEY_V, KeyboardKey::KEY_F, held),
            step(KeyboardKey::KEY_G, KeyboardKey::KEY_B, held),
        ),
        restart: held(restart_key(language)),
    }
}

/// What a player does this frame.
pub(crate) struct Controls {
    /// The car's controls.
    pub(crate) driving: Driving,
    /// Next camera: the player's key, a pad's Back.
    pub(crate) next_camera: bool,
    /// Back on the track.
    pub(crate) respawn: bool,
}

/// Reads the first `humans` players' bound keys and pads, and the race's own keys.
pub(crate) fn poll(
    rl: &RaylibHandle,
    pads: &Pads,
    bindings: &Bindings,
    humans: usize,
) -> Vec<Controls> {
    let devices = Devices { rl, pads };
    let backs = pads.backs_pressed();
    Player::ALL
        .into_iter()
        .zip(CAMERA_KEYS.into_iter().zip(RESPAWN_KEYS))
        .take(humans)
        .map(|(player, (camera, respawn))| {
            let command = bindings.command(player, &devices);
            Controls {
                driving: Driving {
                    held: command.held,
                    presses: command.presses,
                    analog: command.analog,
                },
                next_camera: rl.is_key_pressed(camera) || backs_camera(player, &backs, bindings),
                respawn: respawn.is_some_and(|key| rl.is_key_pressed(key)),
            }
        })
        .collect()
}

/// Whether Back on a pad changes a player's camera: a pad they drive with. Back on a pad
/// nobody drives with is player 1's.
fn backs_camera(player: Player, backs: &[Pad], bindings: &Bindings) -> bool {
    backs
        .iter()
        .any(|&pad| bindings.player_of_pad(pad).unwrap_or(Player::One) == player)
}

/// The players' controls: the save folder's file, else the defaults.
pub(crate) fn load_bindings<S: AssetSource>(data: &GameData<S>) -> Bindings {
    let text = match data.load_controls() {
        Ok(Some(text)) => text,
        Ok(None) => return Bindings::default(),
        Err(error) => {
            log::warn!("{error}; the default controls apply");
            return Bindings::default();
        }
    };
    Bindings::from_toml(&text).unwrap_or_else(|error| {
        log::warn!("controls.toml: {error}; the default controls apply");
        Bindings::default()
    })
}

#[cfg(test)]
mod tests {
    use open_pod_input::{Action, PadButton, Source};

    use super::*;

    const PAD: Pad = Pad {
        uuid: [7; 16],
        number: 1,
    };

    /// Back changes the camera of the pad's player; on a pad nobody drives with, player 1's.
    #[test]
    fn a_pads_back_changes_its_players_camera() {
        let mut bindings = Bindings::default();
        let cameras =
            |bindings: &Bindings| Player::ALL.map(|player| backs_camera(player, &[PAD], bindings));
        assert_eq!(cameras(&bindings), [true, false]);

        let button = PadButton::A;
        bindings.bind(
            Player::Two,
            Action::Brake,
            Source::PadButton { pad: PAD, button },
        );
        assert_eq!(cameras(&bindings), [false, true]);

        assert!(!backs_camera(Player::One, &[], &bindings));
    }

    /// A key of a pair moves a step its way; both cancel.
    #[test]
    fn the_camera_keys_move_by_a_step() {
        let (v, f) = (KeyboardKey::KEY_V, KeyboardKey::KEY_F);
        assert_eq!(step(v, f, |key| key == v), NUDGE_STEP);
        assert_eq!(step(v, f, |key| key == f), -NUDGE_STEP);
        assert_eq!(step(v, f, |_| true), Fixed::ZERO);
    }

    /// The restart key is the layout's Y: on a German keyboard where Z is in English.
    #[test]
    fn the_restart_key_is_the_layouts_y() {
        assert_eq!(restart_key(Language::German), KeyboardKey::KEY_Z);
        assert_eq!(restart_key(Language::French), KeyboardKey::KEY_Y);
    }
}
