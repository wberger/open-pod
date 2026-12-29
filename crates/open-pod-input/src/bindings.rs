// SPDX-License-Identifier: GPL-3.0-or-later
//! Who binds what: one source per player and action, as the original's controls screen.

use std::fmt;

use open_pod_math::Fixed;
use open_pod_options::{AnalogControls, Axis, Input};
use serde::{Deserialize, Serialize};

use crate::action::{Action, Trigger};
use crate::key::Key;
use crate::pad::{Direction, Pad, PadAxis, PadButton, Way};
use crate::shaping;

/// A player: two can race on one machine (split screen).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Player {
    /// The first.
    One,
    /// The second.
    Two,
}

impl Player {
    /// Both.
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    /// Its place: 0 for player 1, 1 for player 2.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The other player.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::One => Self::Two,
            Self::Two => Self::One,
        }
    }
}

/// What an action is bound to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A keyboard key.
    Key(Key),
    /// A pad's button or trigger.
    PadButton {
        /// The pad.
        pad: Pad,
        /// The button.
        button: PadButton,
    },
    /// Half of a pad's stick axis.
    PadAxis {
        /// The pad.
        pad: Pad,
        /// The axis.
        axis: PadAxis,
        /// The half.
        direction: Direction,
    },
}

/// A pad's control as its name is made: the pad, the control (`LS`, `RT`, `D-pad`) and its
/// way, if it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadControl {
    /// The pad.
    pub pad: Pad,
    /// The control's name.
    pub control: &'static str,
    /// Where it points: a stick half, a D-pad button.
    pub way: Option<Way>,
}

impl Source {
    /// Whether the race keeps it for itself: [`Key::RESERVED`], a pad's Back (camera) and
    /// Start (Escape).
    #[must_use]
    pub fn is_reserved(self) -> bool {
        match self {
            Self::Key(key) => key.is_reserved(),
            Self::PadButton { button, .. } => {
                matches!(button, PadButton::Back | PadButton::Start)
            }
            Self::PadAxis { .. } => false,
        }
    }

    /// The pad it is on; `None` for a key.
    #[must_use]
    pub const fn pad(self) -> Option<Pad> {
        match self {
            Self::Key(_) => None,
            Self::PadButton { pad, .. } | Self::PadAxis { pad, .. } => Some(pad),
        }
    }

    /// A pad's source as its name is made; `None` for a key.
    #[must_use]
    pub const fn pad_control(self) -> Option<PadControl> {
        let (pad, control, way) = match self {
            Self::Key(_) => return None,
            Self::PadButton { pad, button } => (pad, button.name(), button.way()),
            Self::PadAxis {
                pad,
                axis,
                direction,
            } => (pad, axis.name(), Some(axis.way(direction))),
        };
        Some(PadControl { pad, control, way })
    }
}

/// The English name: the key's, or `Pad`, the pad's number from the second, the control and
/// its way: `Up`, `Pad RT`, `Pad 2 LS left`, `Pad D-pad up`.
impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(PadControl { pad, control, way }) = self.pad_control() else {
            return match self {
                Self::Key(key) => write!(f, "{key}"),
                Self::PadButton { .. } | Self::PadAxis { .. } => Ok(()),
            };
        };
        f.write_str("Pad")?;
        if pad.number > 1 {
            write!(f, " {}", pad.number)?;
        }
        write!(f, " {control}")?;
        if let Some(way) = way {
            write!(f, " {}", way.name())?;
        }
        Ok(())
    }
}

/// The devices' state this frame, as the window or a test sees it.
pub trait Snapshot {
    /// How far the source is pushed, 0 … 1: keys and buttons 0 or 1, a stick its half's
    /// deflection; 0 for a device not connected.
    fn value(&self, source: Source) -> f32;
    /// The source went down this frame.
    fn was_pressed(&self, source: Source) -> bool;
}

/// A player's controls this frame: input flags held, gear presses, and the analog controls, which
/// set their flags too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Command {
    /// The actions held.
    pub held: Input,
    /// The actions pressed this frame.
    pub presses: Input,
    /// Steering and pedals by amount; digital on keys.
    pub analog: AnalogControls,
}

/// One player's sources, by action; `None` unbound.
type Slots = [Option<Source>; Action::ALL.len()];

/// Both players' bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings {
    players: [Slots; Player::ALL.len()],
}

impl Default for Bindings {
    /// Player 1: the original's keys (arrows, A / Z, positional); player 2: I / K / J / L, U / O.
    fn default() -> Self {
        let keys = |keys: [Key; 6]| keys.map(|key| Some(Source::Key(key)));
        Self {
            players: [
                keys([Key::UP, Key::DOWN, Key::A, Key::Z, Key::LEFT, Key::RIGHT]),
                keys([Key::I, Key::K, Key::U, Key::O, Key::J, Key::L]),
            ],
        }
    }
}

