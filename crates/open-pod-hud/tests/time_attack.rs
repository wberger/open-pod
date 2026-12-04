// SPDX-License-Identifier: GPL-3.0-or-later
//! The time panel in Time Attack and free practice: which blocks show, where, and what they blink.
//! Needs the game data (`OPEN_POD_DATA_DIR`); skipped without it.

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_hud::{
    Hud, HudFonts, HudSetup, HudState, HudTexts, ModeWord, Players, RaceState, Run, Seat, SpeedUnit,
};
use open_pod_math::Fixed;

/// 1/60 s.
const FRAME: Fixed = Fixed::from_raw(0x444);
/// A digit of the panel's font, `typo027`.
const W: i32 = 14;
const H: i32 = 20;
const SCREEN_W: i32 = 640;
const SCREEN_H: i32 = 480;

fn hud(run: Run) -> Option<Hud> {
    let data = GameData::new(DirSource::new(locate_data_dir(None)?));
    let layout = data.load_hud_layout().ok()?;
    let fonts = data.load_hud_fonts().ok()?;
    let texts = HudTexts {
        laps: "LAPS".to_owned(),
        lap: "LAP".to_owned(),
        part: "PART".to_owned(),
        best_lap: "BEST LAP".to_owned(),
        your_best: "YOUR BEST".to_owned(),
        best_total: "BEST TOTAL".to_owned(),
        best_part: "BEST PART".to_owned(),
        lap_prefix: "Lap ".to_owned(),
        ..HudTexts::default()
    };
    Some(Hud::new(
        &layout,
        HudFonts::new(&fonts),
        texts,
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: match run {
                Run::Race => ModeWord::SINGLE_RACE,
                Run::TimeAttack => ModeWord::THREE_LAPS,
                Run::FreePractice => ModeWord::FREE_PRACTICE,
            },
            seat: Seat::Alone,
        },
    ))
}

fn seconds(s: f64) -> Fixed {
    Fixed::from_raw((s * 65536.0).round() as i32)
}

/// Each text drawn, with its place.
fn shown(hud: &mut Hud, state: &HudState) -> Vec<(String, i32, i32)> {
    hud.frame(state, FRAME)
        .texts
        .iter()
        .map(|d| (d.text.iter().map(|&b| char::from(b)).collect(), d.x, d.y))
        .collect()
}

fn at(texts: &[(String, i32, i32)], text: &str) -> Option<(i32, i32)> {
    texts.iter().find(|t| t.0 == text).map(|t| (t.1, t.2))
}

/// Free practice, third lap, in its third sector, with records for three sectors.
fn free_practice() -> HudState {
    HudState {
        race: RaceState {
            run: Run::FreePractice,
            lap: 1,
            laps: 1,
            sector: 2,
            practice_lap: Some(3),
            clock: seconds(40.0),
            lap_start: seconds(10.0),
            sector_start: seconds(35.0),
            lap_times: vec![seconds(61.0), seconds(58.5)],
            splits: vec![
                vec![seconds(15.0); 4],
                vec![seconds(14.0); 4],
                vec![seconds(12.25), seconds(12.75)],
            ],
            session_best: Some(seconds(58.5)),
            lap_record: Some(seconds(55.0)),
            sector_records: vec![
                Some(seconds(13.0)),
                None,
                Some(seconds(14.5)),
                Some(seconds(65.0)),
            ],
            ..RaceState::default()
        },
        ..HudState::default()
    }
}

/// Free practice (`0x2C9`): the splits of the lap, the session's best, the lap record and the
/// sector records; no total and no lap list.
#[test]
fn free_practice_shows_splits_bests_and_sector_records() {
    let Some(mut hud) = hud(Run::FreePractice) else {
        eprintln!("no game data: skipped");
        return;
    };
    let texts = shown(&mut hud, &free_practice());

    // The lap so far, then each sector done, then the one running.
    let splits_x = SCREEN_W - 12 * W;
    assert_eq!(
        at(&texts, " L3 00'30\"00"),
        Some((splits_x, H + 2)),
        "{texts:?}"
    );
    assert_eq!(at(&texts, "P1 12\"25"), Some((splits_x + 4 * W, 2 * H + 2)));
    assert_eq!(at(&texts, "P2 12\"75"), Some((splits_x + 4 * W, 3 * H)));
    assert_eq!(at(&texts, "P3 05\"00"), Some((splits_x + 4 * W, 4 * H - 2)));

    // The bests on the right, label over time: the session's at the bottom, as on PODX3DFX's
    // screen.
    let column = SCREEN_W - 9 * W;
    let best = SCREEN_H - 2 * H;
    assert_eq!(at(&texts, "00'58\"50").map(|p| p.1), Some(best + H - 2));
    assert_eq!(at(&texts, "YOUR BEST").map(|p| p.1), Some(best));
    let record = SCREEN_H - 5 * H - 5;
    assert_eq!(at(&texts, "00'55\"00"), Some((column, record + H - 2)));
    assert_eq!(at(&texts, "BEST LAP").map(|p| p.1), Some(record));

    // Sector records on the left, a line per sector, the empty one skipped.
    assert_eq!(at(&texts, "BEST PART").map(|p| p.1), Some(H + 2));
    assert_eq!(at(&texts, "P1 13\"00"), Some((W + 2, 2 * H + 2)));
    assert!(!texts.iter().any(|t| t.0.starts_with("P2 ") && t.1 == W + 2));
    assert_eq!(at(&texts, "P3 14\"50"), Some((W + 2, 4 * H + 2)));
    assert_eq!(at(&texts, "P4 01'05\"00"), Some((W + 2, 5 * H + 2)));

    assert!(at(&texts, "LAPS").is_none());
    assert!(at(&texts, "BEST TOTAL").is_none());
}

