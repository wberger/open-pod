// SPDX-License-Identifier: GPL-3.0-or-later
//! The car-swap screen, menu 25: a bonus car takes a race car's slot, and the race car becomes a
//! bonus car.
//!
//! ```text
//!  ┌──────┬──────┬──────┬──────┐
//!  │  5   │  6   │  7   │  8   │   the race cars' slots: one chosen     (221)
//!  ├──────┼──────┼──────┼──────┤   shows dim until chosen again
//!  │  9   │  10  │  11  │  12  │
//!  └──────┴──────┴──────┴──────┘
//!     ◀ 0    [bonus car]    1 ▶     browse the bonus cars               (222, 223)
//!  Replace 2                Reset 3   chosen slot ⇄ bonus car (224); the shipped cars (225)
//!                           Quit 4    the lists kept for the game       (220)
//! ```

use open_pod_formats::menu::OptionKind;

use crate::choice::{CarChoice, CarLists};
use crate::front_end::FrontEnd;
use crate::handlers::{DISABLED, Flow, HIDDEN, SELECTABLE};
use open_pod_frame::{SpriteDraw, SpriteMirror};

const INIT_REGLAGES_VOITURE: u16 = 44;
const QUITTER_LOAD_VOITURES: u16 = 220;
const SELECTION_NOUVELLE_VOITURE: u16 = 221;
const NLC_FLECHE_GAUCHE: u16 = 222;
const NLC_FLECHE_DROITE: u16 = 223;
const NLC_BOUTON_REPLACE: u16 = 224;
const NLC_BOUTON_RESET: u16 = 225;

/// The functions run here.
pub(crate) const FUNCTIONS: [u16; 7] = [
    INIT_REGLAGES_VOITURE,
    QUITTER_LOAD_VOITURES,
    SELECTION_NOUVELLE_VOITURE,
    NLC_FLECHE_GAUCHE,
    NLC_FLECHE_DROITE,
    NLC_BOUTON_REPLACE,
    NLC_BOUTON_RESET,
];

/// The menu.
pub(crate) const CAR_SWAP: i32 = 25;

/// Menu 25's options.
mod options {
    pub(super) const BUTTONS: std::ops::Range<usize> = 0..5;
    pub(super) const REPLACE: usize = 2;
    pub(super) const RESET: usize = 3;
    pub(super) const QUIT: usize = 4;
    /// The race cars' slots, in slot order.
    pub(super) const SLOTS: std::ops::Range<usize> = 5..13;
}

/// A car's small pictures, after its big one in the preview file (`MIMG\<car>.IMG`).
const DIM: i32 = 1;
const BRIGHT: i32 = 2;
/// The bonus car's bright picture, drawn each frame at this top-left corner.
const BONUS_PICTURE: (i32, i32) = (260, 330);

/// The screen's state.
#[derive(Clone, Debug, Default)]
pub(crate) struct CarSwap {
    /// The bonus car shown.
    bonus: usize,
    /// The slot chosen for replacing.
    chosen: Option<usize>,
    /// The race cars when the screen opened: a slot changed gets its new car's setup.
    before: Vec<String>,
    /// The lists the screen was left with, for the game to save.
    left: Option<CarLists>,
}

impl FrontEnd {
    pub(crate) fn run_car_swap(&mut self, function: u16) -> Option<Flow> {
        if !FUNCTIONS.contains(&function) {
            return None;
        }
        // Without bonus cars the screen only leaves.
        let empty = self.catalog.bonus_cars.is_empty();
        match function {
            INIT_REGLAGES_VOITURE => self.init_car_swap(),
            QUITTER_LOAD_VOITURES => self.leave_car_swap(),
            _ if empty => {}
            SELECTION_NOUVELLE_VOITURE => self.choose_car_slot(),
            NLC_FLECHE_GAUCHE => self.browse_bonus(-1),
            NLC_FLECHE_DROITE => self.browse_bonus(1),
            NLC_BOUTON_REPLACE => self.replace_car(),
            _ => self.reset_cars(),
        }
        Some(Flow::Handled)
    }

