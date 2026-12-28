// SPDX-License-Identifier: GPL-3.0-or-later
//! The HUD against the original: `vectors/hud.txt` holds every text PODX3DFX drew for a set of
//! race states. Needs the game data
//! (`OPEN_POD_DATA_DIR`); skipped without it.
//!
//! Draws of empty text are left out on both sides: they show nothing, and the recording cannot
//! fill the finish message the race code would.

use open_pod_data::{DirSource, GameData, Language, RecordTable, locate_data_dir};
use open_pod_formats::car::{Gear, Zone};
use open_pod_hud::{
    CarState, Countdown, DamageMark, DrivingLines, Hud, HudFonts, HudSetup, HudState, HudTexts,
    LapMessage, MapMode, ModeWord, OtherRacer, RaceState, Racer, RacerGap, Seat, SpeedUnit,
    TextSize, TrackMap,
};
use open_pod_math::Fixed;
use open_pod_math::FixedVec3;

const LANGUAGES: [Language; 5] = [
    Language::English,
    Language::French,
    Language::German,
    Language::Spanish,
    Language::Italian,
];
/// The recording's car and race.
const MAX_RPM: i32 = 9000 << 16;
const LAPS: u8 = 3;
const PLAYER: &str = "Player";
/// The recording's frame time.
const FRAME: Fixed = open_pod_physics::TICK_DT;
/// The countdown's length in ms of the PC clock.
const COUNTDOWN_MS: i32 = 5500;
const MS_PER_SECOND: i32 = 1000;
/// The map element and where the player is on the graph, as recorded.
const MAP_ELEMENT: usize = 16;
const MAP_ARC: usize = 3;
const MAP_INDEX: usize = 10;
/// Glide's white for the sector lines, and its colour without alpha.
const GLIDE_WHITE: &str = "ffffffff";
const WHITE: &str = "ffffff";

struct Scenario {
    name: String,
    state: Vec<(String, String)>,
    draws: Vec<String>,
    lines: Vec<String>,
}

fn scenarios(vectors: &str) -> Vec<Scenario> {
    let mut out: Vec<Scenario> = Vec::new();
    for line in vectors.lines() {
        if let Some(name) = line.strip_prefix("scenario ") {
            out.push(Scenario {
                name: name.to_owned(),
                state: Vec::new(),
                draws: Vec::new(),
                lines: Vec::new(),
            });
        } else if let Some(state) = line.strip_prefix("state ") {
            let (key, value) = state.split_once(' ').expect("key value");
            let last = out.last_mut().expect("a scenario");
            last.state.push((key.to_owned(), value.to_owned()));
        } else if let Some(map_line) = line.strip_prefix("line ") {
            let map_line = map_line.replace(GLIDE_WHITE, WHITE);
            out.last_mut().expect("a scenario").lines.push(map_line);
        } else if let Some(draw) = line.strip_prefix("draw ") {
            // `font x y size text`: the text may be empty.
            if draw
                .splitn(5, ' ')
                .nth(4)
                .is_some_and(|text| !text.is_empty())
            {
                out.last_mut()
                    .expect("a scenario")
                    .draws
                    .push(draw.to_owned());
            }
        }
    }
    out
}