/// Past the line, the last lap's splits blink for 5 s, shown 0.5 s and hidden 0.25 s in turn; the
/// game's first blink starts hidden for 0.25 s.
#[test]
fn the_lap_done_blinks_its_splits() {
    let Some(mut hud) = hud(Run::FreePractice) else {
        return;
    };
    // In the lap: arms the blink.
    let mut state = free_practice();
    let _ = shown(&mut hud, &state);

    // Over the line: lap 4, sector 0.
    state.race.practice_lap = Some(4);
    state.race.sector = 0;
    state.race.lap_times.push(seconds(57.0));
    state.race.splits[2] = vec![seconds(12.25), seconds(12.75), seconds(16.0), seconds(16.0)];
    state.race.splits.push(Vec::new());
    state.race.lap_start = seconds(40.0);
    state.race.sector_start = seconds(40.0);

    let last_lap = " L3 00'57\"00";
    let mut seen = Vec::new();
    for frame in 0..(6 * 60) {
        let texts = shown(&mut hud, &state);
        seen.push(at(&texts, last_lap).is_some());
        if frame == 6 * 60 - 1 {
            assert!(texts.iter().any(|t| t.0.starts_with(" L4 ")), "{texts:?}");
        }
        state.race.clock += FRAME;
    }
    let first = seen.iter().position(|&s| s).expect("the last lap shows");
    assert!((14..=16).contains(&first), "first shown at frame {first}");
    let shown_frames = seen[first..].iter().take_while(|&&s| s).count();
    assert!((29..=31).contains(&shown_frames), "{shown_frames}");
    assert!(seen.iter().rposition(|&s| s).expect("shown") < 5 * 60 + 1);
}

/// `HABI.BIN` leaves elements out by the game-mode word of the race loaded: free practice, `0xA214`
/// (GO sets the own-ghost bits), has no lap counter or position.
#[test]
fn free_practice_has_no_lap_counter_or_position() {
    let mut state = free_practice();
    state.race.rank = 1;
    state.race.ranking = vec![open_pod_hud::Racer::default()];
    for (run, shown) in [(Run::Race, true), (Run::FreePractice, false)] {
        let Some(mut hud) = hud(run) else {
            return;
        };
        state.race.run = run;
        let texts = shown_texts(&mut hud, &state);
        assert_eq!(
            texts.iter().any(|t| t == "Lap 1/1"),
            shown,
            "{run:?}: {texts:?}"
        );
        assert_eq!(
            texts.iter().any(|t| t == "1/1"),
            shown,
            "{run:?}: {texts:?}"
        );
    }
}

fn shown_texts(hud: &mut Hud, state: &HudState) -> Vec<String> {
    shown(hud, state).into_iter().map(|t| t.0).collect()
}

