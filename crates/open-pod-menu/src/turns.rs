// SPDX-License-Identifier: GPL-3.0-or-later
//! Two players taking turns in Time Attack: one human a run, the players' cars chosen one after the
//! other.
//!
//! ```text
//! menu 18   box 30 (three laps) or 31 (ghosts) ticked              (68)
//! cars      player 1 chooses, GO → player 2 chooses, GO → race     (41)
//! runs      three laps: GO starts with player 1, Continue passes   (256, 259)
//!           ghosts: each run passes the turn; ticking the box or
//!           leaving the results for menu 18 starts again at 1
//! ```

use open_pod_formats::menu::OptionKind;
use open_pod_hud::Players;
use open_pod_input::Player;
use open_pod_physics::Gearbox;

use crate::front_end::FrontEnd;
use crate::handlers::{Flow, SELECTABLE};

const CHOIX_TIME_ATTACK_2_JOUEURS: u16 = 68;
const CHOIX_VOITURE_JOUEUR2: u16 = 41;

/// The functions of this module.
pub(crate) const FUNCTIONS: [u16; 2] = [CHOIX_TIME_ATTACK_2_JOUEURS, CHOIX_VOITURE_JOUEUR2];

/// The players.
pub(crate) const PLAYERS: usize = 2;

/// A player's car (the slot record's +0xC0, +0xC4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlayerCar {
    pub(crate) car: usize,
    pub(crate) gearbox: Gearbox,
}

/// The turns' state.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Turns {
    /// The game-mode bit `0x10000`.
    pub(crate) players: Players,
    /// Whose run it is.
    pub(crate) racer: Player,
    /// The next ghost run is player 1's.
    restart: bool,
    /// Who chooses a car on the car menu.
    pub(crate) chooser: Player,
    /// The players' cars; the car menu works on the chooser's.
    pub(crate) cars: [PlayerCar; 2],
}

impl Turns {
    /// One player; both players' cars the first chosen.
    pub(crate) fn new(car: usize) -> Self {
        let car = PlayerCar {
            car,
            gearbox: Gearbox::Automatic,
        };
        Self {
            players: Players::One,
            racer: Player::One,
            restart: true,
            chooser: Player::One,
            cars: [car; 2],
        }
    }

    /// The other player.
    fn pass(&mut self) {
        self.racer = self.racer.other();
    }
}

impl FrontEnd {
    pub(crate) fn run_turns(&mut self, function: u16) -> Option<Flow> {
        match function {
            CHOIX_TIME_ATTACK_2_JOUEURS => self.toggle_two_players(),
            CHOIX_VOITURE_JOUEUR2 => self.second_player_chooses(),
            _ => return None,
        }
        Some(Flow::Handled)
    }

    /// `CHOIX_TIME_ATTACK_2_JOUEURS`: the box ticked, two players from player 1, GO focused if
    /// shown; unticked, one player.
    fn toggle_two_players(&mut self) {
        let option = self.focus;
        let OptionKind::CheckBox { checked, .. } = &mut self.option_mut(option).kind else {
            return;
        };
        *checked = !*checked;
        if *checked {
            self.turns.players = Players::TakingTurns;
            self.turns.restart = true;
            if self.option(crate::time_attack::GO_OPTION).state >= SELECTABLE {
                self.focus_on(crate::time_attack::GO_OPTION);
            }
        } else {
            self.turns.players = Players::One;
        }
    }

    /// Both boxes unticked, one player: a kind of run chosen.
    pub(crate) fn one_player(&mut self) {
        self.turns.players = Players::One;
    }

    /// `CHOIX_VOITURE_JOUEUR2`: player 1's car kept, player 2's on the menu; GO now starts the
    /// race.
    fn second_player_chooses(&mut self) {
        if self.turns.chooser != Player::One {
            return;
        }
        self.keep_chosen_car();
        self.choose_for(Player::Two);
        self.show_chooser();
    }

    /// The car menu's car and gearbox, the chooser's.
    pub(crate) fn keep_chosen_car(&mut self) {
        self.turns.cars[self.turns.chooser.index()] = PlayerCar {
            car: self.car,
            gearbox: self.gearbox,
        };
    }

    /// The car menu for a player: their car and gearbox on it.
    pub(crate) fn choose_for(&mut self, player: Player) {
        self.turns.chooser = player;
        let PlayerCar { car, gearbox } = self.turns.cars[player.index()];
        self.car = car;
        self.gearbox = gearbox;
    }

    /// Time Attack's GO: the cars chosen from player 1 on, whose run is first.
    pub(crate) fn first_turn(&mut self) {
        if self.turns.chooser != Player::One {
            self.keep_chosen_car();
            self.choose_for(Player::One);
        }
        self.turns.racer = Player::One;
    }

    /// Three laps' Continue: the other player's run.
    pub(crate) fn pass_turn(&mut self) {
        if self.turns.players == Players::TakingTurns {
            self.turns.pass();
        }
    }

    /// A ghost run begins: player 1's after a restart, else the other's.
    pub(crate) fn ghost_turn(&mut self) {
        if self.turns.players != Players::TakingTurns {
            return;
        }
        if std::mem::take(&mut self.turns.restart) {
            self.turns.racer = Player::One;
        } else {
            self.turns.pass();
        }
    }

    /// The ghost results left for menu 18: the next ghost run is player 1's.
    pub(crate) fn restart_turns(&mut self) {
        self.turns.restart = true;
    }

    /// Who drives the run and in which car: with two players the racer's, in split screen
    /// player 1's, else the car menu's.
    pub(crate) fn driver(&self) -> (Player, PlayerCar) {
        if self.views == open_pod_physics::Views::Split {
            return (Player::One, self.turns.cars[Player::One.index()]);
        }
        match self.turns.players {
            Players::One => (
                Player::One,
                PlayerCar {
                    car: self.car,
                    gearbox: self.gearbox,
                },
            ),
            Players::TakingTurns => (self.turns.racer, self.turns.cars[self.turns.racer.index()]),
        }
    }
}
