// SPDX-License-Identifier: GPL-3.0-or-later
//! The menus' typed codes and what they leave for the session: the mirrored tracks `MIROR` opens,
//! `ROCKET`'s budget, `DURAL`'s setup and `VALAY`'s damage.

use open_pod_formats::car::CarSettings;
use open_pod_input::Player;
use open_pod_physics::Views;

use crate::codes::{Code, Context, Key, Typed};
use crate::edit::EditKey;
use crate::front_end::FrontEnd;
use crate::handlers::{MIRROR_AVAILABLE, MIRROR_VARIABLE, OPTIONS, SELECTABLE, SETUP};
use crate::time_attack::{AttackRun, GameMode};
use crate::{CarFinish, MirrorUnlocks};

/// The setup's budget, and `ROCKET`'s.
pub(crate) const BUDGET: i32 = CarSettings::MAX_TOTAL;
const ROCKET_BUDGET: i32 = 400;
/// `DURAL`'s setup: beyond the 100 a value and the budget allow.
const DURAL: CarSettings = CarSettings {
    accelerate: 150,
    brakes: 100,
    grip: 100,
    handling: 100,
    speed: 200,
};

/// Whether `DURAL` may still act on this visit of the setup screen, or which car it chromed, until
/// the setup screen opens again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Dural {
    #[default]
    Ready,
    Used {
        /// The player who typed it.
        player: Player,
        car: usize,
    },
}

/// How far the options' damage button drops from Sector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DamageFloor {
    /// As far as the difficulty allows.
    #[default]
    Difficulty,
    /// To Off at every difficulty: `VALAY`.
    Off,
}

/// The menus' codes and what they left.
#[derive(Debug)]
pub(crate) struct MenuCheats {
    typed: Typed,
    /// Opened by `MIROR`, until a won championship keeps them.
    pub(crate) mirrors: MirrorUnlocks,
    /// The most the five setup values may sum to.
    pub(crate) budget: i32,
    pub(crate) dural: Dural,
    pub(crate) damage_floor: DamageFloor,
}

impl Default for MenuCheats {
    fn default() -> Self {
        Self {
            typed: Typed::default(),
            mirrors: MirrorUnlocks::NONE,
            budget: BUDGET,
            dural: Dural::Ready,
            damage_floor: DamageFloor::Difficulty,
        }
    }
}

impl FrontEnd {
    /// The frame's typed letters, each matched against the menus' codes. Every key goes to the
    /// history, a box's too, as the original collects them all.
    pub(crate) fn type_codes(&mut self, keys: &[EditKey]) {
        for &key in keys {
            let EditKey::Char(c) = key else { continue };
            if !c.is_ascii_alphabetic() {
                continue;
            }
            let key = Key::Letter(c.to_ascii_uppercase());
            if let Some(code) = self.cheats.typed.press(key, Context::Menu) {
                self.run_code(code);
            }
        }
    }

    /// A menu code's effect, where the original allows it.
    fn run_code(&mut self, code: Code) {
        let menu = self.menu_id();
        match code {
            Code::Rocket if menu == SETUP => self.cheats.budget = ROCKET_BUDGET,
            Code::Save if menu == crate::championship::STANDINGS => {
                self.set_state(crate::championship::SAVE_OPTION, SELECTABLE);
            }
            // The button shows at once; its state follows the track menu's next init.
            Code::Mirrored => {
                let difficulty = self.settings.difficulty;
                self.cheats.mirrors = self.cheats.mirrors.with(difficulty);
                self.poly[MIRROR_VARIABLE] = MIRROR_AVAILABLE;
            }
            Code::Dural if menu == SETUP && self.may_dural() => {
                self.cheats.dural = Dural::Used {
                    player: self.turns.chooser,
                    car: self.car,
                };
                self.setups[self.turns.chooser.index()][self.car] = DURAL;
                self.show_setup();
            }
            Code::Damage if menu == OPTIONS => {
                self.cheats.damage_floor = match self.cheats.damage_floor {
                    DamageFloor::Difficulty => DamageFloor::Off,
                    DamageFloor::Off => DamageFloor::Difficulty,
                };
            }
            _ => {}
        }
    }

