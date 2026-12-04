// SPDX-License-Identifier: GPL-3.0-or-later
//! The bindings as a TOML file, `controls.toml` in the save folder:
//!
//! ```toml
//! [player1.accelerate]
//! key = "Up"
//!
//! [player1.gear_up]
//! key = "A"
//! ```
//!
//! (`accelerate = { key = "Up" }` under `[player1]` reads the same.)
//!
//! A player without a section keeps the defaults; an action missing from a section is unbound.
//! A reserved source ([`Source::is_reserved`]) makes the file an error, as on the controls screen.

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::bindings::{Bindings, Player, Source};

/// The file could not be read as bindings.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Not the file's form.
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    /// The race keeps the source for itself.
    #[error("{0} is reserved")]
    Reserved(Source),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    player1: Option<PlayerFile>,
    player2: Option<PlayerFile>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayerFile {
    accelerate: Option<Source>,
    brake: Option<Source>,
    gear_up: Option<Source>,
    gear_down: Option<Source>,
    turn_left: Option<Source>,
    turn_right: Option<Source>,
}

impl PlayerFile {
    fn of(bindings: &Bindings, player: Player) -> Self {
        let source = |action| bindings.source(player, action);
        Self {
            accelerate: source(Action::Accelerate),
            brake: source(Action::Brake),
            gear_up: source(Action::GearUp),
            gear_down: source(Action::GearDown),
            turn_left: source(Action::TurnLeft),
            turn_right: source(Action::TurnRight),
        }
    }

    const fn source(&self, action: Action) -> Option<Source> {
        match action {
            Action::Accelerate => self.accelerate,
            Action::Brake => self.brake,
            Action::GearUp => self.gear_up,
            Action::GearDown => self.gear_down,
            Action::TurnLeft => self.turn_left,
            Action::TurnRight => self.turn_right,
        }
    }
}

impl Bindings {
    /// Reads the file. A source given twice ends with the last action naming it.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let file: File = toml::from_str(text)?;
        let defaults = Self::default();
        let sections = Player::ALL.into_iter().zip([file.player1, file.player2]);
        let mut bindings = Self::unbound();

        // Defaults first: a player's own sources then take them over.
        let (given, missing): (Vec<_>, Vec<_>) =
            sections.partition(|(_, section)| section.is_some());
        for (player, _) in missing {
            for action in Action::ALL {
                if let Some(source) = defaults.source(player, action) {
                    bindings.bind(player, action, source);
                }
            }
        }
        for (player, section) in given {
            for action in Action::ALL {
                if let Some(source) = section.as_ref().and_then(|s| s.source(action)) {
                    if source.is_reserved() {
                        return Err(ConfigError::Reserved(source));
                    }
                    bindings.bind(player, action, source);
                }
            }
        }
        Ok(bindings)
    }

    /// The file's text.
    #[must_use]
    pub fn to_toml(&self) -> String {
        let file = File {
            player1: Some(PlayerFile::of(self, Player::One)),
            player2: Some(PlayerFile::of(self, Player::Two)),
        };
        toml::to_string(&file).expect("bindings are plain tables of strings")
    }
}
