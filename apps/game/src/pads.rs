// SPDX-License-Identifier: GPL-3.0-or-later
//! The gamepads, through gilrs: their state each frame, which pad a binding names, and the menus'
//! keys on them.
//!
//! ```text
//!  gilrs events ─▶ Pads::poll (state, presses of the frame) ─▶ Devices: keyboard + pads
//!  Rumble ─▶ Pads::rumble ─▶ gilrs force feedback, a pad's motor
//! ```

use std::collections::HashSet;
use std::time::Duration;

use gilrs::ff::{
    BaseEffect, BaseEffectType, Effect, EffectBuilder, Envelope, Repeat, Replay, Ticks,
};
use gilrs::{Axis as GilrsAxis, Button, EventType, Gamepad, GamepadId, Gilrs, MappingSource};
use open_pod_input::{Direction, Pad, PadAxis, PadButton, Snapshot, Source};
use open_pod_menu::Action;
use raylib::prelude::*;

use crate::rumble::{Motor, Rumble};

/// A stick counts as pushed in the menus from here.
const STICK_MENU: f32 = 0.5;
/// A trigger counts as pressed from here.
const TRIGGER_PRESS: f32 = 0.5;
/// A stick half counts as pushed, for the controls screen, from here.
const STICK_PUSH: f32 = 0.5;
/// The analog triggers: on pads that report them as axes (Xbox pads under Linux's driver
/// mapping), their Z axes.
const TRIGGERS: [(Button, GilrsAxis); 2] = [
    (Button::LeftTrigger2, GilrsAxis::LeftZ),
    (Button::RightTrigger2, GilrsAxis::RightZ),
];
/// The menus' keys on a pad: the face buttons and bumpers, as the original's joystick buttons 0–5,
/// and the D-pad.
const MENU_BUTTONS: [Button; 10] = [
    Button::South,
    Button::East,
    Button::North,
    Button::West,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

/// The pads; none when gilrs cannot start.
pub(crate) struct Pads {
    gilrs: Option<Gilrs>,
    /// Buttons that went down since the last poll, triggers included.
    pressed: HashSet<(GamepadId, Button)>,
    /// Triggers held at the last poll.
    triggers_down: HashSet<(GamepadId, Button)>,
    /// Stick halves pushed at the last poll.
    sticks_pushed: HashSet<(GamepadId, PadAxis, Direction)>,
    /// Stick halves pushed since the last poll.
    stick_pushes: Vec<(GamepadId, PadAxis, Direction)>,
    /// The left stick's menu direction at the last poll, per pad.
    menu_sticks: Vec<(GamepadId, Option<Action>)>,
    /// Menu directions the left stick took since the last poll.
    stick_actions: Vec<Action>,
    /// The rumble effects, by pad and motor: dropping one stops it.
    rumbling: Vec<(GamepadId, Motor, Effect)>,
}

impl Pads {
    pub(crate) fn start() -> Self {
        let gilrs = Gilrs::new()
            .inspect_err(|error| log::warn!("no gamepads: {error}"))
            .ok();
        if let Some(gilrs) = &gilrs {
            for (id, _) in gilrs.gamepads() {
                log_pad(gilrs, id);
            }
        }
        Self {
            gilrs,
            pressed: HashSet::new(),
            triggers_down: HashSet::new(),
            sticks_pushed: HashSet::new(),
            stick_pushes: Vec::new(),
            menu_sticks: Vec::new(),
            stick_actions: Vec::new(),
            rumbling: Vec::new(),
        }
    }

    /// Plays an effect on a pad's motor, in place of what that motor played. Pads without
    /// rumble, and those gone, are left alone.
    pub(crate) fn rumble(&mut self, pad: Pad, rumble: Rumble) {
        let found = self.find(pad).filter(Gamepad::is_ff_supported);
        let (Some(id), Some(gilrs)) = (found.map(|gamepad| gamepad.id()), self.gilrs.as_mut())
        else {
            return;
        };
        let effect = EffectBuilder::new()
            .add_effect(base_effect(rumble))
            .repeat(Repeat::For(ticks(rumble.shape.length)))
            .gamepads(&[id])
            .finish(gilrs)
            .and_then(|effect| effect.play().map(|()| effect));
        let effect = match effect {
            Ok(effect) => effect,
            Err(error) => {
                log::warn!("rumble: {error}");
                return;
            }
        };
        self.rumbling
            .retain(|&(was, motor, _)| (was, motor) != (id, rumble.motor));
        self.rumbling.push((id, rumble.motor, effect));
    }

    /// Every pad's rumble stops.
    pub(crate) fn stop_rumble(&mut self) {
        self.rumbling.clear();
    }

    /// Takes the events since the last frame.
    pub(crate) fn poll(&mut self) {
        self.pressed.clear();
        let Some(gilrs) = &mut self.gilrs else {
            return;
        };
        while let Some(event) = gilrs.next_event() {
            match event.event {
                EventType::ButtonPressed(button, _) => {
                    self.pressed.insert((event.id, button));
                }
                EventType::Connected => log_pad(gilrs, event.id),
                EventType::Disconnected => {
                    log::info!("gamepad gone: {}", gilrs.gamepad(event.id).name());
                }
                _ => {}
            }
        }

        // A trigger read from its axis gives no press event: its press is its crossing.
        let mut triggers_down = HashSet::new();
        for (id, pad) in gilrs.gamepads().filter(|(_, pad)| is_pad(pad)) {
            for (button, _) in TRIGGERS {
                if trigger(&pad, button) >= TRIGGER_PRESS {
                    triggers_down.insert((id, button));
                }
            }
        }
        self.pressed
            .extend(triggers_down.difference(&self.triggers_down));
        self.triggers_down = triggers_down;

        // A stick half's push is its crossing of half, as a trigger's press.
        let mut sticks_pushed = HashSet::new();
        for (id, pad) in gilrs.gamepads().filter(|(_, pad)| is_pad(pad)) {
            for axis in PadAxis::ALL {
                let value = pad.value(gilrs_axis(axis));
                for direction in Direction::ALL {
                    if direction.of(value) >= STICK_PUSH {
                        sticks_pushed.insert((id, axis, direction));
                    }
                }
            }
        }
        self.stick_pushes = sticks_pushed
            .difference(&self.sticks_pushed)
            .copied()
            .collect();
        self.sticks_pushed = sticks_pushed;

        // The stick moves the menus' focus once per push.
        self.stick_actions.clear();
        let mut sticks = Vec::new();
        for (id, pad) in gilrs.gamepads().filter(|(_, pad)| is_pad(pad)) {
            let now = stick_direction(&pad);
            let before = self
                .menu_sticks
                .iter()
                .find(|(was, _)| *was == id)
                .and_then(|(_, action)| *action);
            if let Some(action) = now
                && before != now
            {
                self.stick_actions.push(action);
            }
            sticks.push((id, now));
        }
        self.menu_sticks = sticks;
    }

    /// What a pad gave since the last poll, for an action waiting on the controls screen: a
    /// button or trigger pressed, else a stick half pushed.
    pub(crate) fn captured(&self) -> Option<Source> {
        let gilrs = self.gilrs.as_ref()?;
        let button = self.pressed.iter().find_map(|&(id, button)| {
            Some(Source::PadButton {
                pad: pad_of(gilrs, id)?,
                button: PadButton::ALL
                    .into_iter()
                    .find(|&pad_button| gilrs_button(pad_button) == button)?,
            })
        });
        button.or_else(|| {
            self.stick_pushes.iter().find_map(|&(id, axis, direction)| {
                Some(Source::PadAxis {
                    pad: pad_of(gilrs, id)?,
                    axis,
                    direction,
                })
            })
        })
    }

    /// The connected pad a binding names: the n-th connected one of its model.
    fn find(&self, pad: Pad) -> Option<Gamepad<'_>> {
        let gilrs = self.gilrs.as_ref()?;
        gilrs
            .gamepads()
            .filter(|(_, gamepad)| is_pad(gamepad) && gamepad.uuid() == pad.uuid)
            .nth(usize::from(pad.number) - 1)
            .map(|(_, gamepad)| gamepad)
    }

    fn value(&self, source: Source) -> f32 {
        match source {
            Source::Key(_) => 0.0,
            Source::PadButton { pad, button } => self
                .find(pad)
                .map_or(0.0, |gamepad| trigger(&gamepad, gilrs_button(button))),
            Source::PadAxis {
                pad,
                axis,
                direction,
            } => self
                .find(pad)
                .map_or(0.0, |gamepad| direction.of(gamepad.value(gilrs_axis(axis)))),
        }
    }

    fn was_pressed(&self, source: Source) -> bool {
        let Source::PadButton { pad, button } = source else {
            return false;
        };
        self.find(pad)
            .is_some_and(|gamepad| self.pressed.contains(&(gamepad.id(), gilrs_button(button))))
    }

    /// The menu actions any pad gave this frame: the D-pad and the left stick move, A
    /// activates, B goes back.
    pub(crate) fn menu_actions(&self) -> Vec<Action> {
        let mut actions: Vec<Action> = self
            .pressed
            .iter()
            .filter_map(|(_, button)| match button {
                Button::DPadUp => Some(Action::Up),
                Button::DPadDown => Some(Action::Down),
                Button::DPadLeft => Some(Action::Left),
                Button::DPadRight => Some(Action::Right),
                Button::South => Some(Action::Activate),
                Button::East => Some(Action::Escape),
                _ => None,
            })
            .collect();
        actions.extend(&self.stick_actions);
        actions
    }

    /// A pad's button went down this frame: films end.
    pub(crate) fn any_pressed(&self) -> bool {
        !self.pressed.is_empty()
    }

    /// A pad's Start went down at the last poll: the race's Escape.
    pub(crate) fn start_pressed(&self) -> bool {
        self.went_down(Button::Start)
    }

    /// The pads whose Back went down at the last poll: the race's next camera, of the pad's
    /// player.
    pub(crate) fn backs_pressed(&self) -> Vec<Pad> {
        let Some(gilrs) = &self.gilrs else {
            return Vec::new();
        };
        self.pressed
            .iter()
            .filter(|&&(_, button)| button == Button::Select)
            .filter_map(|&(id, _)| pad_of(gilrs, id))
            .collect()
    }

    fn went_down(&self, wanted: Button) -> bool {
        self.pressed.iter().any(|&(_, button)| button == wanted)
    }

    /// A pad's A is held: repeating options repeat.
    pub(crate) fn activate_held(&self) -> bool {
        self.any_held(&[Button::South])
    }

    /// A pad's menu key is held (the help screen shows while one is).
    pub(crate) fn menu_keys_held(&self) -> bool {
        self.any_held(&MENU_BUTTONS)
    }

    fn any_held(&self, buttons: &[Button]) -> bool {
        self.gilrs.as_ref().is_some_and(|gilrs| {
            gilrs
                .gamepads()
                .any(|(_, pad)| buttons.iter().any(|&button| pad.is_pressed(button)))
        })
    }
}