    /// A car's look: chromed while `DURAL` holds it.
    pub(crate) fn finish(&self, car: usize) -> CarFinish {
        if matches!(self.cheats.dural, Dural::Used { car: chromed, .. } if chromed == car) {
            CarFinish::Chrome
        } else {
            CarFinish::Plain
        }
    }

    /// `DURAL` ends: the chrome undone, its car back to the defaults (`AS_MODELE_DEFAUT`).
    pub(crate) fn end_dural(&mut self) {
        if let Dural::Used { player, car } = self.cheats.dural {
            self.setups[player.index()][car] = self.catalog.cars[car].defaults;
        }
        self.cheats.dural = Dural::Ready;
    }

    /// `AS_MODELE_DEFAUT`: the chooser's car's defaults, ending `DURAL` when it chromed that car.
    pub(crate) fn default_setup(&mut self) {
        if matches!(self.cheats.dural, Dural::Used { car, .. } if car == self.car) {
            self.cheats.dural = Dural::Ready;
        }
        self.setups[self.turns.chooser.index()][self.car] = self.catalog.cars[self.car].defaults;
    }

    /// `DURAL` acts once a visit, with one view, not in a ghost run (game mode bit 0x100).
    fn may_dural(&self) -> bool {
        self.cheats.dural == Dural::Ready
            && self.views == Views::Single
            && self.mode != GameMode::TimeAttack(Some(AttackRun::Ghosts))
    }
}

#[cfg(test)]
mod tests {
    use open_pod_physics::{DamageMode, Difficulty};

    use super::*;
    use crate::navigation::tests::front_end;

    fn type_text(fe: &mut FrontEnd, text: &str) {
        let keys: Vec<EditKey> = text.chars().map(EditKey::Char).collect();
        fe.type_codes(&keys);
    }

    /// `MIROR` opens the mirrored tracks of the difficulty only, for the session.
    #[test]
    fn miror_opens_the_difficultys_mirrored_tracks() {
        let Some(mut fe) = front_end() else { return };
        fe.settings.mirrors = MirrorUnlocks::NONE;
        fe.settings.difficulty = Difficulty::Normal;
        assert!(!fe.mirrors_unlocked());

        type_text(&mut fe, "miror");

        assert!(fe.mirrors_unlocked());
        assert_eq!(fe.settings.mirrors, MirrorUnlocks::NONE);
        fe.settings.difficulty = Difficulty::Hard;
        assert!(!fe.mirrors_unlocked());
    }

    /// `ROCKET` raises the budget on the setup screen only.
    #[test]
    fn rocket_raises_the_budget_on_the_setup_screen() {
        let Some(mut fe) = front_end() else { return };
        type_text(&mut fe, "ROCKET");
        assert_eq!(fe.cheats.budget, BUDGET);

        fe.enter(SETUP);
        type_text(&mut fe, "ROCKET");
        assert_eq!(fe.cheats.budget, ROCKET_BUDGET);
    }

