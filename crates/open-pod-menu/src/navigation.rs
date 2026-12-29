// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving the focus by keys: arrows follow the options' links, Tab steps through the list.

use crate::front_end::{Action, FrontEnd};
use crate::menu_id::MenuId;

/// A link to the option focused before.
const PREVIOUS_FOCUS: i16 = 999;
/// Links followed past unselectable options before giving up.
const MOST_HOPS: usize = 200;

impl FrontEnd {
    /// An arrow: the focused option's link in that direction. Link 999 goes back to the option
    /// focused before, by the main loop's rules. Otherwise the links are followed past options that
    /// cannot be chosen; a chain that comes back, or runs 200 hops, ends on the menu's first option
    /// that can.
    pub(crate) fn step(&mut self, action: Action) {
        let start = self.focus;
        let link = self.link(start, action);
        if link == PREVIOUS_FOCUS {
            let back = previous_focus(self.menu_id(), action, self.previous_focus);
            self.focus_on(back);
            return;
        }
        let Some(mut at) = self.linked(link) else {
            return;
        };
        if at == start {
            return;
        }
        for _ in 1..MOST_HOPS {
            if self.option(at).state.is_selectable() {
                self.focus_on(at);
                return;
            }
            match self.linked(self.link(at, action)) {
                Some(next) if next != start => at = next,
                Some(_) => break,
                None => return,
            }
        }
        if let Some(first) = self.first_selectable() {
            self.focus_on(first);
        }
    }

    fn link(&self, option: usize, action: Action) -> i16 {
        let links = self.option(option).links;
        match action {
            Action::Up => links.up,
            Action::Down => links.down,
            Action::Left => links.left,
            _ => links.right,
        }
    }

    /// The option a link names, if it is one of the menu's.
    fn linked(&self, link: i16) -> Option<usize> {
        usize::try_from(link)
            .ok()
            .filter(|&at| at < self.menus[self.current].options.len())
    }

    fn first_selectable(&self) -> Option<usize> {
        self.menus[self.current]
            .options
            .iter()
            .position(|option| option.state.is_selectable())
    }

    /// Tab steps through the options in list order.
    pub(crate) fn tab(&mut self, direction: isize) {
        let count = self.menus[self.current].options.len() as isize;
        let mut at = self.focus as isize;
        for _ in 0..count {
            at = (at + direction).rem_euclid(count);
            if self.option(at as usize).state.is_selectable() {
                self.focus_on(at as usize);
                return;
            }
        }
    }

    /// The focus moves; the option it leaves is kept for link 999 if it can be chosen.
    pub(crate) fn focus_on(&mut self, at: usize) {
        if at == self.focus {
            return;
        }
        if self.option(self.focus).state.is_selectable() {
            self.previous_focus = self.focus;
        }
        self.focus = at;
    }
}

