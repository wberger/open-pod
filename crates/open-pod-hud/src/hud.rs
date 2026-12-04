// SPDX-License-Identifier: GPL-3.0-or-later
//! The HUD of one player: its elements from `HABI.BIN` and the time panel.
//!
//! A frame is a list of text draws on the 640×480 layout, in the game's order:
//!
//! ```text
//! countdown → elements by id → time panel → wrong way
//! ```

use open_pod_formats::hud::{ElementClass, Layout, LayoutRecord};
use open_pod_math::{Fixed, FixedVec3};

use crate::fonts::{FontId, HudFonts, TextSize};
use crate::map::{LineDraw, MapPlayer, TrackMap};
use crate::message::{self, Tick, TimedMessage};
use crate::state::{Countdown, DamageMark, DrivingLines, HudState, Players, REVERSE, Racer, Run};

mod attack;
mod debug;
mod gaps;
mod layout;
mod panel;

use attack::SplitsFlash;
use debug::{FrameText, VERSION_TIME};
use gaps::{GAP_SHOWN, GapMessage, Gaps, Row, Shown, gap_text};
use layout::{Parameters, player_keys, position, select, tag};
use panel::{PanelLayout, panel_layout};

/// The layout's screen size: the 3dfx build scales from it.
pub const LAYOUT_WIDTH: i32 = 640;
/// See [`LAYOUT_WIDTH`].
pub const LAYOUT_HEIGHT: i32 = 480;
/// The display mode of 640×480 on 3dfx: its records apply.
const VIDEO_MODE: i32 = 4;

/// Whose HUD on which screen: the player count picks the layout's records, the view the keys (`/0`,
/// `/1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    /// One player on the whole screen.
    Alone,
    /// Split screen's first view, which also shows the screen's own elements.
    SplitFirst,
    /// Split screen's second view.
    SplitSecond,
}

impl Seat {
    /// The player count whose records apply.
    const fn players(self) -> i32 {
        match self {
            Self::Alone => 1,
            Self::SplitFirst | Self::SplitSecond => 2,
        }
    }

    /// The key group of the records' key line.
    const fn key_group(self) -> &'static str {
        match self {
            Self::Alone | Self::SplitFirst => "0",
            Self::SplitSecond => "1",
        }
    }

    /// The layout's height: a split view is half the screen.
    #[must_use]
    pub const fn layout_height(self) -> i32 {
        match self {
            Self::Alone => LAYOUT_HEIGHT,
            Self::SplitFirst | Self::SplitSecond => LAYOUT_HEIGHT / 2,
        }
    }

    /// The least width the layout may be squeezed to: alone the whole layout, which has the
    /// map unanchored; in split screen the corners may come together until the position (to
    /// x 96) and the ranking (from x 385) are 49 apart.
    #[must_use]
    pub const fn least_width(self) -> i32 {
        match self {
            Self::Alone => LAYOUT_WIDTH,
            Self::SplitFirst | Self::SplitSecond => SPLIT_LEAST_WIDTH,
        }
    }

    const fn split(self) -> bool {
        !matches!(self, Self::Alone)
    }
}

/// The two-player layout's least width ([`Seat::least_width`]).
const SPLIT_LEAST_WIDTH: i32 = 400;
/// Game-mode word of a single race: elements off in it are not loaded. The game-mode word the
/// layout leaves elements out by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeWord(pub u32);

impl ModeWord {
    /// A single race.
    pub const SINGLE_RACE: Self = Self(0x1 | 0x8);
    /// Time Attack over laps, with the own-ghost bits GO sets.
    pub const THREE_LAPS: Self = Self(0xA014);
    /// Free practice, with the same bits.
    pub const FREE_PRACTICE: Self = Self(0xA214);
    /// Ghosts, the own ghost's first run.
    pub const OWN_GHOST_FIRST: Self = Self(0xA104);
    /// Ghosts, the own ghost raced: its load sets `0x4000`.
    pub const OWN_GHOST: Self = Self(0xC104);
    /// Ghosts, the Top 5.
    pub const TOP_5: Self = Self(0x4104);
}

/// Speed factors: m/s to mph and to km/h, 16.16.
const MPH: i64 = 0x2_4001;
const KMH: i64 = 0x3_999A;
/// The speed string: two spaces, then the digits; drawn from its last three characters.
const SPEED_PADDING: &str = "  ";

/// Rows of the time panel's lap list in display mode 4.
const LAP_ROWS: usize = 5;
/// The radar's headings: cos 22.5°, cos 67.5°, −cos 67.5°, −cos 22.5°; an arrow index past each the
/// cosine is not above.
const RADAR_COSINES: [i32; 4] = [0xEC83, 0x61F7, -0x61F7, -0xEC83];
/// Arrows to the right count back from here.
const RADAR_ARROWS: usize = 8;
/// The panel measures its font with this.
const SAMPLE: &[u8] = b"0";
/// Not translated.
const WRONG_WAY: &[u8] = b"WRONG WAY!";
/// The countdown's numbers.
const GO: &[u8] = b"GO!";
/// The ranking shows at most this many rows.
const MOST_RANKING_ROWS: usize = 10;

