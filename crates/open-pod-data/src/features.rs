// SPDX-License-Identifier: GPL-3.0-or-later
//! What the data's release offers, decided once at start. The front end asks for features, not
//! for releases: OEM offers fewer than POD Gold.
//!
//! ```text
//!  data ─► GameData::features ─► Features ─┬─ seats, mirrors, film frame: asked where used
//!                                          ├─ patches: option states set after a menu's init
//!                                          └─ moves: options the adapter renumbered
//! ```

/// *Port:* the function OEM's CHANGE PLAYER NAME runs (its 206, later `DEC_CONC`): the focus to
/// player 1's name box. Clear of the original's 256 function ids.
pub const FOCUS_PLAYER_NAME: u16 = 256 + 206;

/// Whether the release offers something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Offer {
    /// There.
    #[default]
    Offered,
    /// Not there; its buttons hidden or torn out.
    Absent,
}

/// How many humans can play on one machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Seats {
    /// Player 1 alone.
    One,
    /// Split screen, two players' names and controls.
    #[default]
    Two,
}

/// Where the Time Attack results of three laps and ghost runs lead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResultsExit {
    /// Time Attack's menu, for the next run.
    #[default]
    TimeAttack,
    /// The main menu, as free practice's.
    MainMenu,
}

/// An option's state, as the menu file stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionState {
    /// Not drawn.
    Hidden,
    /// Drawn, not chosen.
    Disabled,
    /// Drawn and chosen.
    Selectable,
}

impl OptionState {
    /// The menu file's value.
    #[must_use]
    pub const fn value(self) -> i32 {
        match self {
            Self::Hidden => -1,
            Self::Disabled => 0,
            Self::Selectable => 1,
        }
    }
}

/// An option state set after a menu's init: the release's own buttons and plates over the later
/// release's init.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatePatch {
    /// The menu id.
    pub menu: i32,
    /// The option's number.
    pub option: usize,
    /// Its state.
    pub state: OptionState,
}

/// An option the adapter renumbered: the original's number and the new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptionMove {
    /// The menu id.
    pub menu: i32,
    /// The original's number.
    pub from: usize,
    /// The new number.
    pub to: usize,
}

/// What the release offers. The default is POD Gold's: everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Features {
    /// The humans on one machine.
    pub seats: Seats,
    /// The mirrored tracks.
    pub mirrors: Offer,
    /// The 3dfx build's frame around the intro and the outros.
    pub film_frame: Offer,
    /// Where Time Attack's results lead.
    pub results_exit: ResultsExit,
    /// Option states set after a menu's init.
    pub patches: Vec<StatePatch>,
    /// Options the adapter renumbered.
    pub moves: Vec<OptionMove>,
}

impl Features {
    /// The patches of a menu.
    pub fn patches_of(&self, menu: i32) -> impl Iterator<Item = &StatePatch> {
        self.patches.iter().filter(move |p| p.menu == menu)
    }

    /// An option's number after the moves: `option` is the original's.
    #[must_use]
    pub fn moved(&self, menu: i32, option: usize) -> usize {
        self.moves
            .iter()
            .find(|m| m.menu == menu && m.from == option)
            .map_or(option, |m| m.to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_renumbers_only_its_option() {
        let features = Features {
            moves: vec![OptionMove {
                menu: 10,
                from: 8,
                to: 27,
            }],
            ..Features::default()
        };
        assert_eq!(
            (
                features.moved(10, 8),
                features.moved(10, 7),
                features.moved(0, 8)
            ),
            (27, 7, 8)
        );
    }
}
