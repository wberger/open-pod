// SPDX-License-Identifier: GPL-3.0-or-later
//! Bindings: the defaults, the commands they give, one source per action, the file.

use std::collections::{HashMap, HashSet};

use open_pod_input::{
    Action, Bindings, Command, Direction, Key, Pad, PadAxis, PadButton, Player, Snapshot, Source,
};
use open_pod_physics::{AnalogControls, Axis, Input};

/// Keys down, and those pressed this frame.
#[derive(Default)]
struct Keys {
    down: HashSet<Key>,
    pressed: HashSet<Key>,
}

impl Keys {
    fn down(keys: &[Key]) -> Self {
        Self {
            down: keys.iter().copied().collect(),
            pressed: HashSet::new(),
        }
    }

    fn pressed(keys: &[Key]) -> Self {
        Self {
            down: keys.iter().copied().collect(),
            pressed: keys.iter().copied().collect(),
        }
    }
}

impl Snapshot for Keys {
    fn value(&self, source: Source) -> f32 {
        match source {
            Source::Key(key) if self.down.contains(&key) => 1.0,
            _ => 0.0,
        }
    }

    fn was_pressed(&self, source: Source) -> bool {
        matches!(source, Source::Key(key) if self.pressed.contains(&key))
    }
}

/// Pads' values by source.
#[derive(Default)]
struct Pads(HashMap<Source, f32>);

impl Snapshot for Pads {
    fn value(&self, source: Source) -> f32 {
        self.0.get(&source).copied().unwrap_or_default()
    }

    fn was_pressed(&self, _: Source) -> bool {
        false
    }
}

const PAD: Pad = Pad {
    uuid: [7; 16],
    number: 1,
};

fn button(button: PadButton) -> Source {
    Source::PadButton { pad: PAD, button }
}

fn stick(direction: Direction) -> Source {
    Source::PadAxis {
        pad: PAD,
        axis: PadAxis::LeftStickX,
        direction,
    }
}

/// Player 1 on a pad: the stick steers, the triggers are pedals.
fn on_a_pad() -> Bindings {
    let mut bindings = Bindings::default();
    bindings.bind(
        Player::One,
        Action::Accelerate,
        button(PadButton::RightTrigger),
    );
    bindings.bind(Player::One, Action::Brake, button(PadButton::LeftTrigger));
    bindings.bind(Player::One, Action::GearUp, button(PadButton::RightBumper));
    bindings.bind(Player::One, Action::TurnLeft, stick(Direction::Negative));
    bindings.bind(Player::One, Action::TurnRight, stick(Direction::Positive));
    bindings
}

fn amount(axis: Axis) -> f32 {
    match axis {
        Axis::Analog(amount) => amount.to_f32(),
        Axis::Digital => panic!("digital"),
    }
}

fn key(name: &str) -> Source {
    Source::Key(Key::from_name(name).unwrap())
}

/// Player 1 drives with the original's keys, player 2 with I / K / J / L and U / O.
#[test]
fn defaults() {
    let bindings = Bindings::default();
    let names = |player| {
        Action::ALL.map(|action| match bindings.source(player, action) {
            Some(Source::Key(key)) => key.to_string(),
            other => format!("{other:?}"),
        })
    };
    assert_eq!(
        names(Player::One),
        ["Up", "Down", "A", "Z", "Left", "Right"]
    );
    assert_eq!(names(Player::Two), ["I", "K", "U", "O", "J", "L"]);
}

/// Held keys give flags while down; gear keys only when pressed.
#[test]
fn commands() {
    let bindings = Bindings::default();
    let held = Keys::down(&[Key::UP, Key::LEFT, Key::A]);
    assert_eq!(
        bindings.command(Player::One, &held),
        Command {
            held: Input::ACCELERATE | Input::LEFT,
            presses: 0,
            ..Command::default()
        }
    );
    let pressed = Keys::pressed(&[Key::Z, Key::DOWN]);
    assert_eq!(
        bindings.command(Player::One, &pressed),
        Command {
            held: Input::BRAKE,
            presses: Input::GEAR_DOWN,
            ..Command::default()
        }
    );

    // Each player reads its own keys.
    assert_eq!(bindings.command(Player::Two, &held), Command::default());
    let two = Keys::down(&[Key::I, Key::L]);
    assert_eq!(
        bindings.command(Player::Two, &two).held,
        Input::ACCELERATE | Input::RIGHT
    );
}

