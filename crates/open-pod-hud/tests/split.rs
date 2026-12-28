// SPDX-License-Identifier: GPL-3.0-or-later
//! The HUD of a split screen's views: the two-player records, each player's keys, the
//! screen's elements in the first view, the panel's split blocks. Needs the game data
//! (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_formats::car::Zone;
use open_pod_hud::{
    Countdown, DamageMark, Edge, Hud, HudFonts, HudSetup, HudState, HudTexts, ModeWord, RaceState,
    Racer, Seat, SpeedUnit,
};
use open_pod_math::Fixed;

const FRAME: Fixed = open_pod_physics::TICK_DT;

fn hud(seat: Seat) -> Option<Hud> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let layout = data.load_hud_layout().ok()?;
    let fonts = data.load_hud_fonts().ok()?;
    let texts = HudTexts {
        laps: "LAPS".to_owned(),
        best_lap: "BEST LAP".to_owned(),
        ..HudTexts::default()
    };
    Some(Hud::new(
        &layout,
        HudFonts::new(&fonts),
        texts,
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: ModeWord::SINGLE_RACE,
            seat,
        },
    ))
}

fn keys(hud: &Hud) -> Vec<String> {
    hud.key_bindings()
        .into_iter()
        .map(|(keys, _)| keys.join(" "))
        .collect()
}

fn texts(hud: &mut Hud, state: &HudState) -> Vec<String> {
    hud.frame(state, FRAME)
        .texts
        .iter()
        .map(|d| d.text.iter().map(|&b| char::from(b)).collect())
        .collect()
}

/// A race on lap 2 of 3 at 50 s, the first lap 40 s; or finished.
fn racing(finished: bool) -> HudState {
    let second = |s: i32| Fixed::from_int(s);
    HudState {
        race: RaceState {
            lap: if finished { 4 } else { 2 },
            laps: 3,
            finished,
            rank: 1,
            lap_start: second(if finished { 120 } else { 40 }),
            lap_times: if finished {
                vec![second(40), second(41), second(39)]
            } else {
                vec![second(40)]
            },
            clock: second(if finished { 125 } else { 50 }),
            lap_record: Some(second(30)),
            ..RaceState::default()
        },
        ..HudState::default()
    }
}

/// Player 2 toggles with Home, Page up, Delete, End, Page down; the screen's keys (F8, the debug
/// texts) are the first view's.
#[test]
fn each_view_has_its_players_keys() {
    let (Some(first), Some(second)) = (hud(Seat::SplitFirst), hud(Seat::SplitSecond)) else {
        eprintln!("no game data: skipped");
        return;
    };
    assert_eq!(keys(&second), ["PgUp", "Home", "Delete", "End", "PgDn"]);
    let first = keys(&first);
    for key in ["F3", "F4", "F5", "F6", "F7", "F8", "Shift Ctrl S"] {
        assert!(first.contains(&key.to_owned()), "{key}: {first:?}");
    }
    // No map in split screen.
    assert!(!first.contains(&"F9".to_owned()), "{first:?}");
}

/// The total shows in the first view only, running; the lap list only the last lap, once finished;
/// no records.
#[test]
fn the_split_panel_keeps_its_blocks() {
    let (Some(mut first), Some(mut second)) = (hud(Seat::SplitFirst), hud(Seat::SplitSecond))
    else {
        eprintln!("no game data: skipped");
        return;
    };
    let running = texts(&mut first, &racing(false));
    assert!(running.iter().any(|t| t.contains("00'50")), "{running:?}");
    assert!(!running.iter().any(|t| t == "LAPS"), "{running:?}");
    assert!(!running.iter().any(|t| t == "BEST LAP"), "{running:?}");

    let done = texts(&mut first, &racing(true));
    // The running time, not the total of 2'00.
    assert!(done.iter().any(|t| t.contains("02'05")), "{done:?}");
    assert!(done.iter().any(|t| t == "LAPS"), "{done:?}");
    assert!(done.iter().any(|t| t.contains("00'39")), "{done:?}");
    assert!(!done.iter().any(|t| t.contains("00'41")), "{done:?}");

    let theirs = texts(&mut second, &racing(false));
    assert!(!theirs.iter().any(|t| t.contains("00'50")), "{theirs:?}");
}

/// Alone the panel keeps its total, lap list and lap record.
#[test]
fn alone_the_panel_is_whole() {
    let Some(mut hud) = hud(Seat::Alone) else {
        eprintln!("no game data: skipped");
        return;
    };
    let shown = texts(&mut hud, &racing(false));
    for text in ["LAPS", "BEST LAP"] {
        assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
    }
}

/// A damage mark keeps to the outline's edge on a taller view: the front marks, high in the
/// outline, are in the layout's top half while the outline is in its bottom half.
#[test]
fn damage_marks_keep_to_the_outline() {
    let Some(mut hud) = hud(Seat::SplitFirst) else {
        eprintln!("no game data: skipped");
        return;
    };
    let front = DamageMark {
        zone: Zone::FrontRight,
        level: 1,
    };
    let state = |damage: Vec<DamageMark>| HudState {
        race: RaceState {
            rank: 1,
            ranking: vec![Racer {
                number: 1,
                ..Racer::default()
            }],
            damage,
            ..RaceState::default()
        },
        ..HudState::default()
    };
    let (_, (dx, dy)) = hud.damage_mark_look(front).expect("mark");
    let bare = hud.frame(&state(Vec::new()), FRAME).texts;
    let damaged = hud.frame(&state(vec![front]), FRAME).texts;

    let mark = damaged
        .iter()
        .find(|d| !bare.contains(d))
        .expect("the mark");
    let outline = damaged
        .iter()
        .find(|d| (d.x, d.y) == (mark.x - dx, mark.y - dy))
        .expect("the outline");
    assert_eq!(outline.edge, Edge::Bottom);
    assert_eq!(mark.edge, outline.edge);
}

/// The wrong-way sign and the countdown keep to the view's middle.
#[test]
fn the_middle_messages_keep_to_the_middle() {
    let Some(mut hud) = hud(Seat::SplitFirst) else {
        eprintln!("no game data: skipped");
        return;
    };
    let state = HudState {
        countdown: Some(Countdown::Number(3)),
        race: RaceState {
            wrong_way: true,
            ..RaceState::default()
        },
        ..HudState::default()
    };
    let frame = hud.frame(&state, FRAME).texts;
    for text in [&b"WRONG WAY!"[..], b" 3 "] {
        let draw = frame.iter().find(|d| d.text == text).expect("drawn");
        assert_eq!(draw.edge, Edge::Middle, "{:?}", draw.text);
    }
}