    /// `INIT_REGLAGES_VOITURE`, without the CD check: the first bonus car, no slot chosen, Replace
    /// hidden, Reset shown if the race cars are not the shipped ones.
    fn init_car_swap(&mut self) {
        self.car_swap.bonus = 0;
        self.car_swap.chosen = None;
        self.car_swap.before = files(&self.catalog.cars);
        for slot in 0..self.slot_count() {
            let preview = self.catalog.cars[slot].preview;
            self.set_slot_pictures(slot, pictures(preview, [DIM, BRIGHT, BRIGHT]));
        }

        if self.catalog.bonus_cars.is_empty() {
            for option in options::BUTTONS {
                self.set_state(option, HIDDEN);
            }
            for option in options::SLOTS {
                self.set_state(option, DISABLED);
            }
            self.set_state(options::QUIT, SELECTABLE);
            return;
        }
        for option in options::BUTTONS.chain(options::SLOTS) {
            self.set_state(option, SELECTABLE);
        }
        self.set_state(options::REPLACE, HIDDEN);
        self.show_reset();
    }

    /// `SELECTION_NOUVELLE_VOITURE`: the focused slot chosen, or let go if it was; Replace shows
    /// while one is.
    fn choose_car_slot(&mut self) {
        if let Some(chosen) = self.car_swap.chosen {
            let preview = self.catalog.cars[chosen].preview;
            self.set_slot_pictures(chosen, pictures(preview, [DIM, BRIGHT, DIM]));
        }
        let Some(slot) = self.focus.checked_sub(options::SLOTS.start) else {
            return;
        };
        if self.car_swap.chosen == Some(slot) {
            self.car_swap.chosen = None;
            self.set_state(options::REPLACE, HIDDEN);
            return;
        }
        self.car_swap.chosen = Some(slot);
        self.set_state(options::REPLACE, SELECTABLE);
        let preview = self.catalog.cars[slot].preview;
        self.set_slot_pictures(slot, pictures(preview, [DIM, DIM, BRIGHT]));
    }

    /// `NLC_FLECHE_GAUCHE` / `DROITE`: the previous or next bonus car, wrapping.
    fn browse_bonus(&mut self, by: isize) {
        let count = self.catalog.bonus_cars.len() as isize;
        self.car_swap.bonus = (self.car_swap.bonus as isize + by).rem_euclid(count) as usize;
    }

    /// `NLC_BOUTON_REPLACE`: the chosen slot's car and the bonus car change places; no slot chosen,
    /// Reset shown.
    fn replace_car(&mut self) {
        let Some(slot) = self.car_swap.chosen.take() else {
            return;
        };
        let bonus = self.car_swap.bonus;
        std::mem::swap(
            &mut self.catalog.cars[slot],
            &mut self.catalog.bonus_cars[bonus],
        );
        let preview = self.catalog.cars[slot].preview;
        self.set_slot_pictures(slot, pictures(preview, [DIM, BRIGHT, DIM]));
        self.set_state(options::REPLACE, HIDDEN);
        self.set_state(options::RESET, SELECTABLE);
    }