/// What a text draw shows: the blitter's arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextDraw {
    /// The font.
    pub font: FontId,
    /// Left edge.
    pub x: i32,
    /// The line the text stands on.
    pub y: i32,
    /// Latin-1 characters; each one picks a glyph.
    pub text: Vec<u8>,
    /// Full or half size.
    pub size: TextSize,
    /// The screen edge it keeps to on a wider screen.
    pub anchor: Anchor,
    /// The edge it keeps to on a taller one.
    pub edge: Edge,
    /// 0 clear to 255 solid: the 3dfx build fades a toggled element.
    pub opacity: u8,
}

/// Solid.
pub const OPAQUE: u8 = u8::MAX;
/// A toggled element fades in or out over this long (past `0xFFFF`).
const FADE_TIME: Fixed = Fixed::ONE;

/// An element fading after its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fade {
    /// Shown again: from clear to solid.
    In(Fixed),
    /// Hidden: from solid to clear, then gone.
    Out(Fixed),
}

impl Fade {
    /// The text's weight (`grAlphaBlendFunction` with alpha `(1 − t)·255`).
    fn opacity(self) -> u8 {
        let t = |t: Fixed| i64::from(t.raw().clamp(0, FADE_TIME.raw()));
        let full = i64::from(OPAQUE);
        let weight = match self {
            Self::In(time) => t(time) * full,
            Self::Out(time) => (i64::from(FADE_TIME.raw()) - t(time)) * full,
        };
        (weight / i64::from(FADE_TIME.raw())) as u8
    }
}

/// Where a text stays when the screen is wider than 4:3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// At the left edge.
    Left,
    /// In the middle.
    Centre,
    /// At the right edge.
    Right,
}

impl Anchor {
    /// The side of the layout a place is on.
    fn of(x: i32) -> Self {
        if x < LAYOUT_WIDTH / 2 {
            Self::Left
        } else {
            Self::Right
        }
    }
}

/// Where a text stays when the view is taller than the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// At the top.
    Top,
    /// At the bottom.
    Bottom,
    /// In the middle, no wider for the view than alone on the screen: the messages there.
    Middle,
}

impl Edge {
    /// The half of a layout `height` tall a place is in.
    const fn of(y: i32, height: i32) -> Self {
        if y > height / 2 {
            Self::Bottom
        } else {
            Self::Top
        }
    }
}

/// The unit of the speed: the game picks it by language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedUnit {
    /// English and the rest.
    Mph,
    /// French, German, Spanish, Italian.
    Kmh,
}

/// The dictionary texts the HUD shows (`DIC_GAM`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HudTexts {
    /// `CHRONO/LAPS`: the lap list's heading.
    pub laps: String,
    /// `CHRONO/LAP`: "Lap", one lap down.
    pub lap: String,
    /// `CHRONO/BSTLAP`: the lap record's label.
    pub best_lap: String,
    /// `CHRONO/YOURBST`: the session's best lap's label.
    pub your_best: String,
    /// `CHRONO/BSTTOTL`: the total record's label.
    pub best_total: String,
    /// `CHRONO/BSTPART`: the sector records' label.
    pub best_part: String,
    /// `CHRONO/PART`: its first letter marks the sector in the ranking.
    pub part: String,
    /// `LAPCNT/LAPESP`: "Lap ".
    pub lap_prefix: String,
    /// `LAPCNT/ABRLAP`: "Lap", short.
    pub lap_short: String,
    /// `LAPCNT/COMPLTD`.
    pub completed: String,
    /// `AFFICH/LAPX`: "Lap", with the lap's number after it.
    pub lap_message: String,
    /// `AFFICH/LASTLAP`.
    pub last_lap: String,
    /// `AFFICH/RACEOVR`.
    pub race_over: String,
    /// The version text; the game's is "Version 2 720".
    pub version: String,
}

/// A frame of the HUD: its texts and the track map's lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HudFrame {
    /// Texts, in drawing order.
    pub texts: Vec<TextDraw>,
    /// Lines, drawn before the texts.
    pub lines: Vec<LineDraw>,
}

/// The damage glyphs' columns in `/sd` by zone group, and the zones that start a group: rear below
/// 3, sides below 9, front the rest.
const REAR_COLUMN: usize = 0;
const SIDE_COLUMN: usize = 3;
const FRONT_COLUMN: usize = 6;
const SIDE_ZONES: u8 = 3;
const FRONT_ZONES: u8 = 9;
/// Marks of this level take the first damage font.
const LIGHT_DAMAGE: u8 = 1;

/// The rev dial, hidden while the map shows.
const REV_DIAL: usize = 3;

/// What the race announces at the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LapMessage {
    /// A lap begins, by its number.
    Lap(u8),
    /// The last lap begins.
    LastLap,
}

/// A loaded element, its position resolved.
#[derive(Clone, Debug)]
struct Element {
    id: usize,
    class: ElementClass,
    font: Option<FontId>,
    size: TextSize,
    x: i32,
    y: i32,
    glyphs: Vec<u8>,
    parameters: Parameters,
    visible: bool,
    keys: Vec<String>,
    fade: Option<Fade>,
}

/// Whether F9 shows the track map: the `MAP` code's map mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapMode {
    /// F9 shows nothing.
    #[default]
    Off,
    /// F9 steps the map.
    On,
}

/// The gap messages asked for: to the car ahead, to the car behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GapRequests {
    /// The gap to the car ahead.
    pub ahead: bool,
    /// The gap to the car behind.
    pub behind: bool,
}

impl GapRequests {
    /// Both messages.
    pub const BOTH: Self = Self {
        ahead: true,
        behind: true,
    };
}