impl Bindings {
    /// Nothing bound.
    #[must_use]
    pub const fn unbound() -> Self {
        Self {
            players: [[None; Action::ALL.len()]; Player::ALL.len()],
        }
    }

    /// The source of a player's action.
    #[must_use]
    pub fn source(&self, player: Player, action: Action) -> Option<Source> {
        self.players[player.index()][action.index()]
    }

    /// Binds a source, taking it from any other action of either player: one source drives one
    /// action of one player *(the original only cleared it within one device's table)*.
    pub fn bind(&mut self, player: Player, action: Action, source: Source) {
        for slot in self.players.iter_mut().flatten() {
            if *slot == Some(source) {
                *slot = None;
            }
        }
        self.players[player.index()][action.index()] = Some(source);
    }

    /// The player driving with a pad: the first whose actions it has a source of.
    #[must_use]
    pub fn player_of_pad(&self, pad: Pad) -> Option<Player> {
        Player::ALL.into_iter().find(|&player| {
            self.players[player.index()]
                .iter()
                .flatten()
                .any(|source| source.pad() == Some(pad))
        })
    }

    /// The pads a player drives with, each once, in the order of the actions.
    #[must_use]
    pub fn pads_of(&self, player: Player) -> Vec<Pad> {
        let mut pads = Vec::new();
        let sources = self.players[player.index()].iter().flatten();
        for pad in sources.filter_map(|source| source.pad()) {
            if !pads.contains(&pad) {
                pads.push(pad);
            }
        }
        pads
    }

    /// Leaves a player's action unbound.
    pub fn unbind(&mut self, player: Player, action: Action) {
        self.players[player.index()][action.index()] = None;
    }

    /// The player's command from the devices: the flags of what is held or pressed, and the
    /// amounts of the analog controls.
    #[must_use]
    pub fn command(&self, player: Player, devices: &impl Snapshot) -> Command {
        let mut command = Command::default();
        for action in Action::ALL {
            let Some(source) = self.source(player, action) else {
                continue;
            };
            match action.trigger() {
                Trigger::Held if shaping::is_on(source, devices.value(source)) => {
                    command.held |= action.flag();
                }
                Trigger::Pressed if devices.was_pressed(source) => {
                    command.presses |= action.flag();
                }
                _ => {}
            }
        }
        command.analog = AnalogControls {
            steer: self.steering(player, devices),
            throttle: self.pedal(player, Action::Accelerate, devices),
            brake: self.pedal(player, Action::Brake, devices),
        };
        command
    }

    /// Steering by amount when a turn's source gives one: right minus left, each half
    /// through its source's curve; a key's half is 0 or 1.
    fn steering(&self, player: Player, devices: &impl Snapshot) -> Axis {
        let halves = [Action::TurnLeft, Action::TurnRight].map(|action| {
            self.source(player, action)
                .map(|source| (source, devices.value(source)))
        });
        if !halves
            .iter()
            .flatten()
            .any(|(source, _)| shaping::is_analog(*source))
        {
            return Axis::Digital;
        }
        let [left, right] = halves.map(|half| half.map_or(0.0, |(s, v)| shaping::steering(s, v)));
        Axis::Analog(Fixed::from_f32(right - left))
    }

    /// A pedal by amount when its source gives one.
    fn pedal(&self, player: Player, action: Action, devices: &impl Snapshot) -> Axis {
        match self.source(player, action) {
            Some(source) if shaping::is_analog(source) => Axis::Analog(Fixed::from_f32(
                shaping::pedal(source, devices.value(source)),
            )),
            _ => Axis::Digital,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_player_has_the_other() {
        assert_eq!(Player::ALL.map(Player::other), [Player::Two, Player::One]);
        assert_eq!(Player::ALL.map(Player::index), [0, 1]);
    }

    #[test]
    fn a_player_drives_with_each_bound_pad_once() {
        let pad = |number| Pad {
            uuid: [7; 16],
            number,
        };
        let button = |number, button| Source::PadButton {
            pad: pad(number),
            button,
        };
        let mut bindings = Bindings::default();
        assert_eq!(bindings.pads_of(Player::One), []);

        bindings.bind(Player::One, Action::Accelerate, button(1, PadButton::A));
        bindings.bind(Player::One, Action::Brake, button(1, PadButton::B));
        bindings.bind(Player::One, Action::GearUp, button(2, PadButton::A));
        bindings.bind(Player::Two, Action::GearUp, button(3, PadButton::A));
        assert_eq!(bindings.pads_of(Player::One), [pad(1), pad(2)]);
        assert_eq!(bindings.pads_of(Player::Two), [pad(3)]);
    }
}
