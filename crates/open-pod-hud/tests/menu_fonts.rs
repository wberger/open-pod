// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu fonts name their chapter in another case than the chapter's own name
//! (`gothic3.PAG` against `Gothic3.pag`): file names, which Windows matches whatever their case.
//! Needs the game data.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_hud::{FontId, HudFonts};

#[test]
fn every_menu_font_finds_its_chapter() {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping");
        return;
    };
    let file = GameData::new(DirSource::new(root))
        .load_menu_fonts()
        .unwrap();
    let fonts = HudFonts::new(&file);
    for index in 0..file.fonts.len() {
        let chapter = &fonts.get(FontId(index)).chapter;
        assert!(file.chapter(chapter).is_some(), "{chapter}");
    }
}