/// Whether elements are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Drawn.
    Shown,
    /// Not drawn.
    Hidden,
}

/// Whether the debug elements' keys work: the `BONZAI` code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DebugKeys {
    /// Their keys do nothing.
    #[default]
    Off,
    /// Their keys switch them.
    On,
}

/// The HUD of the player.
#[derive(Clone, Debug)]
pub struct Hud {
    seat: Seat,
    fonts: HudFonts,
    elements: Vec<Element>,
    texts: HudTexts,
    unit: SpeedUnit,
    panel_fonts: [(FontId, TextSize); 2],
    /// The panel of the run shown, of a race, and of Time Attack.
    panel: PanelLayout,
    race_panel: PanelLayout,
    attack_panel: PanelLayout,
    /// Two players taking turns: the lap list lower.
    turns_panel: PanelLayout,
    panel_shown: bool,
    /// Shown by the lap counter in its place, for a while.
    lap_message: Option<TimedMessage>,
    /// Shown by the panel during the end countdown.
    race_over: Option<TimedMessage>,
    /// A network race's notice: who left (`PQUIT1`, `PQUIT2`), who arrived (`PRANKED`).
    notice: Option<TimedMessage>,
    /// A new lap record's holder, blinking where the record's time stands (view flag
    /// `0x800`).
    lap_record_holder: Option<TimedMessage>,
    /// Blinking in place of their times: the total record's new holder (flag `0x1000`), the
    /// player at a new best of the session (`0x400`), a sector record's new holder (`0x2000`).
    total_record_holder: Option<TimedMessage>,
    session_best_holder: Option<TimedMessage>,
    sector_record_holder: Option<TimedMessage>,
    /// The last lap's splits after the line.
    splits_flash: SplitsFlash,
    /// The gap messages, to the car ahead and to the car behind, and whether the race asked for
    /// them (view flags `0x20`, `0x10`).
    gap_ahead: GapMessage,
    gap_behind: GapMessage,
    /// The track map, if the track has a graph.
    map: Option<TrackMap>,
    map_mode: MapMode,
    debug: DebugKeys,
    /// Seconds the version text still shows.
    version_left: Fixed,
    frame_text: FrameText,
    frame_graph: bool,
    /// The last frames' times, newest last.
    frame_times: std::collections::VecDeque<Fixed>,
    /// The ranking's gaps, kept between frames.
    gaps: std::cell::RefCell<Gaps>,
}

/// What a HUD is made for: the player's language and unit, the game mode, the seat.
#[derive(Clone, Copy, Debug)]
pub struct HudSetup {
    /// The glyph strings' language: its place in the game's language table.
    pub language: usize,
    /// Miles or kilometres an hour.
    pub unit: SpeedUnit,
    /// The game mode, which leaves elements out.
    pub mode: ModeWord,
    /// Whose view.
    pub seat: Seat,
}

impl Hud {
    /// The HUD of a run at 640×480 as `setup` says.
    #[must_use]
    pub fn new(layout: &Layout, fonts: HudFonts, texts: HudTexts, setup: HudSetup) -> Self {
        let HudSetup {
            language,
            unit,
            mode,
            seat,
        } = setup;
        let records = select(layout, seat.players());
        // An element is left out in the game modes it lists. In split screen the screen's own
        // elements show in the first view only, the map not at all. *Port:* each view has its time
        // panel, whose blocks are per view.
        let shown_here = |record: &&&LayoutRecord| match (seat, record.class) {
            (Seat::Alone, _) | (_, ElementClass::Chronos) => true,
            (_, ElementClass::Map) => false,
            (Seat::SplitFirst, _) => true,
            (Seat::SplitSecond, _) => record.players > 0,
        };
        let elements: Vec<Element> = records
            .iter()
            .flatten()
            .filter(|record| !record.off_in_modes.contains(&mode.0))
            .filter(shown_here)
            .map(|record| {
                let (x, y) = position(&records, record.id, 0);
                Element {
                    id: record.id,
                    class: record.class,
                    font: record.font.as_deref().and_then(|name| fonts.find(name)),
                    size: TextSize::from_param(record.param),
                    x,
                    y,
                    glyphs: latin1(record.glyphs_for(language)),
                    parameters: Parameters::parse(&record.parameters),
                    visible: record.visible != 0,
                    keys: player_keys(&record.keys, seat.key_group()),
                    fade: None,
                }
            })
            .collect();

        let chronos = elements.iter().find(|e| e.class == ElementClass::Chronos);
        let panel_fonts = chronos.map_or([(FontId(0), TextSize::Full); 2], |e| {
            let fonts = e.parameters.fonts(tag::FONTS, &fonts);
            let sizes = e.parameters.sizes(tag::SIZES);
            let at = |k: usize| {
                (
                    fonts.get(k).copied().unwrap_or(FontId(0)),
                    sizes.get(k).copied().unwrap_or(TextSize::Full),
                )
            };
            [at(0), at(1)]
        });
        let height = seat.layout_height();
        let layout =
            |run, players| panel_layout(&fonts, panel_fonts, &texts, (run, players), height);
        let race_panel = layout(Run::Race, Players::One);
        let attack_panel = layout(Run::TimeAttack, Players::One);
        let turns_panel = layout(Run::TimeAttack, Players::TakingTurns);
        Self {
            seat,
            fonts,
            elements,
            texts,
            unit,
            panel_fonts,
            panel: race_panel,
            race_panel,
            attack_panel,
            turns_panel,
            panel_shown: true,
            lap_message: None,
            race_over: None,
            notice: None,
            lap_record_holder: None,
            total_record_holder: None,
            session_best_holder: None,
            sector_record_holder: None,
            splits_flash: SplitsFlash::default(),
            gap_ahead: GapMessage::default(),
            gap_behind: GapMessage::default(),
            map: None,
            map_mode: MapMode::Off,
            debug: DebugKeys::Off,
            version_left: Fixed::ZERO,
            frame_text: FrameText::Off,
            frame_graph: false,
            frame_times: std::collections::VecDeque::new(),
            gaps: std::cell::RefCell::default(),
        }
    }

