// SPDX-License-Identifier: GPL-3.0-or-later
//! The setup screen's saved setups and test drive (menu 26): five slots per car from its `.prb`
//! file, Load and Save through them, and Test.
//!
//! ```text
//! panel ── Load ──▶ the used slots ── a slot ──▶ its values ──▶ panel
//!       ── Save ──▶ all five slots ── a slot, a name ──▶ saved ──▶ panel
//!       ── Test ──▶ a race alone, undamaged ──▶ panel again
//! ```

use open_pod_formats::menu::OptionKind;
use open_pod_formats::setup_slots::SetupSlots;
use open_pod_physics::DamageMode;

use crate::choice::{Outcome, RaceTrack};
use crate::edit::{Edit, Ending, Filter, Purpose};
use crate::front_end::FrontEnd;
use crate::handlers::{DISABLED, HIDDEN, SELECTABLE};

/// The setup screen's options.
pub(crate) mod options {
    pub(crate) const DEFAULT: usize = 0;
    pub(crate) const OK: usize = 3;
    pub(crate) const TEST: usize = 4;
    pub(crate) const BUTTONS: std::ops::Range<usize> = 5..15;
    pub(crate) const VALUES: std::ops::Range<usize> = 15..20;
    pub(crate) const BUDGET: usize = 20;
    pub(crate) const LEFT: usize = 21;
    pub(crate) const GRAPH: usize = 22;
    pub(crate) const FIRST_SLOT: usize = 23;
    pub(crate) const SLOTS: std::ops::Range<usize> = 23..28;
}

/// What a slot does when chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotMode {
    /// Its values become the setup.
    Load,
    /// It takes the setup under a name.
    Save,
}

impl FrontEnd {
    /// The slot boxes show the car's slot names.
    pub(crate) fn show_slot_names(&mut self) {
        let names: Vec<String> = self.catalog.cars[self.car]
            .slots
            .slots
            .iter()
            .map(|slot| slot.name.clone())
            .collect();
        for (option, name) in options::SLOTS.zip(names) {
            if let OptionKind::EditBox(edit) = &mut self.option_mut(option).kind {
                edit.text = name;
            }
        }
    }

    /// `AS_PARAM_LOAD` and `AS_PARAM_SAVE`: the panel gives way to the slots: for Load the used
    /// ones, the first focused, nothing at all without one; for Save all five, the first focused.
    /// Load marks the slots open for Escape.
    pub(crate) fn open_slots(&mut self, mode: SlotMode) {
        let used: Vec<bool> = self.catalog.cars[self.car]
            .slots
            .slots
            .iter()
            .map(|slot| slot.used)
            .collect();
        let first = match mode {
            SlotMode::Load => match used.iter().position(|&used| used) {
                Some(first) => first,
                None => return,
            },
            SlotMode::Save => 0,
        };
        self.slot_mode = mode;
        self.slots_open = mode == SlotMode::Load;
        for option in options::DEFAULT..=options::OK {
            self.set_state(option, HIDDEN);
        }
        // Test stays shown, disabled, if it was usable.
        let test = if self.option(options::TEST).state == DISABLED {
            DISABLED
        } else {
            HIDDEN
        };
        self.set_state(options::TEST, test);
        for option in options::BUTTONS {
            self.set_state(option, HIDDEN);
        }
        for option in options::VALUES {
            self.set_state(option, DISABLED);
        }
        for (option, used) in options::SLOTS.zip(used) {
            let open = mode == SlotMode::Save || used;
            self.set_state(option, if open { SELECTABLE } else { DISABLED });
        }
        self.focus_on(options::FIRST_SLOT + first);
    }

    /// `AS_FILE_MANAGE`: a used slot loads; for Save the slot's name is typed.
    pub(crate) fn choose_slot(&mut self) {
        let slot = self.focus - options::FIRST_SLOT;
        match self.slot_mode {
            SlotMode::Load => {
                let chosen = &self.catalog.cars[self.car].slots.slots[slot];
                if chosen.used {
                    self.setups[self.turns.chooser.index()][self.car] = chosen.settings;
                    self.show_setup();
                }
                self.close_slots();
            }
            SlotMode::Save => {
                let option = self.focus;
                let OptionKind::EditBox(edit) = &self.option(option).kind else {
                    return;
                };
                let (text, length) = (edit.text.clone(), edit.length);
                self.start_typing(Edit::new(
                    option,
                    Purpose::SlotName(slot),
                    text.clone(),
                    text,
                    usize::try_from(length).unwrap_or(1),
                    Filter::Text,
                ));
            }
        }
    }

    /// The name typed for a slot: kept and not empty, the slot takes it with the setup and the file
    /// is to be written; either way the panel comes back.
    pub(crate) fn name_slot(&mut self, slot: usize, edit: &Edit, ending: Ending) {
        if ending == Ending::Kept && !edit.text.is_empty() {
            let settings = self.setups[self.turns.chooser.index()][self.car];
            let car = &mut self.catalog.cars[self.car];
            let chosen = &mut car.slots.slots[slot];
            chosen.name.clone_from(&edit.text);
            chosen.settings = settings;
            chosen.used = true;
            self.requests.saves.push(self.car);
            self.show_slot_names();
        }
        self.close_slots();
    }

    /// The panel again, OK focused.
    pub(crate) fn close_slots(&mut self) {
        for option in options::DEFAULT..options::BUTTONS.end {
            self.set_state(option, SELECTABLE);
        }
        self.set_state(options::TEST, SELECTABLE);
        for option in options::VALUES {
            self.set_state(option, SELECTABLE);
        }
        for option in [options::BUDGET, options::LEFT, options::GRAPH] {
            self.set_state(option, DISABLED);
        }
        for option in options::SLOTS {
            self.set_state(option, DISABLED);
        }
        self.slots_open = false;
        self.focus_on(options::OK);
    }

    /// `AS_TEST_TRACK`: the `Test` track with no computer drivers and no damage; afterwards the
    /// setup screen again. The track path builder takes `Test` for the chosen track while the test
    /// flag is set.
    pub(crate) fn test_drive(&mut self) -> Outcome {
        self.test_driving = true;
        let mut choice = self.race_choice();
        // Split screen: the chooser's car alone.
        if choice.second.take().is_some() {
            choice.car = self.car;
            choice.gearbox = self.gearbox;
            choice.settings = self.setups[self.turns.chooser.index()][self.car];
            choice.driver = self.turns.chooser;
        }
        choice.track = RaceTrack::Test;
        choice.options.opponents = 0;
        choice.options.damage = DamageMode::Off;
        Outcome::Race(Box::new(choice))
    }

    /// The setups saved since the last call, to be written: each car's file name and slots.
    pub fn take_saves(&mut self) -> Vec<(String, SetupSlots)> {
        let mut cars = std::mem::take(&mut self.requests.saves);
        cars.dedup();
        cars.into_iter()
            .map(|car| {
                let car = &self.catalog.cars[car];
                (car.file.clone(), car.slots.clone())
            })
            .collect()
    }
}