/// A source bound again leaves its old action, whichever player had it.
#[test]
fn a_source_drives_one_action() {
    let mut bindings = Bindings::default();
    bindings.bind(Player::One, Action::Brake, Source::Key(Key::UP));
    assert_eq!(bindings.source(Player::One, Action::Accelerate), None);
    assert_eq!(
        bindings.source(Player::One, Action::Brake),
        Some(Source::Key(Key::UP))
    );

    bindings.bind(Player::Two, Action::Accelerate, Source::Key(Key::UP));
    assert_eq!(bindings.source(Player::One, Action::Brake), None);
    assert_eq!(
        bindings.command(Player::Two, &Keys::down(&[Key::UP])).held,
        Input::ACCELERATE
    );
    assert_eq!(
        bindings.command(Player::One, &Keys::down(&[Key::UP])).held,
        0
    );
}

/// The file gives back what was written, unbound actions included.
#[test]
fn file_round_trip() {
    let mut bindings = Bindings::default();
    bindings.bind(Player::One, Action::GearUp, key("Left shift"));
    bindings.unbind(Player::Two, Action::Brake);
    let text = bindings.to_toml();
    assert!(
        text.contains("[player1.gear_up]\nkey = \"Left shift\""),
        "{text}"
    );
    assert_eq!(Bindings::from_toml(&text).unwrap(), bindings);
}

/// A player without a section keeps the defaults, minus what the other player took.
#[test]
fn missing_players_keep_the_defaults() {
    let bindings = Bindings::from_toml("[player1]\naccelerate = { key = \"I\" }\n").unwrap();
    assert_eq!(
        bindings.source(Player::One, Action::Accelerate),
        Some(key("I"))
    );
    assert_eq!(bindings.source(Player::One, Action::Brake), None);
    assert_eq!(bindings.source(Player::Two, Action::Accelerate), None);
    assert_eq!(bindings.source(Player::Two, Action::Brake), Some(key("K")));
    assert_eq!(Bindings::from_toml("").unwrap(), Bindings::default());
}

/// Unknown keys, actions and sections are errors, not silently dropped.
#[test]
fn bad_files_are_errors() {
    for text in [
        "[player1]\naccelerate = { key = \"Pedal\" }\n",
        "[player1]\nhorn = { key = \"H\" }\n",
        "[player3]\n",
        "[player1]\naccelerate = \"Up\"\n",
    ] {
        assert!(Bindings::from_toml(text).is_err(), "{text}");
    }
}

/// The race's own keys and a pad's Back and Start are errors: the controls screen refuses them.
#[test]
fn reserved_sources_are_errors() {
    for (source, reserved) in [
        (key("F2"), true),
        (button(PadButton::Start), true),
        (button(PadButton::Back), true),
        (key("F10"), false),
        (button(PadButton::B), false),
    ] {
        let mut bindings = Bindings::default();
        bindings.bind(Player::Two, Action::Brake, source);
        let read = Bindings::from_toml(&bindings.to_toml());
        assert_eq!(read.is_err(), reserved, "{source}");
    }
}

/// A pad belongs to the player with a source on it; one on none to nobody.
#[test]
fn a_pad_belongs_to_its_player() {
    let mut bindings = Bindings::default();
    let other = Pad { number: 2, ..PAD };
    assert_eq!(bindings.player_of_pad(PAD), None);
    bindings.bind(Player::Two, Action::Brake, button(PadButton::A));
    assert_eq!(bindings.player_of_pad(PAD), Some(Player::Two));
    assert_eq!(bindings.player_of_pad(other), None);
    assert_eq!(on_a_pad().player_of_pad(PAD), Some(Player::One));
}

/// Keys give no amounts: the physics drives on the flags.
#[test]
fn keys_are_digital() {
    let command = Bindings::default().command(Player::One, &Keys::down(&[Key::UP, Key::LEFT]));
    assert_eq!(command.analog, AnalogControls::DIGITAL);
}