    /// The fonts, for drawing.
    #[must_use]
    pub fn fonts(&self) -> &HudFonts {
        &self.fonts
    }

    /// Its seat.
    #[must_use]
    pub const fn seat(&self) -> Seat {
        self.seat
    }

    /// A damage mark's glyph and its place from the car's outline (`/sd`, `/cd`), as a
    /// championship save keeps them; `None` without the outline or that glyph.
    #[must_use]
    pub fn damage_mark_look(&self, mark: DamageMark) -> Option<(u8, (i32, i32))> {
        let e = self
            .elements
            .iter()
            .find(|e| e.class == ElementClass::Damage)?;
        mark_look(e, mark)
    }

    /// The player's key combinations, such as `["F4"]`, and the elements each one toggles.
    #[must_use]
    pub fn key_bindings(&self) -> Vec<(Vec<String>, Vec<usize>)> {
        let mut bindings: Vec<(Vec<String>, Vec<usize>)> = Vec::new();
        for element in &self.elements {
            if element.keys.is_empty() {
                continue;
            }
            match bindings.iter_mut().find(|(keys, _)| *keys == element.keys) {
                Some((_, ids)) => ids.push(element.id),
                None => bindings.push((element.keys.clone(), vec![element.id])),
            }
        }
        bindings
    }

    /// Gives the HUD its track map.
    pub fn set_map(&mut self, map: TrackMap) {
        self.map = Some(map);
    }

    /// The track map, if it has one.
    pub fn map_mut(&mut self) -> Option<&mut TrackMap> {
        self.map.as_mut()
    }

    /// Asks for the gap messages: to the car ahead when the player's crossing counts at rank 2 or
    /// lower, to the car behind when that car's does. A message already running is not started
    /// again.
    pub fn raise_gap_messages(&mut self, asked: GapRequests) {
        self.gap_ahead.due |= asked.ahead;
        self.gap_behind.due |= asked.behind;
    }

    /// Shows or hides elements at once, without the fade: as a race mode sets them up.
    pub fn set_shown(&mut self, ids: &[usize], visibility: Visibility) {
        let shown = visibility == Visibility::Shown;
        for element in self.elements.iter_mut().filter(|e| ids.contains(&e.id)) {
            if element.class == ElementClass::Chronos {
                self.panel_shown = shown;
            } else {
                element.visible = shown;
                element.fade = None;
            }
        }
    }

    /// The map mode: on, the map shows without marks; off, it hides.
    pub fn set_map_mode(&mut self, mode: MapMode) {
        self.map_mode = mode;
        if let Some(map) = &mut self.map {
            map.markers = false;
        }
        let shown = mode == MapMode::On;
        for element in self
            .elements
            .iter_mut()
            .filter(|e| e.class == ElementClass::Map)
        {
            element.visible = shown;
            element.fade = None;
        }
    }

    /// `LABEL`'s name over a car: in the map's font, centred on `x`, standing on `y`, all within a
    /// view of `(width, height)` layout pixels, else `None`.
    #[must_use]
    pub fn label(
        &self,
        name: &str,
        (x, y): (i32, i32),
        size: TextSize,
        (width, height): (i32, i32),
    ) -> Option<TextDraw> {
        let font = self
            .elements
            .iter()
            .find(|e| e.class == ElementClass::Map)?
            .font?;
        let text = latin1(name);
        let (text_width, text_height) = self.fonts.get(font).measure(&text, size);
        let left = x - text_width / 2;
        let inside = (0..width - text_width).contains(&left) && (text_height..height).contains(&y);
        inside.then_some(TextDraw {
            font,
            x: left,
            y,
            text,
            size,
            anchor: Anchor::Left,
            edge: Edge::Top,
            opacity: OPAQUE,
        })
    }

    /// The debug elements' keys work from now on (`BONZAI`).
    pub fn enable_debug(&mut self) {
        self.debug = DebugKeys::On;
    }

