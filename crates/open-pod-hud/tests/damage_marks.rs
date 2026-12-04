// SPDX-License-Identifier: GPL-3.0-or-later
//! Damage marks as a championship save keeps them: the glyph and place of each, as in the
//! original's `POD0.NS`. Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_hud::{DamageMark, Hud, HudFonts, HudSetup, HudTexts, ModeWord, Seat, SpeedUnit};

fn hud() -> Option<Hud> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let layout = data.load_hud_layout().ok()?;
    let fonts = data.load_hud_fonts().ok()?;
    Some(Hud::new(
        &layout,
        HudFonts::new(&fonts),
        HudTexts::default(),
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: ModeWord::SINGLE_RACE,
            seat: Seat::Alone,
        },
    ))
}

/// `POD0.NS`'s player: the rear and side zones untouched, the front left dented.
#[test]
fn marks_look_as_the_original_saved_them() {
    let Some(hud) = hud() else {
        eprintln!("no game data: skipped");
        return;
    };
    let look = |zone, level| hud.damage_mark_look(DamageMark { zone, level });
    assert_eq!(look(0x01, 0), Some((b' ', (25, -1))));
    assert_eq!(look(0x02, 0), Some((b' ', (11, -1))));
    assert_eq!(look(0x04, 0), Some((b' ', (25, -20))));
    assert_eq!(look(0x10, 0), Some((b' ', (25, -47))));
    assert_eq!(look(0x20, 1), Some((b'*', (11, -47))));
}
