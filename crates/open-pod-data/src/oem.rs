// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the OEM edition keeps what the later ones keep elsewhere.
//!
//! Menu pictures: the later editions give every menu its file, `<menu id>.IMG`. OEM keeps
//! them in a few shared files with the same picture ids: `MENUS` stays loaded, one other file
//! lies over it, and some screens add a full-screen background of their own.
//!
//! ```text
//! menu 10 (options):    MENUS  <  OPTIO
//! menu 18 (Time Attack): MENUS  <  FMTMCK (background 7)
//! ```
//!
//! Menus: the later editions added options; OEM's are numbered as theirs
//! ([`number_as_later`]).

use open_pod_formats::menu::{
    Align, Frame, Label, Links, Menu, MenuFile, MenuOption, NO_IMAGE, OptionKind,
};

use crate::{
    FOCUS_PLAYER_NAME, Features, Offer, OptionMove, OptionState, ResultsExit, Seats, StatePatch,
};

/// No sound on activation.
const NO_SOUND: i32 = -1;

/// The screen files every menu starts from.
const MENUS: &str = "MENUS";

/// The files over [`MENUS`] per menu id. Menus not listed have only [`MENUS`].
const SCREENS: &[(i32, &str)] = &[
    (4, "FCSNGL"),
    (5, "FCGHST"),
    (6, "FCFRN"),
    (3, "FCTMCK"),
    (7, "FCTMCK"),
    (8, "OPTIO"),
    (10, "OPTIO"),
    (11, "OPTIO"),
    (12, "FMCRCT"),
    (13, "OPTIO"),
    (18, "FMTMCK"),
    (19, "FMCRCT"),
    (20, "FCCHMP"),
    (21, "FMCRCT"),
    (25, "CARS"),
    (26, "SETGS"),
    (32, "PAUSE"),
    (35, "RECOR"),
    (40, "FMCHMP"),
    (45, "FCCHMP"),
    (51, "MJ"),
    (53, "MJ"),
    (54, "MJ"),
    (60, "FCCHMP"),
    (61, "HELPS"),
];

/// Later names of previews: the loading screens.
const PREVIEWS: &[(&str, &str)] = &[("62", "PRGS"), ("63", "PRGS512")];

/// The picture files of a menu screen, in load order: a later file's picture replaces an
/// earlier one of the same id.
pub(crate) fn screen_files(menu: i32) -> Vec<&'static str> {
    let over = SCREENS.iter().find(|&&(id, _)| id == menu);
    std::iter::once(MENUS)
        .chain(over.map(|&(_, file)| file))
        .collect()
}

/// The file stem of a preview by its later name.
pub(crate) fn preview_file(name: &str) -> &str {
    PREVIEWS
        .iter()
        .find(|&&(later, _)| later == name)
        .map_or(name, |&(_, file)| file)
}

/// The later editions' option count per menu: they added options after OEM's, which the
/// front end finds by number. OEM's menus are filled up to it with [`placeholder`]s.
const LATER_OPTION_COUNTS: &[(i32, usize)] = &[
    (0, 8),
    (7, 2),
    (10, 27),
    (16, 9),
    (17, 60),
    (18, 32),
    (24, 10),
    (51, 89),
    (53, 45),
];

/// A function id that means another thing later: (menu, option, OEM's function, the function
/// doing what OEM's did). OEM's 206 focuses player 1's name box; later it removes an opponent.
const RENAMED_FUNCTIONS: &[(i32, usize, u16, u16)] =
    &[(OPTIONS, CHANGE_NAME, 206, FOCUS_PLAYER_NAME)];

/// Buttons OEM's inits leave to the background (state 2): unlit, the button painted on it shows.
/// The later inits use state 1, which draws the later unlit picture; OEM has none, its slot
/// holds the lit one. The slot is emptied (OEM's numbers).
const NO_UNLIT_PICTURE: &[(i32, &[usize])] = &[
    // Ubi Online: off in OEM, its unlit picture none.
    (0, &[0, 1, 2, 3, 4, 5]),
    (1, &[0, 1]),
    (OPTIONS, &[0, 1, 2, 3, 4, 5, 7, CHANGE_NAME]),
    (13, &[0, 1, 2, 3, 6, 7]),
    // The setup's buttons; OEM's stray unlit slots hold the raise arrow.
    (26, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]),
    // The pause's quit buttons and its question's YES, NO.
    (32, &[3, 4, 6, 7]),
];