/// Time Attack over laps (`0x187`): total, laps, lap record, and the total record, laid out for
/// Time Attack.
#[test]
fn time_attack_shows_the_total_record() {
    let Some(mut hud) = hud(Run::TimeAttack) else {
        return;
    };
    let state = HudState {
        race: RaceState {
            run: Run::TimeAttack,
            lap: 2,
            laps: 3,
            clock: seconds(70.0),
            lap_start: seconds(60.0),
            lap_times: vec![seconds(60.0)],
            lap_record: Some(seconds(55.0)),
            total_record: Some(seconds(170.0)),
            ..RaceState::default()
        },
        ..HudState::default()
    };
    let texts = shown(&mut hud, &state);
    let column = SCREEN_W - 9 * W;
    assert_eq!(at(&texts, "LAPS").map(|p| p.1), Some(H + 2), "{texts:?}");
    assert_eq!(at(&texts, "01'00\"00"), Some((SCREEN_W - 8 * W, 2 * H + 2)));
    let total = SCREEN_H - 7 * H - 10;
    assert_eq!(at(&texts, "BEST TOTAL").map(|p| p.1), Some(total));
    // "BEST TOTAL" ends at the screen's edge: the game's clamp shifts its column a pixel.
    let total_at = at(&texts, "02'50\"00").expect("total record");
    assert_eq!(total_at, (column + 1, total + H - 2));
    let record = SCREEN_H - 5 * H - 5;
    assert_eq!(at(&texts, "00'55\"00"), Some((column, record + H - 2)));
    assert!(at(&texts, "YOUR BEST").is_none());
    assert!(at(&texts, "BEST PART").is_none());

    // A new total record blinks its holder in place of the time.
    hud.show_total_record("Viper", state.race.clock);
    let texts = shown(&mut hud, &state);
    assert_eq!(at(&texts, "Viper"), Some(total_at));
    assert!(at(&texts, "02'50\"00").is_none());
}

/// Two players taking turns: the lap list starts at `3·(h + 2)`, the rest stays.
#[test]
fn two_players_lower_the_lap_list() {
    let Some(mut hud) = hud(Run::TimeAttack) else {
        return;
    };
    let state = HudState {
        race: RaceState {
            run: Run::TimeAttack,
            players: Players::TakingTurns,
            lap: 2,
            laps: 3,
            clock: seconds(70.0),
            lap_start: seconds(60.0),
            lap_times: vec![seconds(60.0)],
            lap_record: Some(seconds(55.0)),
            ..RaceState::default()
        },
        ..HudState::default()
    };
    let texts = shown(&mut hud, &state);
    let top = 3 * (H + 2);
    assert_eq!(at(&texts, "LAPS").map(|p| p.1), Some(top), "{texts:?}");
    assert_eq!(at(&texts, "01'00\"00"), Some((SCREEN_W - 8 * W, top + H)));
    let record = SCREEN_H - 5 * H - 5;
    assert_eq!(at(&texts, "00'55\"00").map(|p| p.1), Some(record + H - 2));
}

/// A new best of the session blinks the player's name in place of its time; a new sector record its
/// holder in place of the sector's line.
#[test]
fn new_bests_blink_names() {
    let Some(mut hud) = hud(Run::FreePractice) else {
        return;
    };
    let mut state = free_practice();
    state.race.sector_records[1] = Some(seconds(12.75));
    hud.show_session_best("Player", state.race.clock);
    // The sector just done is the second.
    hud.show_sector_record("Viper", state.race.clock);
    let texts = shown(&mut hud, &state);
    let best = SCREEN_H - 2 * H;
    assert_eq!(
        at(&texts, "Player").map(|p| p.1),
        Some(best + H - 2),
        "{texts:?}"
    );
    assert!(at(&texts, "00'58\"50").is_none());
    assert_eq!(at(&texts, "Viper"), Some((W + 2, 3 * H + 2)));
}

/// Time Attack's gap messages keep their sign: behind the nearest ghost at `H/4`, ahead of another
/// at `H/4 − h`; a line without a gap shows nothing.
#[test]
fn ghost_gaps_keep_their_sign() {
    let Some(mut hud) = hud(Run::TimeAttack) else {
        return;
    };
    let mut state = HudState {
        race: RaceState {
            run: Run::TimeAttack,
            lap: 1,
            laps: 3,
            sector: 1,
            clock: seconds(20.0),
            gap_ahead: Some(open_pod_hud::RacerGap {
                laps: 0,
                time: seconds(1.5),
            }),
            gap_behind: Some(open_pod_hud::RacerGap {
                laps: 0,
                time: seconds(-0.75),
            }),
            ..RaceState::default()
        },
        ..HudState::default()
    };
    hud.raise_gap_messages(open_pod_hud::GapRequests::BOTH);
    let texts = shown(&mut hud, &state);
    let behind = at(&texts, "+ 01\"50").expect("gap to the ghost ahead");
    let ahead = at(&texts, "- 00\"75").expect("gap to the ghost behind");
    assert_eq!(behind.1 - ahead.1, H);

    // Over after 4 s. The next crossing has no ghost ahead: that line stays empty.
    for _ in 0..(5 * 60) {
        state.race.clock += FRAME;
        shown(&mut hud, &state);
    }
    state.race.gap_ahead = None;
    hud.raise_gap_messages(open_pod_hud::GapRequests::BOTH);
    let texts = shown(&mut hud, &state);
    assert!(texts.iter().all(|t| !t.0.starts_with('+')), "{texts:?}");
    assert!(at(&texts, "- 00\"75").is_some());
}