impl Scenario {
    fn get(&self, key: &str) -> Option<&str> {
        self.state
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn number(&self, key: &str) -> i32 {
        self.get(key).map_or(0, |v| v.parse().expect("number"))
    }

    /// The damage marks the original made of the scenario's hits: `zone:level,…`.
    fn marks(&self) -> Vec<DamageMark> {
        self.get("marks").map_or_else(Vec::new, |list| {
            list.split(',')
                .map(|mark| {
                    let (zone, level) = mark.split_once(':').expect("zone:level");
                    DamageMark {
                        zone: Zone::from_bit(zone.parse().expect("zone")).expect("zone bit"),
                        level: level.parse().expect("level"),
                    }
                })
                .collect()
        })
    }

    /// A Python pair such as `('LAPX', 2)` or `(10000, 12300)`.
    fn pair(&self, key: &str) -> Option<(String, String)> {
        let inner = self.get(key)?.trim_matches(|c| c == '(' || c == ')');
        let (a, b) = inner.split_once(", ")?;
        Some((a.trim_matches('\'').to_owned(), b.to_owned()))
    }

    /// The countdown as the game counts it on the PC clock.
    fn countdown(&self) -> Option<Countdown> {
        let (start, now) = self.pair("countdown")?;
        let (start, now): (i32, i32) = (start.parse().ok()?, now.parse().ok()?);
        if now > start + COUNTDOWN_MS {
            return Some(Countdown::Go);
        }
        let number = (start + COUNTDOWN_MS) / MS_PER_SECOND - now / MS_PER_SECOND;
        Some(Countdown::Number(number as u8))
    }

    fn hud_state(&self, lap_record: Option<Fixed>) -> HudState {
        let lap_times = match self.get("lap_times") {
            None | Some("-") => Vec::new(),
            Some(list) => list
                .split(',')
                .map(|t| Fixed::from_raw(t.parse().expect("time")))
                .collect(),
        };
        HudState {
            car: CarState {
                speed: Fixed::from_raw(self.number("speed")),
                rpm: Fixed::from_raw(self.number("rpm")),
                max_rpm: Fixed::from_raw(MAX_RPM),
                gear: Gear::from_slot(self.number("gear") as usize),
            },
            race: RaceState {
                lap: self.number("lap") as u8,
                sector: self.number("sector") as u8,
                laps: LAPS,
                finished: self.number("finished") == 1,
                rank: 1,
                ranking: vec![Racer {
                    name: PLAYER.to_owned(),
                    number: 1,
                    lap: self.number("lap") as u8,
                    sector: self.number("sector") as u8,
                    finished: self.number("finished") == 1,
                    lap_start: Fixed::from_raw(self.number("lap_start")),
                    ..Racer::default()
                }],
                lap_start: Fixed::from_raw(self.number("lap_start")),
                lap_times,
                clock: Fixed::from_raw(self.number("clock")),
                wrong_way: self.number("wrong_way") == 1,
                lap_record: self.get("records").and(lap_record),
                damage: self.marks(),
                ..RaceState::default()
            },
            countdown: self.countdown(),
        }
    }
}

/// The racers of the standings scenarios, in rank order, with the original's gaps.
fn place_racers(scenario: &Scenario, state: &mut HudState) {
    let Some(spec) = scenario.get("racers") else {
        return;
    };
    let racers: Vec<Racer> = spec
        .trim_matches(|c| c == '(' || c == ')')
        .split("),(")
        .enumerate()
        .map(|(r, racer)| {
            let words: Vec<&str> = racer.split(", ").collect();
            let number = |k: usize| -> f64 { words[k].parse().expect("number") };
            let (start, pace, lap, sector, status) =
                (number(1), number(2), number(3), number(4), number(5) as i32);
            let finished = status & 1 != 0;
            let laps_done = if finished {
                f64::from(LAPS)
            } else {
                (lap - 1.0).max(0.0)
            };
            Racer {
                name: words[0].trim_matches('\'').to_owned(),
                number: r as u8 + 1,
                lap: if finished { LAPS + 1 } else { lap as u8 },
                sector: sector as u8,
                finished,
                retired: status & 2 != 0,
                lap_start: Fixed::from_raw(((start + laps_done * pace) * 65536.0).round() as i32),
                gap: RacerGap::default(),
            }
        })
        .collect();
    let gaps: Vec<RacerGap> = scenario
        .get("gaps")
        .expect("gaps")
        .split(',')
        .map(|gap| {
            let (laps, time) = gap.split_once(':').expect("laps:time");
            RacerGap {
                laps: laps.parse().expect("laps"),
                time: Fixed::from_raw(time.parse().expect("time")),
            }
        })
        .collect();
    state.race.ranking = scenario
        .get("order")
        .expect("order")
        .split(',')
        .map(|r| {
            let r: usize = r.parse().expect("racer");
            Racer {
                gap: gaps[r],
                ..racers[r].clone()
            }
        })
        .collect();
    state.race.rank = scenario.number("rank") as u8;
}

/// The gap messages of the `gap_messages` scenario, with the original's gaps.
fn ask_for_gaps(scenario: &Scenario, state: &mut HudState, hud: &mut Hud) {
    if scenario.get("gap_messages").is_none() {
        return;
    }
    let gap = |key: &str| {
        let (laps, time) = scenario.get(key)?.split_once(':')?;
        Some(RacerGap {
            laps: laps.parse().ok()?,
            time: Fixed::from_raw(time.parse().ok()?),
        })
    };
    state.race.gap_ahead = gap("gap_ahead");
    state.race.gap_behind = gap("gap_behind");
    hud.raise_gap_messages(open_pod_hud::GapRequests::BOTH);
}

/// Element ids the harness can hide.
const ELEMENTS: usize = 22;
/// Words per other car in `others`: position, heading.
const OTHER_WORDS: usize = 6;

/// The cars of the radar scenario: the player's place and heading, the others'.
fn place_cars(scenario: &Scenario, state: &mut HudState) {
    let list = |key: &str| -> Vec<i32> {
        scenario
            .get(key)
            .map(|l| l.split(',').map(|v| v.parse().expect("word")).collect())
            .unwrap_or_default()
    };
    let vector = |w: &[i32]| FixedVec3::from_raw(w[0], w[1], w[2]);
    let race = &mut state.race;
    race.heading = FixedVec3::from_raw(Fixed::ONE.raw(), 0, 0);
    if let [x, y, z] = list("pos")[..] {
        race.position = FixedVec3::from_raw(x, y, z);
    }
    if let [x, y, z] = list("heading")[..] {
        race.heading = FixedVec3::from_raw(x, y, z);
    }
    race.others = list("others")
        .chunks(OTHER_WORDS)
        .enumerate()
        .map(|(k, w)| OtherRacer {
            position: vector(&w[0..3]),
            heading: vector(&w[3..6]),
            number: k as u8 + 2,
            rank: k as u8 + 2,
        })
        .collect();
}

/// BELTANE's map at normal difficulty, and the player's place on it: position, lap distance.
fn beltane_map(data: &GameData<DirSource>) -> (TrackMap, (FixedVec3, Fixed)) {
    let tracks = data
        .tracks(open_pod_formats::AssetVariant::Voodoo)
        .expect("tracks");
    let beltane = tracks.iter().find(|t| t.id == "BELTANE").expect("BELTANE");
    let track = data.load_track(beltane).expect("track");
    let level = &track.forward.difficulties[1];
    let (graph, driving) = (
        level.graph.as_ref().expect("graph"),
        level.driving_lines.as_ref().expect("lines"),
    );
    let sectors = &track
        .forward
        .beacons
        .as_ref()
        .expect("beacons")
        .sector_lines;
    let arc = &graph.arcs[MAP_ARC];
    let trail = usize::try_from(arc.trails[arc.reference]).expect("trail");
    let place = (
        driving.points(&driving.sections[arc.parent][trail])[MAP_INDEX],
        arc.distances[MAP_INDEX],
    );
    (TrackMap::new(graph, driving, sectors), place)
}

/// The map at the scenario's stage: just shown, mid-spin, after the spin, with markers.
fn show_map(hud: &mut Hud, scenario: &Scenario, state: &HudState) {
    let Some(step) = scenario.get("map") else {
        return;
    };
    // `MAP` shows it; F9 alone would not.
    hud.toggle(&[MAP_ELEMENT]);
    assert!(
        hud.frame(state, Fixed::ZERO).lines.is_empty(),
        "no map before MAP"
    );
    hud.set_map_mode(MapMode::On);
    if step == "turning" {
        hud.map_mut().expect("map").spin_to(Fixed::ONE);
    }
    for _ in 0..scenario.number("frames") {
        let _ = hud.frame(state, FRAME);
    }
    if step == "markers" {
        hud.toggle(&[MAP_ELEMENT]);
    }
}

/// The race's texts of a dictionary (`DIC_GAM`).
fn race_texts(dictionary: &open_pod_formats::dictionary::Dictionary) -> HudTexts {
    let text = |section: &str, key: &str| dictionary.text(section, key).to_owned();
    HudTexts {
        laps: text("CHRONO", "LAPS"),
        lap: text("CHRONO", "LAP"),
        best_lap: text("CHRONO", "BSTLAP"),
        your_best: text("CHRONO", "YOURBST"),
        best_total: text("CHRONO", "BSTTOTL"),
        best_part: text("CHRONO", "BSTPART"),
        part: text("CHRONO", "PART"),
        lap_prefix: text("LAPCNT", "LAPESP"),
        lap_short: text("LAPCNT", "ABRLAP"),
        completed: text("LAPCNT", "COMPLTD"),
        lap_message: text("AFFICH", "LAPX"),
        last_lap: text("AFFICH", "LASTLAP"),
        race_over: text("AFFICH", "RACEOVR"),
        version: String::new(),
    }
}

#[test]
fn every_frame_draws_what_the_original_draws() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let layout = data.load_hud_layout().expect("layout");
    let font_file = data.load_hud_fonts().expect("fonts");
    let records = data
        .load_records("BELTANE", RecordTable::TimeAttack)
        .expect("records")
        .expect("shipped");
    let lap_record = records.laps.first().map(|r| r.lap);
    let (map, on_graph) = beltane_map(&data);
    let vectors = open_pod_data::recorded_text!("hud.txt");