/// OEM's Dolby ON and OFF: the chosen one state 1 (its picture), the other 2 (the background).
/// The later ones are check boxes, the picture when checked.
const CHECK_BOXES: &[(i32, usize)] = &[(OPTIONS, 14), (OPTIONS, 15)];
const OPTIONS: i32 = 10;
/// OEM's CHANGE PLAYER NAME, where the later options menu has its opponents button: it
/// moves past the later options.
const CHANGE_NAME: usize = 8;

/// The three laps results: OEM pages them on menu 7 (variable 38: 0, 10, 100); the later
/// editions keep page 0 on 7, whose OK opens menu 3 for the rest.
const THREE_LAPS_RESULTS: i16 = 7;
const THREE_LAPS_MORE: i16 = 3;
const THREE_LAPS_MORE_NAME: &str = "FC TA3LAPS 2eme";
const THREE_LAPS_PAGE_VARIABLE: i32 = 38;
/// Menu 7's statistics picture, behind pages 10 and 100.
const STATISTICS_PICTURE: i32 = 3;

/// An option hidden state, as the menu file stores it.
const HIDDEN: i32 = -1;

/// States OEM's inits set that the later ones do not, by OEM's numbers: the plates over MULTI
/// PLAYERS and player 2's name, CHANGE PLAYER NAME.
const INIT_STATES: &[(i32, usize, OptionState)] = &[
    (0, 1, OptionState::Hidden),
    (0, 6, OptionState::Disabled),
    (OPTIONS, CHANGE_NAME, OptionState::Selectable),
    (OPTIONS, 18, OptionState::Hidden),
    (OPTIONS, 21, OptionState::Disabled),
];

/// What OEM offers, from its menus as read (`menus` before [`number_as_later`]).
pub(crate) fn features(menus: &MenuFile) -> Features {
    let mut moves = Vec::new();
    let mut patches = Vec::new();
    for menu in &menus.menus {
        let id = i32::from(menu.id);
        let Some(&(_, count)) = LATER_OPTION_COUNTS.iter().find(|&&(m, _)| m == id) else {
            continue;
        };
        let renamed = RENAMED_FUNCTIONS
            .iter()
            .filter(|r| r.0 == id && menu.options[r.1].activate == r.2);
        // A moved option leaves a placeholder and goes past the padding: see `move_option`.
        for (to, &(_, from, ..)) in (count..).zip(renamed) {
            moves.push(OptionMove { menu: id, from, to });
        }
        let padded = (menu.options.len()..count)
            .chain(moves.iter().filter(|m| m.menu == id).map(|m| m.from));
        patches.extend(padded.map(|option| StatePatch {
            menu: id,
            option,
            state: OptionState::Hidden,
        }));
    }

    let mut features = Features {
        seats: Seats::One,
        mirrors: Offer::Absent,
        film_frame: Offer::Absent,
        results_exit: ResultsExit::MainMenu,
        patches,
        moves,
    };
    for &(menu, option, state) in INIT_STATES {
        let option = features.moved(menu, option);
        features.patches.push(StatePatch {
            menu,
            option,
            state,
        });
    }
    features
}