    /// Shows or hides elements; the chronos element switches the panel. The map goes hidden → shown
    /// → shown with racer marks → hidden, without a fade, in map mode only; the debug elements
    /// switch after `BONZAI` only.
    pub fn toggle(&mut self, ids: &[usize]) {
        for element in self.elements.iter_mut().filter(|e| ids.contains(&e.id)) {
            let debug = matches!(
                element.class,
                ElementClass::Version | ElementClass::FrameTimeText | ElementClass::FrameTimeGraph
            );
            if (debug && self.debug == DebugKeys::Off)
                || (element.class == ElementClass::Map && self.map_mode == MapMode::Off)
            {
                continue;
            }
            if element.class == ElementClass::Chronos {
                self.panel_shown = !self.panel_shown;
            } else if element.class == ElementClass::Version {
                self.version_left = VERSION_TIME;
            } else if element.class == ElementClass::FrameTimeText {
                self.frame_text = self.frame_text.next();
            } else if element.class == ElementClass::FrameTimeGraph {
                self.frame_graph = !self.frame_graph;
            } else if element.class == ElementClass::Map {
                let Some(map) = &mut self.map else { continue };
                if !element.visible {
                    element.visible = true;
                } else if !map.markers {
                    map.markers = true;
                } else {
                    element.visible = false;
                    map.markers = false;
                }
            } else if element.visible && !matches!(element.fade, Some(Fade::Out(_))) {
                // It stays until it has faded.
                element.fade = Some(Fade::Out(Fixed::ZERO));
            } else {
                element.visible = true;
                element.fade = Some(Fade::In(Fixed::ZERO));
            }
        }
    }

    /// Starts the lap counter's message at race time `now`.
    pub fn show_lap_message(&mut self, message: LapMessage, now: Fixed) {
        let text = match message {
            // Its last digit, raised by the lap: one digit only.
            LapMessage::Lap(lap) => {
                let mut text = latin1(&self.texts.lap_message);
                text.extend([b' ', b'0'.wrapping_add(lap)]);
                text
            }
            LapMessage::LastLap => latin1(&self.texts.last_lap),
        };
        self.lap_message = Some(TimedMessage::new(text, now, message::LAP));
    }

    /// A lap took the track's lap record: its holder blinks in place of the time for 3 s.
    pub fn show_lap_record(&mut self, holder: &str, now: Fixed) {
        let text = latin1(holder);
        self.lap_record_holder = Some(TimedMessage::new(text, now, message::LAP_RECORD));
    }

    /// Starts the race-over message at race time `now`.
    pub fn show_race_over(&mut self, now: Fixed) {
        let text = latin1(&self.texts.race_over);
        self.race_over = Some(TimedMessage::new(text, now, message::RACE_OVER));
    }

    /// Starts a network race's notice at race time `now`, its text made: who left the race, who
    /// arrived.
    pub fn show_notice(&mut self, text: &str, now: Fixed) {
        self.notice = Some(TimedMessage::new(latin1(text), now, message::NOTICE));
    }

    /// The draws of a frame, `dt` after the last: the messages flicker with the frames.
    pub fn frame(&mut self, state: &HudState, dt: Fixed) -> HudFrame {
        self.panel = match (state.race.run, state.race.players) {
            (Run::Race, _) => self.race_panel,
            (Run::TimeAttack, Players::TakingTurns) => self.turns_panel,
            (Run::TimeAttack | Run::FreePractice, _) => self.attack_panel,
        };
        let mut out = Vec::new();
        let mut lines = Vec::new();
        let map_shown = self.map.is_some()
            && self
                .elements
                .iter()
                .any(|e| e.class == ElementClass::Map && e.visible);
        if let Some(countdown) = state.countdown {
            self.countdown(countdown, &mut out);
        }
        let height = self.seat.layout_height();
        let mut lap_message = self.lap_message.take();
        let elements_from = out.len();
        for element in self.elements.iter().filter(|e| e.visible) {
            let from = out.len();
            match (&mut lap_message, element.class) {
                (Some(message), ElementClass::LapCounter) => {
                    match message.tick(state.race.clock, dt) {
                        Tick::Over => lap_message = None,
                        Tick::Hidden => {}
                        Tick::Shown => {
                            let (font, size) = self.panel_fonts[0];
                            let text = message.text.clone();
                            out.push(draw(font, element.x, element.y, text, size));
                        }
                    }
                }
                (_, ElementClass::Map) => {
                    if let (Some(map), Some(font)) = (&mut self.map, element.font) {
                        let player = MapPlayer {
                            position: state.race.position,
                            lap_distance: state.race.lap_distance,
                            lap: state.race.lap,
                            rank: state.race.rank,
                        };
                        let (drawn, marks) = map.draw(&player, &state.race.others, dt);
                        lines.extend(drawn);
                        for (x, y, rank) in marks {
                            out.push(draw(font, x, y, vec![rank], element.size));
                        }
                    }
                }
                // The map takes the rev counter's place.
                (_, ElementClass::Revs) if map_shown => {}
                (_, ElementClass::Decor) if map_shown && element.id == REV_DIAL => {}
                _ => self.element(element, state, &mut out),
            }
            // An element keeps together, on the side and in the half of its place: the
            // damage marks above the middle stay with their outline below it.
            let opacity = element.fade.map_or(OPAQUE, Fade::opacity);
            for draw in &mut out[from..] {
                draw.anchor = Anchor::of(element.x);
                draw.edge = Edge::of(element.y, height);
                draw.opacity = opacity;
            }
        }
        let elements = elements_from..out.len();
        self.lap_message = lap_message;
        self.debug(dt, &mut out, &mut lines);
        for element in self.elements.iter_mut().filter(|e| e.visible) {
            fade(element, dt);
        }
        // "GO!" ends the countdown: its frame has the panel.
        if !matches!(state.countdown, Some(Countdown::Number(_))) {
            self.race_over_message(state.race.clock, dt, &mut out);
            self.notice_message(state.race.clock, dt, &mut out);
            if self.panel_shown {
                self.time_panel(state, dt, &mut out);
            }
        }
        if state.race.wrong_way {
            let (font, size) = self.panel_fonts[1];
            let (x, y) = self.panel.wrong_way;
            out.push(middle_draw(font, x, y, WRONG_WAY.to_vec(), size));
        }
        // The rest by their own place, the middle's messages kept there.
        for (k, draw) in out.iter_mut().enumerate() {
            if !elements.contains(&k) && draw.edge != Edge::Middle {
                draw.edge = Edge::of(draw.y, height);
            }
        }
        HudFrame { texts: out, lines }
    }

