// SPDX-License-Identifier: GPL-3.0-or-later
//! The HUD of a network race: the notices of who left or arrived, the last minute's countdown.
//! Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_hud::{
    Hud, HudFonts, HudSetup, HudState, HudTexts, ModeWord, RaceState, Seat, SpeedUnit,
};
use open_pod_math::Fixed;

/// 1/60 s.
const FRAME: Fixed = Fixed::from_raw(0x444);

fn hud(seat: Seat) -> Option<Hud> {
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
            seat,
        },
    ))
}

fn texts(hud: &mut Hud, state: &HudState) -> Vec<String> {
    hud.frame(state, FRAME)
        .texts
        .iter()
        .map(|d| d.text.iter().map(|&b| char::from(b)).collect())
        .collect()
}

fn at(seconds: i32, network_end: Option<u8>) -> HudState {
    HudState {
        race: RaceState {
            clock: Fixed::from_int(seconds),
            network_end,
            ..RaceState::default()
        },
        ..HudState::default()
    }
}

/// A notice shows for 3 s; the seconds left show as two digits, in view 0 only.
#[test]
fn notices_and_the_last_minute_show() {
    let (Some(mut first), Some(mut second)) = (hud(Seat::Alone), hud(Seat::SplitSecond)) else {
        eprintln!("no game data: skipped");
        return;
    };
    first.show_notice("Bob left the race", Fixed::from_int(10));
    let shown = texts(&mut first, &at(10, Some(7)));
    assert!(shown.contains(&"Bob left the race".to_owned()), "{shown:?}");
    assert!(shown.contains(&"07".to_owned()), "{shown:?}");
    let later = texts(&mut first, &at(14, None));
    assert!(!later.contains(&"Bob left the race".to_owned()));

    assert!(!texts(&mut second, &at(10, Some(7))).contains(&"07".to_owned()));
}