/// Gives OEM's menus the later option numbers.
///
/// ```text
/// options (10):  0 … 7  8 CHANGE PLAYER NAME  9 … 21
///           ⇒   0 … 7  8 placeholder         9 … 21  22 … 26 placeholders  27 CHANGE PLAYER NAME
/// ```
pub(crate) fn number_as_later(file: &mut MenuFile) {
    for menu in &mut file.menus {
        let id = i32::from(menu.id);
        if let Some(&(_, count)) = LATER_OPTION_COUNTS.iter().find(|&&(m, _)| m == id) {
            while menu.options.len() < count {
                menu.options.push(placeholder(menu.options.len()));
            }
        }
        for &(_, options) in NO_UNLIT_PICTURE.iter().filter(|n| n.0 == id) {
            for &option in options {
                match &mut menu.options[option].kind {
                    OptionKind::Image { images } => images[1] = NO_IMAGE,
                    OptionKind::SubMenuImage { images, .. } => images[0] = NO_IMAGE,
                    _ => {}
                }
            }
        }
        for &(_, option) in CHECK_BOXES.iter().filter(|c| c.0 == id) {
            let kind = &mut menu.options[option].kind;
            if let OptionKind::Image { images } = kind {
                *kind = OptionKind::CheckBox {
                    checked: false,
                    images: [NO_IMAGE, images[2]],
                };
            }
        }
        for &(_, option, oem, later) in RENAMED_FUNCTIONS.iter().filter(|r| r.0 == id) {
            if menu.options[option].activate == oem {
                menu.options[option].activate = later;
                move_option(menu, option);
            }
        }
    }
    split_three_laps_results(file);
}

/// Menu 7's pager moves to a new menu 3 over the statistics; 7 keeps page 0 with a button to it.
///
/// ```text
/// OEM:    7 [OK: pages 0 → 10 → 100]
/// later:  7 [OK: page 0] ──▶ 3 [OK: pages 10 → 100], statistics behind
/// ```
fn split_three_laps_results(file: &mut MenuFile) {
    let Some(results) = file.menus.iter_mut().find(|m| m.id == THREE_LAPS_RESULTS) else {
        return;
    };
    let pager = results.options[0].clone();
    let OptionKind::Poly(poly) = &pager.kind else {
        return;
    };
    if poly.variable != THREE_LAPS_PAGE_VARIABLE {
        return;
    }
    // Page 0's pictures, unlit and lit (values 0, 1), and its function.
    let image = |value: i32| {
        poly.values
            .iter()
            .find(|v| v.value == value)
            .map_or(NO_IMAGE, |v| v.image)
    };
    let ok = &mut results.options[0];
    ok.kind = OptionKind::SubMenuImage {
        images: [image(0), image(1)],
        menu: i32::from(THREE_LAPS_MORE),
    };
    ok.activate = poly.values.first().map_or(0, |v| v.function);
    let more = Menu {
        name: THREE_LAPS_MORE_NAME.to_owned(),
        id: THREE_LAPS_MORE,
        init: results.init,
        previous: i32::from(THREE_LAPS_RESULTS),
        background: STATISTICS_PICTURE,
        options: vec![pager],
    };
    file.menus.push(more);
}

/// An option nothing draws, hits or reaches.
fn placeholder(index: usize) -> MenuOption {
    let me = link(index);
    MenuOption {
        frame: Frame::default(),
        label: Label {
            text: String::new(),
            align: Align::Left,
            size: 0,
            font: 0,
        },
        activate_sound: NO_SOUND,
        links: Links {
            up: me,
            down: me,
            left: me,
            right: me,
        },
        activate: 0,
        repeats: false,
        state: HIDDEN,
        kind: OptionKind::Text,
    }
}

/// Moves an option to the end, a placeholder in its place; links to it follow.
fn move_option(menu: &mut Menu, from: usize) {
    let to = menu.options.len();
    let (from_link, to_link) = (link(from), link(to));
    let mut moved = std::mem::replace(&mut menu.options[from], placeholder(from));
    for links in menu
        .options
        .iter_mut()
        .map(|o| &mut o.links)
        .chain(std::iter::once(&mut moved.links))
    {
        for target in [
            &mut links.up,
            &mut links.down,
            &mut links.left,
            &mut links.right,
        ] {
            if *target == from_link {
                *target = to_link;
            }
        }
    }
    menu.options.push(moved);
}

fn link(index: usize) -> i16 {
    i16::try_from(index).unwrap_or(i16::MAX)
}