/// Where link 999 leads: the option focused before, unless the main loop sends it elsewhere on the
/// main, options and track menus.
///
/// ```text
///          main (0)        options (10)     tracks (17)
/// up       p ≥ 4 → 3       p ≤ 10 → 16      p ≥ 12 → 11
/// down     p ≥ 4 → 3
/// left     p ≥ 4 → 2       p ≥ 10 → 8
/// right    p ≥ 4 → 3
/// ```
fn previous_focus(menu: MenuId, action: Action, previous: usize) -> usize {
    match (menu, action) {
        (MenuId::Main, Action::Left) if previous >= 4 => 2,
        (MenuId::Main, _) if previous >= 4 => 3,
        (MenuId::Options, Action::Up) if previous <= 10 => 16,
        (MenuId::Options, Action::Left) if previous >= 10 => 8,
        (MenuId::Tracks, Action::Up) if previous >= 12 => 11,
        _ => previous,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;

    use open_pod_data::{DirSource, GameData, locate_data_dir};
    use open_pod_formats::car::CarSettings;
    use open_pod_formats::setup_slots::SetupSlots;
    use open_pod_hud::HudFonts;
    use open_pod_options::{DamageMode, Difficulty};

    use super::*;
    use crate::choice::{CarChoice, Catalog, Intro, Settings, SoundSettings, Start, TrackChoice};
    use crate::front_end::MenuInput;
    use crate::function::Function;
    use crate::handlers;
    use crate::setups::SlotMode;

    const ARROWS: [Action; 4] = [Action::Up, Action::Down, Action::Left, Action::Right];

    /// A screen's name and how to open it.
    type Screen = (&'static str, fn(&mut FrontEnd));

    pub(crate) fn front_end() -> Option<FrontEnd> {
        let data = GameData::new(DirSource::new(locate_data_dir(None)?));
        let menus = data.load_menus().ok()?;
        let fonts = HudFonts::new(&data.load_menu_fonts().ok()?);
        let tracks = (0..20)
            .map(|k| TrackChoice {
                name: format!("Track {k}"),
                file: format!("T{k}"),
                laps: 3,
                length: 5000,
                mirrored: k % 2 == 0,
            })
            .collect();
        let cars = (0..2)
            .map(|k| CarChoice {
                name: format!("Car {k}"),
                file: format!("C{k}"),
                preview: 600 + 3 * k,
                defaults: CarSettings::default(),
                slots: SetupSlots::default(),
            })
            .collect();
        let settings = Settings {
            difficulty: Difficulty::Normal,
            damage: DamageMode::Local,
            opponents: 7,
            players: ["A".into(), "B".into()],
            sound: SoundSettings::default(),
            intro: Intro::Shown,
            rumble: crate::Rumble::On,
            language: open_pod_data::Language::English,
            track: None,
            car: None,
            camera: open_pod_options::CameraMode::ChaseFar,
            split: crate::Split::Horizontal,
            split_cameras: [open_pod_options::CameraMode::SplitNear; 2],
            graphics: crate::GraphicsSettings::default(),
            // Most tests drive the mirrored tracks: open at every difficulty.
            mirrors: crate::MirrorUnlocks::NONE
                .with(Difficulty::Easy)
                .with(Difficulty::Normal)
                .with(Difficulty::Hard),
            lan_port: 1616,
            championship_saves: crate::ChampionshipSaves::EveryFourthRace,
            data: None,
        };
        let start = Start { track: 0, car: 0 };
        Some(FrontEnd::new(
            &menus,
            fonts,
            Catalog {
                tracks,
                cars,
                bonus_cars: Vec::new(),
                factory_cars: Vec::new(),
            },
            settings,
            start,
        ))
    }

    /// Points at an option of the menu shown and clicks it.
    pub(crate) fn click(fe: &mut FrontEnd, option: usize) -> Option<crate::choice::Outcome> {
        let frame = fe.option(option).frame;
        fe.update(&MenuInput {
            pointer: Some((
                i32::midpoint(frame.left, frame.right),
                i32::midpoint(frame.top, frame.bottom),
            )),
            click: true,
            ..MenuInput::default()
        })
    }

    /// The options the arrows reach from the focus, the previous focus taken along (link 999).
    fn reached(fe: &mut FrontEnd) -> BTreeSet<usize> {
        let mut seen = BTreeSet::from([(fe.focus, fe.previous_focus)]);
        let mut todo = vec![(fe.focus, fe.previous_focus)];
        while let Some((focus, previous)) = todo.pop() {
            for action in ARROWS {
                (fe.focus, fe.previous_focus) = (focus, previous);
                fe.step(action);
                if seen.insert((fe.focus, fe.previous_focus)) {
                    todo.push((fe.focus, fe.previous_focus));
                }
            }
        }
        seen.into_iter().map(|(focus, _)| focus).collect()
    }

    pub(crate) fn unreached(fe: &mut FrontEnd) -> Vec<usize> {
        let options = &fe.menus[fe.current].options;
        let selectable: Vec<usize> = (0..options.len())
            .filter(|&k| options[k].state.is_selectable())
            .collect();
        let reached = reached(fe);
        selectable
            .into_iter()
            .filter(|k| !reached.contains(k))
            .collect()
    }

    /// Every option that can be chosen can be reached with the arrows, on every screen the port
    /// opens.
    #[test]
    fn the_arrows_reach_every_option() {
        let Some(mut fe) = front_end() else {
            eprintln!("no game data: skipped");
            return;
        };
        let screens: [Screen; 17] = [
            ("main", |fe| fe.enter(MenuId::Main)),
            ("exit", |fe| fe.enter(MenuId::Exit)),
            ("options", |fe| fe.enter(MenuId::Options)),
            ("controls", |fe| fe.enter(MenuId::Controls)),
            ("graphics", |fe| fe.enter(MenuId::Graphics)),
            ("race mode", |fe| fe.enter(MenuId::RaceMode)),
            ("tracks", |fe| fe.enter(MenuId::Tracks)),
            ("time attack", |fe| {
                fe.start_time_attack();
                fe.enter(MenuId::TimeAttack);
            }),
            ("time attack, a run chosen", |fe| {
                fe.focus_on(0);
                fe.run(Function::TimeAttackThreeLaps);
            }),
            ("time attack, the own ghost", |fe| {
                fe.focus_on(2);
                fe.run(Function::TimeAttackGhost);
            }),
            ("time attack, the top 5", |fe| {
                fe.focus_on(5);
                fe.run(Function::GhostMode);
            }),
            ("cars", |fe| fe.enter(MenuId::Cars)),
            ("setup", |fe| fe.enter(MenuId::Setup)),
            ("setup, save slots", |fe| {
                fe.enter(MenuId::Setup);
                fe.open_slots(SlotMode::Save);
            }),
            ("championship save", |fe| fe.enter(MenuId::ChampionshipSave)),
            ("pause", FrontEnd::pause),
            ("results", |fe| fe.enter(MenuId::Results)),
        ];
        let mut missing = Vec::new();
        for (name, open) in screens {
            open(&mut fe);
            let unreached = unreached(&mut fe);
            if !unreached.is_empty() {
                missing.push((name, unreached));
            }
        }
        // As in the original, the links do not lead to the track names (they link only among
        // themselves): the mouse picks them.
        let names = (29..=40).chain(47..=50).collect();
        assert_eq!(missing, [("tracks", names)]);
    }

    /// The track's and the car's image only show: the mouse on them leaves the focus, as no link
    /// leads away from them.
    #[test]
    fn the_mouse_does_not_focus_the_previews() {
        let Some(mut fe) = front_end() else {
            return;
        };
        let screens: [(Screen, usize); 3] = [
            (
                ("a custom championship's tracks", |fe| {
                    fe.enter(MenuId::RaceMode);
                    fe.run(Function::ChampionshipCustom);
                    fe.enter(MenuId::Tracks);
                }),
                handlers::tracks::PREVIEW,
            ),
            (("cars", |fe| fe.enter(MenuId::Cars)), handlers::cars::IMAGE),
            (
                ("tracks", |fe| {
                    fe.run(Function::SingleRace);
                    fe.enter(MenuId::Tracks);
                }),
                handlers::tracks::PREVIEW,
            ),
        ];
        for ((name, open), preview) in screens {
            open(&mut fe);
            let focus = fe.focus;
            click(&mut fe, preview);
            assert_eq!(fe.focus, focus, "{name}");
        }
    }

    fn press(fe: &mut FrontEnd, action: Action) {
        let held = action == Action::Activate;
        fe.update(&MenuInput {
            actions: vec![action],
            activate_held: held,
            ..MenuInput::default()
        });
        fe.update(&MenuInput::default());
    }

    /// A track chosen, by box or name, OK takes the focus.
    #[test]
    fn a_chosen_track_hands_the_focus_to_ok() {
        let Some(mut fe) = front_end() else {
            return;
        };
        fe.enter(MenuId::Tracks);
        fe.focus = 2;
        press(&mut fe, Action::Activate);
        assert_eq!(fe.focus, 28);
    }

    /// Entering a menu, the option focused before is its first focus: the main menu's option 4
    /// leads left by link 999 back there, not to what a menu before had (a previous option 4 or
    /// later would lead to 2).
    #[test]
    fn a_new_menu_forgets_the_focus_before() {
        let Some(mut fe) = front_end() else {
            return;
        };
        fe.previous_focus = 7;
        fe.enter(MenuId::Main);
        let first = fe.focus;
        assert!(first < 4, "first focus {first}");
        fe.focus = 4;
        fe.step(Action::Left);
        assert_eq!(fe.focus, first);
    }
}