    for scenario in scenarios(&vectors) {
        let language = scenario.number("language") as usize;
        let dictionary = data
            .load_dictionary(LANGUAGES[language], "DIC_GAM")
            .expect("texts");
        let texts = race_texts(&dictionary);
        let unit = if language == 0 {
            SpeedUnit::Mph
        } else {
            SpeedUnit::Kmh
        };
        let mut hud = Hud::new(
            &layout,
            HudFonts::new(&font_file),
            texts,
            HudSetup {
                language,
                unit,
                mode: ModeWord::SINGLE_RACE,
                seat: Seat::Alone,
            },
        );
        let mut state = scenario.hud_state(lap_record);
        (state.race.position, state.race.lap_distance) = on_graph;
        place_cars(&scenario, &mut state);
        place_racers(&scenario, &mut state);
        ask_for_gaps(&scenario, &mut state, &mut hud);
        if let Some(only) = scenario.get("only") {
            let only: usize = only.parse().expect("element");
            let others: Vec<usize> = (0..ELEMENTS).filter(|&id| id != only).collect();
            hud.set_shown(&others, open_pod_hud::Visibility::Hidden);
        }
        hud.set_map(map.clone());
        show_map(&mut hud, &scenario, &state);
        if let Some((key, lap)) = scenario.pair("message") {
            let message = match key.as_str() {
                "LASTLAP" => LapMessage::LastLap,
                _ => LapMessage::Lap(lap.parse().expect("lap")),
            };
            hud.show_lap_message(message, state.race.clock);
        }
        if scenario.get("race_over").is_some() {
            hud.show_race_over(state.race.clock);
        }

        let frame = hud.frame(&state, FRAME);
        let lines: Vec<String> = frame
            .lines
            .iter()
            .map(|l| {
                let [r, g, b] = l.color;
                format!(
                    "{} {} {} {} {r:02x}{g:02x}{b:02x}",
                    l.from.0, l.from.1, l.to.0, l.to.1
                )
            })
            .collect();
        assert_eq!(lines, scenario.lines, "scenario {} lines", scenario.name);
        let ours: Vec<String> = frame
            .texts
            .iter()
            .filter(|d| !d.text.is_empty())
            .map(|d| {
                let size = match d.size {
                    open_pod_hud::TextSize::Full => 0,
                    open_pod_hud::TextSize::Half => 1,
                };
                let text: String = d.text.iter().map(|&b| char::from(b)).collect();
                format!(
                    "{} {} {} {size} {text}",
                    hud.fonts().get(d.font).name,
                    d.x,
                    d.y
                )
            })
            .collect();
        assert_eq!(ours, scenario.draws, "scenario {}", scenario.name);
    }
}