    /// `NLC_BOUTON_RESET`: the shipped race cars; the bonus cars become the race cars put out, in
    /// slot order, then the bonus cars not shipped as race cars. No car is lost. The chosen slot
    /// stays chosen.
    fn reset_cars(&mut self) {
        let factory = &self.catalog.factory_cars;
        let shipped = |car: &CarChoice| factory.contains(&car.file);
        let mut pool: Vec<CarChoice> = self.catalog.cars.clone();
        pool.extend(self.catalog.bonus_cars.iter().cloned());
        let Some(race) = factory
            .iter()
            .map(|file| pool.iter().find(|car| &car.file == file).cloned())
            .collect::<Option<Vec<CarChoice>>>()
        else {
            return;
        };
        let bonus = pool.iter().filter(|car| !shipped(car)).cloned().collect();

        let pictures: Vec<[i32; 3]> = (0..self.slot_count())
            .map(|slot| self.slot_pictures(slot))
            .collect();
        let old: Vec<i32> = self.catalog.cars.iter().map(|car| car.preview).collect();
        self.catalog.cars = race;
        self.catalog.bonus_cars = bonus;
        // The slots keep how they show, with their new car's pictures.
        for (slot, images) in pictures.into_iter().enumerate() {
            let preview = self.catalog.cars[slot].preview;
            self.set_slot_pictures(slot, images.map(|id| id - old[slot] + preview));
        }
        self.car_swap.bonus = 0;
        self.set_state(options::RESET, HIDDEN);
    }

    /// `QUITTER_LOAD_VOITURES`, also on Escape: with bonus cars, `DURAL` ends, a slot whose car
    /// changed gets the car's defaults as its setup, and the lists go to the game; then back.
    pub(crate) fn leave_car_swap(&mut self) {
        if !self.catalog.bonus_cars.is_empty() {
            // The cars are loaded again: `DURAL`'s chrome goes, its values stay.
            self.cheats.dural = crate::menu_codes::Dural::Ready;
            for slot in 0..self.catalog.cars.len() {
                // *Port:* both players' setups; the original's player 1's, leaving player 2 the car
                // it replaced's.
                if self.car_swap.before.get(slot) != Some(&self.catalog.cars[slot].file) {
                    for setups in &mut self.setups {
                        setups[slot] = self.catalog.cars[slot].defaults;
                    }
                }
            }
            self.car_swap.left = Some(CarLists {
                race: files(&self.catalog.cars),
                bonus: files(&self.catalog.bonus_cars),
            });
        }
        self.back();
    }

    /// The car lists the car-swap screen was left with, once.
    pub fn take_car_lists(&mut self) -> Option<CarLists> {
        self.car_swap.left.take()
    }

    /// The bonus car's picture.
    pub(crate) fn bonus_picture(&self, menu: i32) -> Option<SpriteDraw> {
        let car = (menu == CAR_SWAP)
            .then(|| self.catalog.bonus_cars.get(self.car_swap.bonus))
            .flatten()?;
        let (x, y) = BONUS_PICTURE;
        Some(SpriteDraw {
            id: car.preview + BRIGHT,
            x,
            y,
            mirror: SpriteMirror::None,
            part: None,
            size: None,
        })
    }

    /// Reset shows while the race cars are not the shipped ones.
    fn show_reset(&mut self) {
        let shipped = files(&self.catalog.cars) == self.catalog.factory_cars;
        self.set_state(options::RESET, if shipped { HIDDEN } else { SELECTABLE });
    }

    /// The slots with a car.
    fn slot_count(&self) -> usize {
        self.catalog.cars.len().min(options::SLOTS.len())
    }

    fn slot_pictures(&self, slot: usize) -> [i32; 3] {
        match self.option(options::SLOTS.start + slot).kind {
            OptionKind::Image { images } => images,
            _ => [0; 3],
        }
    }

    /// A slot's pictures: unlit when disabled, unlit, pressed (type 9).
    fn set_slot_pictures(&mut self, slot: usize, images: [i32; 3]) {
        self.option_mut(options::SLOTS.start + slot).kind = OptionKind::Image { images };
    }
}

fn files(cars: &[CarChoice]) -> Vec<String> {
    cars.iter().map(|car| car.file.clone()).collect()
}

/// A slot's pictures: its car's, by their places in the preview (`DIM`, `BRIGHT`).
fn pictures(preview: i32, places: [i32; 3]) -> [i32; 3] {
    places.map(|place| preview + place)
}