    fn element(&self, e: &Element, state: &HudState, out: &mut Vec<TextDraw>) {
        let text = |text: Vec<u8>| e.font.map(|font| draw(font, e.x, e.y, text, e.size));
        let (car, race) = (&state.car, &state.race);
        match e.class {
            ElementClass::Decor => out.extend(text(e.glyphs.clone())),
            ElementClass::Gear => {
                let gear = if car.gear == REVERSE {
                    b'R'
                } else {
                    b'0' + car.gear
                };
                out.extend(text(vec![gear]));
            }
            ElementClass::Revs => self.revs(e, car.rpm, car.max_rpm, out),
            ElementClass::Speed => out.extend(text(self.speed(car.speed))),
            ElementClass::Radar => self.radar(e, race, out),
            ElementClass::Damage => self.damage(e, race, out),
            ElementClass::Ranking => self.ranking(e, race, out),
            // Without driving lines there are no ranks.
            ElementClass::Position if race.driving_lines == DrivingLines::Absent => {}
            ElementClass::Position => {
                let shown = format!("{}/{}", race.rank, race.ranking.len());
                out.extend(text(shown.into_bytes()));
            }
            ElementClass::LapCounter => {
                if race.lap > race.laps {
                    out.extend(text(latin1(&self.texts.completed)));
                } else if race.lap >= 1 {
                    let shown = format!("{}{}/{}", self.texts.lap_prefix, race.lap, race.laps);
                    out.extend(text(latin1(&shown)));
                }
            }
            // Not shipped, debug, or not in yet: the track map.
            _ => {}
        }
    }

    /// Lit segments in groups, each group its own font and place, the last first.
    fn revs(&self, e: &Element, rpm: Fixed, max_rpm: Fixed, out: &mut Vec<TextDraw>) {
        let counts = e.parameters.numbers(tag::NUMBERS);
        let [groups, per_group] = [0, 1].map(|k| counts.get(k).copied().unwrap_or(0).max(0));
        let segments = groups * per_group;
        if segments == 0 {
            return;
        }
        let step = (i64::from(max_rpm.raw()) << 16) / (i64::from(segments) << 16);
        let lit = if step == 0 {
            0
        } else {
            (((i64::from(rpm.raw()) << 16) / step) as i32 >> 16).clamp(0, segments)
        };

        let fonts = e.parameters.fonts(tag::FONTS, &self.fonts);
        let characters = e.parameters.words(tag::STRINGS);
        let sizes = e.parameters.sizes(tag::SIZES);
        let offsets = e.parameters.points(tag::OFFSETS);
        for group in (0..groups).rev() {
            let k = group as usize;
            let (Some(&font), Some(c), Some(&(dx, dy))) =
                (fonts.get(k), characters.get(k), offsets.get(k))
            else {
                continue;
            };
            let count = (lit - group * per_group).clamp(0, per_group) as usize;
            let character = latin1(c).first().copied().unwrap_or(b' ');
            let size = sizes.get(k).copied().unwrap_or(TextSize::Full);
            out.push(draw(font, e.x + dx, e.y + dy, vec![character; count], size));
        }
    }

    /// `|speed| · factor`, cut to whole units.
    fn speed(&self, speed: Fixed) -> Vec<u8> {
        let factor = match self.unit {
            SpeedUnit::Mph => MPH,
            SpeedUnit::Kmh => KMH,
        };
        let shown = (((i64::from(speed.raw()) * factor) >> 16) as i32).wrapping_abs() >> 16;
        let padded = format!("{SPEED_PADDING}{shown}");
        let digits = padded.len() - SPEED_PADDING.len();
        padded.as_bytes()[digits - 1..].to_vec()
    }