/// The debug elements by their keys, after `BONZAI`: the version for 4 s at its place, the
/// frame-time text in two modes, then off.
#[test]
fn the_debug_keys_show_version_and_frame_time() {
    const VERSION: usize = 14;
    const FRAME_TEXT: usize = 17;
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let layout = data.load_hud_layout().expect("layout");
    let fonts = data.load_hud_fonts().expect("fonts");
    let mut hud = Hud::new(
        &layout,
        HudFonts::new(&fonts),
        HudTexts {
            version: "Version 2 720".to_owned(),
            ..HudTexts::default()
        },
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: ModeWord::SINGLE_RACE,
            seat: Seat::Alone,
        },
    );
    let state = HudState::default();
    let texts = |hud: &mut Hud| -> Vec<(i32, i32, String)> {
        hud.frame(&state, FRAME)
            .texts
            .iter()
            .map(|d| (d.x, d.y, d.text.iter().map(|&b| char::from(b)).collect()))
            .collect()
    };
    let version = (0, 251, "Version 2 720".to_owned());

    // Their keys need `BONZAI`.
    hud.toggle(&[VERSION]);
    hud.toggle(&[FRAME_TEXT]);
    let shown = texts(&mut hud);
    assert!(!shown.contains(&version));
    assert!(!shown.iter().any(|t| (t.0, t.1) == (0, 300)));
    hud.enable_debug();

    hud.toggle(&[VERSION]);
    assert!(texts(&mut hud).contains(&version));
    for _ in 0..240 {
        let _ = texts(&mut hud);
    }
    assert!(!texts(&mut hud).contains(&version));

    let at = |hud: &mut Hud| texts(hud).into_iter().find(|t| (t.0, t.1) == (0, 300));
    hud.toggle(&[FRAME_TEXT]);
    assert_eq!(at(&mut hud).map(|t| t.2), Some("Frames = 60".to_owned()));
    hud.toggle(&[FRAME_TEXT]);
    assert_eq!(at(&mut hud).map(|t| t.2), Some("16.662 ms".to_owned()));
    hud.toggle(&[FRAME_TEXT]);
    assert_eq!(at(&mut hud), None);
}