/// Triggers are pedals by their travel past the dead zone and set their flags; the stick steers by
/// its deflection squared (the original's joystick: the fourth power, too twitchy on a pad).
#[test]
fn pads_give_amounts() {
    let bindings = on_a_pad();
    let pads = Pads(HashMap::from([
        (button(PadButton::RightTrigger), 0.525),
        (stick(Direction::Negative), 0.5),
    ]));
    let command = bindings.command(Player::One, &pads);
    assert_eq!(command.held, Input::ACCELERATE | Input::LEFT);
    assert!((amount(command.analog.throttle) - 0.5).abs() < 1e-4);
    assert_eq!(amount(command.analog.brake), 0.0);
    assert!((amount(command.analog.steer) + 0.25).abs() < 1e-4);

    let full_right = Pads(HashMap::from([(stick(Direction::Positive), 1.0)]));
    let command = bindings.command(Player::One, &full_right);
    assert_eq!(amount(command.analog.steer), 1.0);
    assert_eq!(command.held, Input::RIGHT);
}

/// A trigger at rest reads a little above 0 (an Xbox pad: 0.001): it neither holds the
/// action nor gives an amount; pressed full it still gives 1.
#[test]
fn triggers_at_rest_are_released() {
    let bindings = on_a_pad();
    let resting = Pads(HashMap::from([
        (button(PadButton::RightTrigger), 0.001),
        (button(PadButton::LeftTrigger), 0.03),
    ]));
    let command = bindings.command(Player::One, &resting);
    assert_eq!(command.held, 0);
    assert_eq!(amount(command.analog.throttle), 0.0);
    assert_eq!(amount(command.analog.brake), 0.0);

    let full = Pads(HashMap::from([(button(PadButton::RightTrigger), 1.0)]));
    assert_eq!(
        amount(bindings.command(Player::One, &full).analog.throttle),
        1.0
    );
}

/// A stick half as a pedal is full at half travel, as the original's joystick.
#[test]
fn a_stick_pedal_is_full_at_half_travel() {
    let mut bindings = Bindings::default();
    let up = Source::PadAxis {
        pad: PAD,
        axis: PadAxis::LeftStickY,
        direction: Direction::Positive,
    };
    bindings.bind(Player::One, Action::Accelerate, up);
    let amount_at = |value| {
        amount(
            bindings
                .command(Player::One, &Pads(HashMap::from([(up, value)])))
                .analog
                .throttle,
        )
    };
    assert!((amount_at(0.25) - 0.5).abs() < 1e-4);
    assert_eq!(amount_at(0.5), 1.0);
    assert_eq!(amount_at(0.9), 1.0);
}

/// A key on one steering half and a stick on the other: steering by amount, the key full.
#[test]
fn mixed_steering() {
    let mut bindings = on_a_pad();
    bindings.bind(Player::One, Action::TurnLeft, Source::Key(Key::LEFT));
    let pads = Pads(HashMap::from([(stick(Direction::Positive), 0.5)]));
    assert!((amount(bindings.command(Player::One, &pads).analog.steer) - 0.25).abs() < 1e-4);
}

/// Pad sources read back from the file.
#[test]
fn pads_in_the_file() {
    let bindings = on_a_pad();
    let text = bindings.to_toml();
    assert!(text.contains("button = \"RT\""), "{text}");
    assert!(text.contains("axis = \"Left stick X\""), "{text}");
    assert!(text.contains("direction = \"negative\""), "{text}");
    assert_eq!(Bindings::from_toml(&text).unwrap(), bindings);
}

/// The controls screen's names: a key's, a pad's control, the pad's number from the second.
#[test]
fn source_names() {
    let second = Pad { number: 2, ..PAD };
    let names = [
        (key("Left shift"), "Left shift"),
        (button(PadButton::RightTrigger), "Pad RT"),
        (button(PadButton::DPadUp), "Pad D-pad up"),
        (stick(Direction::Negative), "Pad LS left"),
        (
            Source::PadAxis {
                pad: PAD,
                axis: PadAxis::RightStickY,
                direction: Direction::Positive,
            },
            "Pad RS up",
        ),
        (
            Source::PadButton {
                pad: second,
                button: PadButton::A,
            },
            "Pad 2 A",
        ),
    ];
    for (source, name) in names {
        assert_eq!(source.to_string(), name);
    }
}