    /// The other cars as arrows around the own car, which sits at the radar's centre: their offset
    /// turned into the own car's frame and scaled, their heading against the own car's as one of
    /// eight glyphs, those outside the clip rectangle left out.
    fn radar(&self, e: &Element, race: &crate::state::RaceState, out: &mut Vec<TextDraw>) {
        let Some(own) = own(race) else { return };
        let fonts = e.parameters.fonts(tag::FONTS, &self.fonts);
        let strings = e.parameters.words(tag::STRINGS);
        let sizes = e.parameters.sizes(tag::SIZES);
        let clip = e.parameters.numbers(tag::CLIP);
        let centre = e.parameters.points(tag::CENTRE);
        let scale = Fixed::from_raw(
            e.parameters
                .numbers(tag::NUMBERS)
                .get(1)
                .copied()
                .unwrap_or(0),
        );
        let (Some(&(cx, cy)), [left, top, right, bottom, ..]) = (centre.first(), clip.as_slice())
        else {
            return;
        };
        let (left, top, right, bottom) = (e.x + left, e.y + top, e.x + right, e.y + bottom);
        let style = |number: u8| {
            let k = usize::from(number.max(1) - 1) % fonts.len().max(1);
            let glyphs = latin1(strings.get(k)?);
            Some((
                *fonts.get(k)?,
                glyphs,
                sizes.get(k).copied().unwrap_or(TextSize::Full),
            ))
        };
        let Some((font, glyphs, size)) = style(own.number) else {
            return;
        };
        let own_glyph = glyphs.first().copied().unwrap_or(b' ');

        let flat = |v: FixedVec3| {
            let mut v = FixedVec3::new(v.x, v.y, Fixed::ZERO);
            let _ = v.normalize_len();
            v
        };
        let x_axis = flat(race.heading);
        let (own_w, own_h) = self.fonts.get(font).measure(&[own_glyph], size);
        let (x0, y0) = (left + cx + (own_w >> 1), top + cy - (own_h >> 1));
        for other in &race.others {
            let Some((font, glyphs, size)) = style(other.number) else {
                continue;
            };
            let d = other.position - race.position;
            let local = FixedVec3::new(
                x_axis.x * d.x + x_axis.y * d.y,
                -x_axis.y * d.x + x_axis.x * d.y,
                Fixed::ZERO,
            )
            .scale(scale);
            let theirs = flat(other.heading);
            let cos = x_axis.dot(theirs);
            let sin = x_axis.dot(FixedVec3::new(-theirs.y, theirs.x, Fixed::ZERO));
            let mut arrow = RADAR_COSINES.iter().filter(|&&c| cos.raw() <= c).count();
            if sin < Fixed::ZERO {
                arrow = RADAR_ARROWS - arrow;
            }
            let glyph = glyphs.get(arrow).copied().unwrap_or(b' ');
            let (width, height) = self.fonts.get(font).measure(&[glyph], size);
            let (half_w, half_h) = (width >> 1, height >> 1);
            let across = x0 - local.y.to_int();
            let down = y0 - local.x.to_int();
            if across - half_w < left
                || across + half_w > right
                || down - half_h < bottom
                || down + half_h > top
            {
                continue;
            }
            out.push(draw(
                font,
                across - half_w,
                down + half_h,
                vec![glyph],
                size,
            ));
        }
        out.push(draw(font, left + cx, top + cy, vec![own_glyph], size));
    }

    /// The car's outline; damage marks come with the damage model.
    fn damage(&self, e: &Element, race: &crate::state::RaceState, out: &mut Vec<TextDraw>) {
        let Some(own) = own(race) else { return };
        self.damage_marks(e, &race.damage, out);
        let fonts = e.parameters.fonts(tag::OUTLINE_FONTS, &self.fonts);
        let characters = e.parameters.words(tag::OUTLINE_GLYPHS);
        let sizes = e.parameters.sizes(tag::OUTLINE_SIZES);
        let k = racer_font(own, fonts.len());
        let (Some(&font), Some(c)) = (fonts.get(k), characters.get(k)) else {
            return;
        };
        let size = sizes.get(k).copied().unwrap_or(TextSize::Full);
        out.push(draw(font, e.x, e.y, latin1(c), size));
    }

    /// The marks: each zone's glyph at its place (`/cd`), the glyph by the zone's group and its
    /// level (`/sd`), level 1 in the first font (`/pd`), the rest in the second.
    fn damage_marks(&self, e: &Element, marks: &[DamageMark], out: &mut Vec<TextDraw>) {
        let fonts = e.parameters.fonts(tag::MARK_FONTS, &self.fonts);
        let sizes = e.parameters.sizes(tag::MARK_SIZES);
        for mark in marks {
            let Some((glyph, (dx, dy))) = mark_look(e, *mark) else {
                continue;
            };
            let k = usize::from(mark.level != LIGHT_DAMAGE);
            let (Some(&font), size) = (fonts.get(k), sizes.get(k).copied()) else {
                continue;
            };
            let size = size.unwrap_or(TextSize::Full);
            out.push(draw(font, e.x + dx, e.y + dy, vec![glyph], size));
        }
    }

    /// Rows of rank, marker and name. The player's row shows lap and sector, or the total once
    /// finished. *Row spacing and other racers' gaps: not verified, as the game has no other racers
    /// yet.*
    fn ranking(&self, e: &Element, race: &crate::state::RaceState, out: &mut Vec<TextDraw>) {
        let Some(font) = e.font else { return };
        let limits = e.parameters.numbers(tag::NUMBERS);
        let markers = e.parameters.fonts(tag::FONTS, &self.fonts);
        let marks = e.parameters.words(tag::STRINGS);
        let offsets = e.parameters.points(tag::OFFSETS);
        let [
            Some(&row),
            Some(&left_marker),
            Some(&paren),
            Some(&gap),
            Some(&name),
            Some(&right_marker),
        ] = [0, 1, 2, 3, 4, 5].map(|k| offsets.get(k))
        else {
            return;
        };
        let rows = limits
            .first()
            .map_or(0, |&n| n.max(0) as usize)
            .min(MOST_RANKING_ROWS)
            .min(race.ranking.len());
        let own_rank = usize::from(race.rank.max(1));
        let first = own_rank.saturating_sub(rows).min(race.ranking.len() - rows);
        let (_, height) = self.fonts.get(font).measure(SAMPLE, e.size);
        let step = height + row.1;

        let mut gaps = self.gaps.borrow_mut();
        gaps.leader_moved(&race.ranking, first + 1, first + 1 + rows, &self.texts);
        let mut shown = Shown::default();
        for (k, racer) in race.ranking.iter().enumerate().skip(first).take(rows) {
            let y = e.y + step * (k - first) as i32;
            let f = racer_font(racer, markers.len());
            let marker = markers.get(f).copied();
            let mark_char = marks.get(f).map(|m| latin1(m)).unwrap_or_default();
            let mut put = |font: FontId, (dx, dy): (i32, i32), text: Vec<u8>| {
                out.push(draw(font, e.x + dx, y + dy, text, e.size));
            };
            // Only the own row has the marker on the left.
            if k + 1 == own_rank
                && let Some(marker) = marker
            {
                put(marker, left_marker, mark_char.clone());
            }
            put(font, (0, 0), (k + 1).to_string().into_bytes());
            put(font, paren, b")".to_vec());
            let row = if k == first { Row::First } else { Row::Later };
            let mut text = gaps.row(racer, k + 1, row, &mut shown, &self.texts);
            text.truncate(GAP_SHOWN);
            put(font, gap, text);
            if let Some(marker) = marker {
                put(marker, right_marker, mark_char);
            }
            put(font, name, latin1(&racer.name));
        }
    }

