// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's HUD: `HABI.BIN`, its fonts and texts, the toggle keys.

use anyhow::{Context, Result};
use open_pod_data::{AssetSource, GameData, Language, RecordTable};
use open_pod_formats::track::Track;
use open_pod_hud::{
    Hud, HudFonts, HudSetup, HudState, HudTexts, LapMessage, ModeWord, Seat, SpeedUnit, TrackMap,
};
use open_pod_math::Fixed;
use open_pod_physics::{Difficulty, RaceMessage, RunKind};

use crate::cli::HudVisibility;
use crate::session::{NewBest, Notice, PLAYER, Session};
use open_pod_render::{GpuHud, Viewport};
use raylib::prelude::*;

/// The dictionary's race-message and lap-time sections.
pub(crate) const MESSAGES: &str = "AFFICH";
const CHRONO: &str = "CHRONO";

/// The race a HUD is loaded for.
#[derive(Clone, Copy)]
pub(crate) struct HudRace<'a> {
    pub(crate) track: &'a Track,
    /// Its driving lines draw the map.
    pub(crate) difficulty: Difficulty,
    pub(crate) mode: ModeWord,
    /// Humans with a view.
    pub(crate) humans: usize,
}

/// The HUDs of the views, with their glyph pages and keys.
pub(crate) struct GameHud {
    /// By human: one alone, split screen's two.
    views: Vec<ViewHud>,
    gpu: GpuHud,
    /// The time of the frame being drawn.
    dt: Fixed,
    /// A network race's notices: `AFFICH/PQUIT1`, `PQUIT2`, `PRANKED`.
    notices: NoticeTexts,
    visibility: HudVisibility,
}

/// The dictionary's notices, `%s` a name, `%ld` a rank.
struct NoticeTexts {
    left: String,
    left_two: String,
    arrived: String,
}

impl NoticeTexts {
    /// The notice's lines: two leavers together in one, others each in theirs.
    fn lines(&self, notice: &Notice) -> Vec<String> {
        match notice {
            Notice::Left(names) => match names.as_slice() {
                [first, second] => vec![fill(&self.left_two, &[first, second])],
                names => names.iter().map(|name| fill(&self.left, &[name])).collect(),
            },
            Notice::Arrived { name, rank } => {
                vec![fill(&self.arrived, &[name]).replacen("%ld", &rank.to_string(), 1)]
            }
        }
    }
}

/// `text` with its `%s` filled in order.
fn fill(text: &str, names: &[&str]) -> String {
    names
        .iter()
        .fold(text.to_owned(), |text, name| text.replacen("%s", name, 1))
}

/// `LABEL`'s name over a car: where it stands in the view's pixels, and its size.
pub(crate) struct Label<'s> {
    pub(crate) name: &'s str,
    pub(crate) at: (f32, f32),
    pub(crate) size: open_pod_hud::TextSize,
}

/// A view's HUD and its player's key combinations, with the elements they toggle.
struct ViewHud {
    hud: Hud,
    bindings: Vec<(Vec<KeyboardKey>, Vec<usize>)>,
}

impl GameHud {
    /// A damage mark's glyph and place, as a championship save keeps them.
    pub(crate) fn damage_mark_look(
        &self,
        mark: open_pod_hud::DamageMark,
    ) -> Option<(u8, (i32, i32))> {
        self.views[PLAYER].hud.damage_mark_look(mark)
    }

    /// The HUDs of the race's views: the whole screen's alone, split screen's for two.
    pub(crate) fn load<S: AssetSource>(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        data: &GameData<S>,
        language: Language,
        race: HudRace<'_>,
    ) -> Result<Self> {
        let HudRace {
            track,
            difficulty,
            mode,
            humans,
        } = race;
        let layout = data.load_hud_layout()?;
        let fonts = data.load_hud_fonts()?;
        let dictionary = data.load_dictionary(language, open_pod_data::GAME_TEXTS)?;
        let text = |section: &str, key: &str| dictionary.text(section, key).to_owned();
        let texts = HudTexts {
            laps: text(CHRONO, "LAPS"),
            lap: text(CHRONO, "LAP"),
            best_lap: text(CHRONO, "BSTLAP"),
            your_best: text(CHRONO, "YOURBST"),
            best_total: text(CHRONO, "BSTTOTL"),
            best_part: text(CHRONO, "BSTPART"),
            part: text(CHRONO, "PART"),
            lap_prefix: text("LAPCNT", "LAPESP"),
            lap_short: text("LAPCNT", "ABRLAP"),
            completed: text("LAPCNT", "COMPLTD"),
            lap_message: text(MESSAGES, "LAPX"),
            last_lap: text(MESSAGES, "LASTLAP"),
            race_over: text(MESSAGES, "RACEOVR"),
            version: format!("Version {}", env!("CARGO_PKG_VERSION")),
        };
        let notices = NoticeTexts {
            left: text(MESSAGES, "PQUIT1"),
            left_two: text(MESSAGES, "PQUIT2"),
            arrived: text(MESSAGES, "PRANKED"),
        };
        let gpu = GpuHud::upload(rl, thread, &fonts).context("HUD pages")?;
        let seats: &[Seat] = if humans > 1 {
            &[Seat::SplitFirst, Seat::SplitSecond]
        } else {
            &[Seat::Alone]
        };
        let views = seats
            .iter()
            .map(|&seat| {
                let mut hud = Hud::new(
                    &layout,
                    HudFonts::new(&fonts),
                    texts.clone(),
                    HudSetup {
                        language: language.index(),
                        unit: speed_unit(language),
                        mode,
                        seat,
                    },
                );
                // No map in split screen.
                if seat == Seat::Alone
                    && let Some(map) = track_map(track, difficulty)
                {
                    hud.set_map(map);
                }
                let bindings = hud
                    .key_bindings()
                    .into_iter()
                    .filter_map(|(names, ids)| {
                        let keys = names
                            .iter()
                            .map(|name| key(name))
                            .collect::<Option<Vec<_>>>()?;
                        Some((keys, ids))
                    })
                    .collect();
                ViewHud { hud, bindings }
            })
            .collect();
        Ok(Self {
            views,
            gpu,
            dt: Fixed::ZERO,
            notices,
            visibility: HudVisibility::Shown,
        })
    }