    /// A car button sets the budget back to 300, `ROCKET`'s too.
    #[test]
    fn a_car_button_ends_rockets_budget() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(SETUP);
        type_text(&mut fe, "ROCKET");
        fe.enter(crate::handlers::CARS);
        assert_eq!(fe.cheats.budget, ROCKET_BUDGET);
        fe.switch_car(1);
        assert_eq!(fe.cheats.budget, BUDGET);
    }

    /// `DURAL` sets the setup beyond its limits and chromes the car, once a visit of the
    /// setup screen.
    #[test]
    fn dural_sets_the_setup_once_a_visit() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        assert_eq!(fe.setup(), DURAL);
        assert_eq!(fe.finish(fe.car), CarFinish::Chrome);
        assert_eq!(fe.finish(fe.car + 1), CarFinish::Plain);

        fe.setups[fe.turns.chooser.index()][fe.car] = CarSettings::default();
        type_text(&mut fe, "XDURAL");
        assert_eq!(fe.setup(), CarSettings::default());

        // Back on the setup screen the chrome is undone, and `DURAL` acts again.
        fe.enter(SETUP);
        assert_eq!(fe.finish(fe.car), CarFinish::Plain);
        type_text(&mut fe, "XDURAL");
        assert_eq!(fe.setup(), DURAL);
    }

    /// `DURAL`'s setup stays when the car menu shows again: its init checks the values only in
    /// network play, as the recording shows (150 … 200 on the car menu), and its model is chromed.
    #[test]
    fn durals_setup_stays_on_the_car_menu() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(crate::handlers::CARS);
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        fe.settings.graphics.cars = crate::CarView::Model;
        fe.enter(crate::handlers::CARS);
        assert_eq!(fe.setup(), DURAL);
        // Its 3-D model chromed (the recording's car menu).
        let file = fe.catalog.cars[fe.car].file.clone();
        let views = fe.model_views();
        assert_eq!(
            views.first().map(|view| view.kind.clone()),
            Some(crate::ModelKind::Car(file, CarFinish::Chrome))
        );
    }

    /// The main menu ends `DURAL` (`INIT_MENU_0`): the chrome undone and the car back to its
    /// defaults, so it cannot be carried into a ghost run.
    #[test]
    fn the_main_menu_ends_dural() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        let car = fe.car;
        fe.enter(crate::front_end::TOP_MENU);
        assert_eq!(fe.finish(car), CarFinish::Plain);
        assert_eq!(
            fe.setups[fe.turns.chooser.index()][car],
            fe.catalog.cars[car].defaults
        );
    }

    /// Opening the setup screen again ends `DURAL` too: its values back to the car's defaults.
    #[test]
    fn the_setup_screen_again_ends_dural() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        fe.enter(crate::handlers::CARS);
        fe.enter(SETUP);
        assert_eq!(fe.setup(), fe.catalog.cars[fe.car].defaults);
    }

    /// A car button leaving `DURAL`'s car resets its setup through `AS_MODELE_DEFAUT`, which ends
    /// `DURAL`.
    #[test]
    fn a_car_button_ends_dural() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        let car = fe.car;
        fe.enter(crate::handlers::CARS);
        fe.switch_car(1);
        assert_eq!(fe.finish(car), CarFinish::Plain);
        assert_eq!(
            fe.setups[fe.turns.chooser.index()][car],
            fe.catalog.cars[car].defaults
        );
    }

    /// The setup screen's Default ends `DURAL` (`AS_MODELE_DEFAUT`).
    #[test]
    fn default_ends_dural() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        crate::navigation::tests::click(&mut fe, crate::setups::options::DEFAULT);
        assert_eq!(fe.finish(fe.car), CarFinish::Plain);
        assert_eq!(fe.setup(), fe.catalog.cars[fe.car].defaults);
    }

    /// Leaving the car swap with bonus cars ends `DURAL`: its flag cleared, the cars reloaded; the
    /// setup stays.
    #[test]
    fn leaving_the_car_swap_ends_dural() {
        let Some(mut fe) = front_end() else { return };
        fe.catalog.bonus_cars = vec![fe.catalog.cars[0].clone()];
        fe.enter(SETUP);
        type_text(&mut fe, "DURAL");
        fe.enter(crate::car_swap::CAR_SWAP);
        fe.leave_car_swap();
        assert_eq!(fe.finish(fe.car), CarFinish::Plain);
        assert_eq!(fe.setup(), DURAL);
    }

    /// `VALAY` lets the damage drop to Off from Sector at Hard.
    #[test]
    fn valay_lets_the_damage_go_off() {
        let Some(mut fe) = front_end() else { return };
        fe.enter(OPTIONS);
        fe.settings.difficulty = Difficulty::Hard;
        fe.settings.damage = DamageMode::Local;
        fe.step_damage();
        assert_eq!(fe.settings.damage, DamageMode::Local);

        type_text(&mut fe, "VALAY");
        fe.step_damage();
        assert_eq!(fe.settings.damage, DamageMode::Off);
    }
}