/// The position draws only when the track has driving lines, as ranks need them: the TEST track has
/// none.
#[test]
fn the_position_needs_driving_lines() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let layout = data.load_hud_layout().expect("layout");
    let fonts = data.load_hud_fonts().expect("fonts");
    let mut hud = Hud::new(
        &layout,
        HudFonts::new(&fonts),
        HudTexts::default(),
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: ModeWord::SINGLE_RACE,
            seat: Seat::Alone,
        },
    );
    let mut shown = |lines: DrivingLines| -> bool {
        let state = HudState {
            race: RaceState {
                driving_lines: lines,
                ..RaceState::default()
            },
            ..HudState::default()
        };
        hud.frame(&state, FRAME)
            .texts
            .iter()
            .any(|d| d.text.as_slice() == b"0/0")
    };
    assert!(shown(DrivingLines::Present));
    assert!(!shown(DrivingLines::Absent));
}

/// A new lap record blinks its holder's name for 3 s where the record's time stands, then the time
/// is back (3 s, 0.1 s on, 0.1 s off).
#[test]
fn a_new_lap_record_blinks_its_holder() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let layout = data.load_hud_layout().expect("layout");
    let fonts = data.load_hud_fonts().expect("fonts");
    let mut hud = Hud::new(
        &layout,
        HudFonts::new(&fonts),
        HudTexts {
            best_lap: "BEST LAP".to_owned(),
            ..HudTexts::default()
        },
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: ModeWord::SINGLE_RACE,
            seat: Seat::Alone,
        },
    );
    let mut state = HudState {
        race: RaceState {
            lap_record: Some(Fixed::from_int(50)),
            ..RaceState::default()
        },
        ..HudState::default()
    };
    let shown = |hud: &mut Hud, state: &HudState| -> Vec<String> {
        hud.frame(state, FRAME)
            .texts
            .iter()
            .map(|d| d.text.iter().map(|&b| char::from(b)).collect())
            .collect()
    };
    let time = "00'50\"00".to_owned();
    assert!(shown(&mut hud, &state).contains(&time));

    hud.show_lap_record("Viper", state.race.clock);
    let texts = shown(&mut hud, &state);
    assert!(texts.contains(&"Viper".to_owned()), "{texts:?}");
    assert!(!texts.contains(&time));
    assert!(texts.contains(&"BEST LAP".to_owned()));

    state.race.clock = Fixed::from_int(3);
    let _ = shown(&mut hud, &state);
    assert!(shown(&mut hud, &state).contains(&time));
}

/// `LABEL`'s names: centred over the point, standing on it, only wholly inside the view.
#[test]
fn a_label_stands_centred_inside_the_view() {
    let Some(root) = locate_data_dir(None) else {
        return;
    };
    let data = GameData::new(DirSource::new(root));
    let layout = data.load_hud_layout().expect("layout");
    let fonts = data.load_hud_fonts().expect("fonts");
    let hud = Hud::new(
        &layout,
        HudFonts::new(&fonts),
        HudTexts::default(),
        HudSetup {
            language: 0,
            unit: SpeedUnit::Mph,
            mode: ModeWord::SINGLE_RACE,
            seat: Seat::Alone,
        },
    );
    let view = (640, 480);
    let label = hud
        .label("PILOT", (320, 240), TextSize::Full, view)
        .expect("inside");
    let (width, _) = hud
        .fonts()
        .get(label.font)
        .measure(&label.text, TextSize::Full);
    assert!(width > 0);
    assert_eq!((label.x, label.y), (320 - width / 2, 240));

    assert_eq!(hud.label("PILOT", (1, 240), TextSize::Full, view), None);
    assert_eq!(hud.label("PILOT", (320, 1), TextSize::Full, view), None);
    assert_eq!(hud.label("PILOT", (320, 480), TextSize::Full, view), None);
}