/// Logs a pad as `controls.toml` names it.
/// A rumble as gilrs plays it: the motor at its strength, rising and falling from nothing.
fn base_effect(rumble: Rumble) -> BaseEffect {
    let magnitude = (rumble.strength.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
    let kind = match rumble.motor {
        Motor::Strong => BaseEffectType::Strong { magnitude },
        Motor::Weak => BaseEffectType::Weak { magnitude },
    };
    let shape = rumble.shape;
    BaseEffect {
        kind,
        scheduling: Replay {
            after: ticks(Duration::ZERO),
            play_for: ticks(shape.length),
            with_delay: ticks(Duration::ZERO),
        },
        envelope: Envelope {
            attack_length: ticks(shape.attack),
            attack_level: 0.0,
            fade_length: ticks(shape.fade),
            fade_level: 0.0,
        },
    }
}

fn ticks(duration: Duration) -> Ticks {
    Ticks::from_ms(duration.as_millis() as u32)
}

fn log_pad(gilrs: &Gilrs, id: GamepadId) {
    let gamepad = gilrs.gamepad(id);
    match pad_of(gilrs, id) {
        Some(pad) => log::info!("gamepad {pad}: {}", gamepad.name()),
        None => log::info!("gamepad without a mapping, not used: {}", gamepad.name()),
    }
}

/// A connected gamepad as a binding names it: its model and its place among that model's;
/// `None` if it is not a pad.
fn pad_of(gilrs: &Gilrs, id: GamepadId) -> Option<Pad> {
    let gamepad = gilrs.gamepad(id);
    if !is_pad(&gamepad) {
        return None;
    }
    let uuid = gamepad.uuid();
    let earlier = gilrs
        .gamepads()
        .take_while(|(other, _)| *other != id)
        .filter(|(_, pad)| is_pad(pad) && pad.uuid() == uuid)
        .count();
    Some(Pad {
        uuid,
        number: u8::try_from(earlier + 1).unwrap_or(u8::MAX),
    })
}

/// A gamepad in the standard layout: one gilrs has a mapping for. Others are left to raw
/// devices *(not in yet)*.
fn is_pad(gamepad: &Gamepad<'_>) -> bool {
    gamepad.mapping_source() != MappingSource::None
}

/// A button's value; a trigger the pad reports as a Z axis reads from that axis.
fn trigger(pad: &Gamepad<'_>, button: Button) -> f32 {
    let axis = TRIGGERS
        .iter()
        .find(|&&(trigger, _)| trigger == button && pad.button_code(trigger).is_none())
        .map(|&(_, axis)| axis);
    match axis {
        Some(axis) => z_trigger(pad.axis_data(axis).map(gilrs::ev::state::AxisData::value)),
        None => pad
            .button_data(button)
            .map_or(0.0, gilrs::ev::state::ButtonData::value),
    }
}

/// A Z axis as a trigger: −1 released, +1 full; no value before its first move.
fn z_trigger(value: Option<f32>) -> f32 {
    value.map_or(0.0, |z| f32::midpoint(z, 1.0).clamp(0.0, 1.0))
}

/// Where the left stick points, for the menus.
fn stick_direction(pad: &Gamepad<'_>) -> Option<Action> {
    let (x, y) = (
        pad.value(GilrsAxis::LeftStickX),
        pad.value(GilrsAxis::LeftStickY),
    );
    if x.abs().max(y.abs()) < STICK_MENU {
        None
    } else if x.abs() > y.abs() {
        Some(if x > 0.0 { Action::Right } else { Action::Left })
    } else {
        Some(if y > 0.0 { Action::Up } else { Action::Down })
    }
}

/// gilrs's names: the bumpers are its `LeftTrigger`, `RightTrigger`, the analog triggers its
/// `LeftTrigger2`, `RightTrigger2`.
const fn gilrs_button(button: PadButton) -> Button {
    match button {
        PadButton::A => Button::South,
        PadButton::B => Button::East,
        PadButton::X => Button::West,
        PadButton::Y => Button::North,
        PadButton::LeftBumper => Button::LeftTrigger,
        PadButton::RightBumper => Button::RightTrigger,
        PadButton::LeftTrigger => Button::LeftTrigger2,
        PadButton::RightTrigger => Button::RightTrigger2,
        PadButton::Back => Button::Select,
        PadButton::Start => Button::Start,
        PadButton::LeftStick => Button::LeftThumb,
        PadButton::RightStick => Button::RightThumb,
        PadButton::DPadUp => Button::DPadUp,
        PadButton::DPadDown => Button::DPadDown,
        PadButton::DPadLeft => Button::DPadLeft,
        PadButton::DPadRight => Button::DPadRight,
    }
}

const fn gilrs_axis(axis: PadAxis) -> GilrsAxis {
    match axis {
        PadAxis::LeftStickX => GilrsAxis::LeftStickX,
        PadAxis::LeftStickY => GilrsAxis::LeftStickY,
        PadAxis::RightStickX => GilrsAxis::RightStickX,
        PadAxis::RightStickY => GilrsAxis::RightStickY,
    }
}

/// The keyboard and the pads this frame, as the bindings read them.
pub(crate) struct Devices<'a> {
    pub(crate) rl: &'a RaylibHandle,
    pub(crate) pads: &'a Pads,
}