    /// The `MAP` code's map mode, in every view.
    pub(crate) fn set_map_mode(&mut self, mode: open_pod_hud::MapMode) {
        for view in &mut self.views {
            view.hud.set_map_mode(mode);
        }
    }

    /// `--hud`: whether `draw` draws anything.
    pub(crate) fn set_visibility(&mut self, visibility: HudVisibility) {
        self.visibility = visibility;
    }

    /// The `BONZAI` code: the debug elements' keys work.
    pub(crate) fn enable_debug(&mut self) {
        for view in &mut self.views {
            view.hud.enable_debug();
        }
    }

    /// Toggles the elements of a combination when its last key goes down.
    pub(crate) fn handle_keys(&mut self, rl: &RaylibHandle) {
        for view in &mut self.views {
            for (keys, ids) in &view.bindings {
                let all_down = keys.iter().all(|&k| rl.is_key_down(k));
                let one_pressed = keys.iter().any(|&k| rl.is_key_pressed(k));
                if all_down && one_pressed {
                    view.hud.toggle(ids);
                }
            }
        }
    }

    /// Takes a frame's time and what the race announced in it, each human's to their view.
    pub(crate) fn update(&mut self, session: &mut Session, frame_micros: u64) {
        self.dt = frame_dt(frame_micros);
        let bests = session.take_new_bests();
        let notices: Vec<String> = (session.take_notices().iter())
            .flat_map(|notice| self.notices.lines(notice))
            .collect();
        let humans = session.views.clone();
        for (view, human) in self.views.iter_mut().zip(humans) {
            let now = session.humans[human]
                .race
                .as_ref()
                .map_or(Fixed::ZERO, |race| race.clock);
            for message in session.take_announcements(human) {
                announce(&mut view.hud, message, now);
            }
            for best in &bests {
                match best {
                    NewBest::Sector(holder) => view.hud.show_sector_record(holder, now),
                    NewBest::Lap(holder) => view.hud.show_lap_record(holder, now),
                    NewBest::Session(player) => view.hud.show_session_best(player, now),
                    NewBest::Total(holder) => view.hud.show_total_record(holder, now),
                }
            }
            view.hud
                .raise_gap_messages(session.take_gap_requests(human));
            for line in &notices {
                view.hud.show_notice(line, now);
            }
        }
    }

