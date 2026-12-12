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

/// The screen files every menu starts from.
const MENUS: &str = "MENUS";

/// The files over [`MENUS`] per menu id. Menus not listed have only [`MENUS`].
const SCREENS: &[(i32, &str)] = &[
    (4, "FCSNGL"),
    (5, "FCGHST"),
    (6, "FCFRN"),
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