impl Devices<'_> {
    fn key(source: Source) -> Option<KeyboardKey> {
        match source {
            Source::Key(key) => raylib::core::input::key_from_i32(i32::from(key.code())),
            Source::PadButton { .. } | Source::PadAxis { .. } => None,
        }
    }
}

impl Snapshot for Devices<'_> {
    fn value(&self, source: Source) -> f32 {
        match Self::key(source) {
            Some(key) => f32::from(u8::from(self.rl.is_key_down(key))),
            None => self.pads.value(source),
        }
    }

    fn was_pressed(&self, source: Source) -> bool {
        match Self::key(source) {
            Some(key) => self.rl.is_key_pressed(key),
            None => self.pads.was_pressed(source),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rumble::{Playback, Shape};

    /// Every pad button has its gilrs button, none twice.
    #[test]
    fn buttons_map_one_to_one() {
        let all = PadButton::ALL;
        let mapped: HashSet<Button> = all.iter().map(|&b| gilrs_button(b)).collect();
        assert_eq!(mapped.len(), all.len());
    }

    /// A trigger as a Z axis: released at −1 and before its first move, full at +1.
    #[test]
    fn z_axis_triggers() {
        assert_eq!(z_trigger(None), 0.0);
        assert_eq!(z_trigger(Some(-1.0)), 0.0);
        assert_eq!(z_trigger(Some(0.0)), 0.5);
        assert_eq!(z_trigger(Some(1.0)), 1.0);
    }

    /// A rumble's motor, strength and times, rising from nothing and falling back.
    #[test]
    fn rumbles_become_gilrs_effects() {
        let ms = Duration::from_millis;
        let effect = base_effect(Rumble {
            motor: Motor::Weak,
            strength: 1.0,
            shape: Shape {
                length: ms(1_000),
                attack: ms(260),
                fade: ms(320),
            },
            playback: Playback::Once,
        });
        assert_eq!(
            effect.kind,
            BaseEffectType::Weak {
                magnitude: u16::MAX
            }
        );
        assert_eq!(effect.scheduling.play_for, Ticks::from_ms(1_000));
        assert_eq!(effect.envelope.attack_length, Ticks::from_ms(260));
        assert_eq!(effect.envelope.fade_length, Ticks::from_ms(320));
        assert_eq!(
            (effect.envelope.attack_level, effect.envelope.fade_level),
            (0.0, 0.0)
        );
    }
}