    /// The number, or "GO!", at a fixed place left of the centre.
    fn countdown(&self, countdown: Countdown, out: &mut Vec<TextDraw>) {
        let (font, size) = self.panel_fonts[1];
        let text = match countdown {
            Countdown::Number(n) => format!(" {n} ").into_bytes(),
            Countdown::Go => GO.to_vec(),
        };
        let (x, y) = self.panel.countdown;
        out.push(middle_draw(font, x, y, text, size));
    }
}

fn draw(font: FontId, x: i32, y: i32, text: Vec<u8>, size: TextSize) -> TextDraw {
    TextDraw {
        font,
        x,
        y,
        text,
        size,
        anchor: Anchor::of(x),
        edge: Edge::Top,
        opacity: OPAQUE,
    }
}

/// A draw that keeps to the middle.
fn centred_draw(font: FontId, x: i32, y: i32, text: Vec<u8>, size: TextSize) -> TextDraw {
    TextDraw {
        anchor: Anchor::Centre,
        ..draw(font, x, y, text, size)
    }
}

/// A draw in the screen's middle.
fn middle_draw(font: FontId, x: i32, y: i32, text: Vec<u8>, size: TextSize) -> TextDraw {
    TextDraw {
        edge: Edge::Middle,
        ..centred_draw(font, x, y, text, size)
    }
}

/// A drawn element's fade moves on by the frame's time.
fn fade(element: &mut Element, dt: Fixed) {
    let next = match element.fade {
        Some(Fade::In(t)) => Fade::In(t + dt),
        Some(Fade::Out(t)) => Fade::Out(t + dt),
        None => return,
    };
    element.fade = match next {
        Fade::In(t) | Fade::Out(t) if t <= FADE_TIME - Fixed::from_raw(1) => Some(next),
        Fade::Out(_) => {
            element.visible = false;
            None
        }
        Fade::In(_) => None,
    };
}

fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
        .collect()
}

/// The player in the ranking.
fn own(race: &crate::state::RaceState) -> Option<&Racer> {
    race.ranking.get(usize::from(race.rank.max(1)) - 1)
}

/// A racer's colour: `(number − 1) mod fonts` (`0x47A1xx`); team-mates share one.
fn racer_font(racer: &Racer, fonts: usize) -> usize {
    usize::from(racer.number.max(1) - 1) % fonts.max(1)
}

/// A mark's glyph, by the zone's group and its level, and its place.
fn mark_look(e: &Element, mark: DamageMark) -> Option<(u8, (i32, i32))> {
    let places = e.parameters.points(tag::MARK_PLACES);
    let glyphs = e.parameters.quoted(tag::MARK_GLYPHS);
    let place = *places.get(mark.zone.trailing_zeros() as usize)?;
    let column = if mark.zone < SIDE_ZONES {
        REAR_COLUMN
    } else if mark.zone < FRONT_ZONES {
        SIDE_COLUMN
    } else {
        FRONT_COLUMN
    };
    let glyph = *glyphs.first()?.get(column + usize::from(mark.level))?;
    Some((glyph, place))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1/60 s.
    const FRAME: Fixed = Fixed::from_raw(0x444);

    fn element() -> Element {
        Element {
            id: 1,
            class: ElementClass::Decor,
            font: None,
            size: TextSize::Full,
            x: 0,
            y: 0,
            glyphs: Vec::new(),
            parameters: Parameters::default(),
            visible: true,
            keys: Vec::new(),
            fade: None,
        }
    }

    #[test]
    fn a_fade_goes_from_clear_to_solid_and_back() {
        assert_eq!(Fade::In(Fixed::ZERO).opacity(), 0);
        assert_eq!(Fade::In(Fixed::from_raw(0x8000)).opacity(), 127);
        assert_eq!(Fade::Out(Fixed::ZERO).opacity(), OPAQUE);
    }

    #[test]
    fn a_hidden_element_goes_after_a_second_of_fading() {
        let mut e = element();
        e.fade = Some(Fade::Out(Fixed::ZERO));
        let mut frames = 0;
        while e.visible {
            fade(&mut e, FRAME);
            frames += 1;
        }
        // 60 frames of 0x444 reach 0xFFF0, the 61st passes 0xFFFF.
        assert_eq!(frames, 61);
        assert_eq!(e.fade, None);
    }
}