    /// Draws the first view's labels, then each human's HUD into their view.
    pub(crate) fn draw(
        &mut self,
        d: &mut impl RaylibDraw,
        viewports: &[Viewport],
        session: &Session,
        labels: &[Label<'_>],
    ) {
        if self.visibility == HudVisibility::Hidden {
            return;
        }
        if let (Some(view), Some(&viewport)) = (self.views.first(), viewports.first()) {
            let scale = open_pod_render::layout_scale(viewport, view.hud.seat());
            let size = (
                (viewport.width as f32 / scale) as i32,
                (viewport.height as f32 / scale) as i32,
            );
            let offset = (viewport.x as f32, viewport.y as f32, scale);
            for label in labels {
                let at = (
                    (label.at.0 / scale).round() as i32,
                    (label.at.1 / scale).round() as i32,
                );
                if let Some(text) = view.hud.label(label.name, at, label.size, size) {
                    let placed = (text.font, text.x, text.y, text.size);
                    let fonts = view.hud.fonts();
                    self.gpu
                        .draw_text(d, fonts, placed, &text.text, offset, Color::WHITE);
                }
            }
        }
        for ((view, &viewport), &human) in self.views.iter_mut().zip(viewports).zip(&session.views)
        {
            let state: HudState = session.view_hud_state(human);
            let frame = view.hud.frame(&state, self.dt);
            let seat = view.hud.seat();
            self.gpu.draw(d, viewport, seat, view.hud.fonts(), &frame);
        }
    }
}

/// Starts the message of what the race announced at race time `now`.
fn announce(hud: &mut Hud, message: RaceMessage, now: Fixed) {
    match message {
        RaceMessage::Lap(lap) => hud.show_lap_message(LapMessage::Lap(lap), now),
        RaceMessage::LastLap => hud.show_lap_message(LapMessage::LastLap, now),
        RaceMessage::Finished => hud.show_race_over(now),
    }
}

/// The HUD's kind of run.
pub(crate) fn hud_run(kind: RunKind) -> open_pod_hud::Run {
    match kind {
        RunKind::Race => open_pod_hud::Run::Race,
        RunKind::TimeAttack => open_pod_hud::Run::TimeAttack,
        RunKind::FreePractice => open_pod_hud::Run::FreePractice,
    }
}

/// The record table of a run at a difficulty: Time Attack has its own.
pub(crate) fn record_table(kind: RunKind, difficulty: Difficulty) -> RecordTable {
    match (kind, difficulty) {
        (RunKind::TimeAttack | RunKind::FreePractice, _) => RecordTable::TimeAttack,
        (RunKind::Race, Difficulty::Easy) => RecordTable::Easy,
        (RunKind::Race, Difficulty::Normal) => RecordTable::Normal,
        (RunKind::Race, Difficulty::Hard) => RecordTable::Hard,
    }
}

/// The map of the race's graph, if the track has one.
fn track_map(track: &Track, difficulty: Difficulty) -> Option<TrackMap> {
    let level = track.forward.difficulties.get(difficulty.track_level())?;
    let (graph, lines) = (level.graph.as_ref()?, level.driving_lines.as_ref()?);
    let sectors = &track.forward.beacons.as_ref()?.sector_lines;
    Some(TrackMap::new(graph, lines, sectors))
}

/// A frame's time in the game's 16.16 units, as its clock converts: 65 units a millisecond,
/// `µs · 65 / 1000` (one second is 65000, a little under 1.0).
fn frame_dt(micros: u64) -> Fixed {
    const UNITS_PER_MS: u64 = 65;
    const MICROS_PER_MS: u64 = 1000;
    Fixed::from_raw(i32::try_from(micros * UNITS_PER_MS / MICROS_PER_MS).unwrap_or(i32::MAX))
}

/// English counts in mph, the others in km/h.
fn speed_unit(language: Language) -> SpeedUnit {
    match language {
        Language::English => SpeedUnit::Mph,
        _ => SpeedUnit::Kmh,
    }
}

/// A key of `HABI.BIN` by its `DirectInput` name.
fn key(name: &str) -> Option<KeyboardKey> {
    Some(match name {
        "Home" => KeyboardKey::KEY_HOME,
        "PgUp" => KeyboardKey::KEY_PAGE_UP,
        "Delete" => KeyboardKey::KEY_DELETE,
        "End" => KeyboardKey::KEY_END,
        "PgDn" => KeyboardKey::KEY_PAGE_DOWN,
        "F3" => KeyboardKey::KEY_F3,
        "F4" => KeyboardKey::KEY_F4,
        "F5" => KeyboardKey::KEY_F5,
        "F6" => KeyboardKey::KEY_F6,
        "F7" => KeyboardKey::KEY_F7,
        "F8" => KeyboardKey::KEY_F8,
        "F9" => KeyboardKey::KEY_F9,
        "Shift" => KeyboardKey::KEY_LEFT_SHIFT,
        "Ctrl" => KeyboardKey::KEY_LEFT_CONTROL,
        "S" => KeyboardKey::KEY_S,
        "R" => KeyboardKey::KEY_R,
        "T" => KeyboardKey::KEY_T,
        _ => return None,
    })
}

#[cfg(test)]
mod notice_tests {
    use super::*;

    /// The dictionary's English texts: one leaver, a machine's two, an arrival with its rank.
    #[test]
    fn notices_fill_in_names_and_ranks() {
        let texts = NoticeTexts {
            left: "%s left the race".into(),
            left_two: "%s and %s left the race".into(),
            arrived: "%s Ranked %ld".into(),
        };
        let left = |names: &[&str]| Notice::Left(names.iter().map(|&n| n.into()).collect());
        assert_eq!(texts.lines(&left(&["Bob"])), ["Bob left the race"]);
        assert_eq!(
            texts.lines(&left(&["Bob", "Cid"])),
            ["Bob and Cid left the race"]
        );
        let arrived = Notice::Arrived {
            name: "Ann".into(),
            rank: 3,
        };
        assert_eq!(texts.lines(&arrived), ["Ann Ranked 3"]);
    }
}
