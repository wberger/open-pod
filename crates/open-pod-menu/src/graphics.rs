// SPDX-License-Identifier: GPL-3.0-or-later
//! The graphics options: the port's own screen behind Options' graphics button, which the original
//! leaves disabled. Built in code on the pause menu's screen (a bare rust plate), with menu 10's −
//! / + buttons and menu 13's BACK and OK. The rows' words are half size, leaving room for the
//! style's preview.
//!
//! ```text
//!  Graphics (70)
//!  Mode        [−] Windowed   [+]  ┌──────────┐
//!  Resolution  [−] 1280 x 800 [+]  │ preview  │
//!  …           (8 rows)            └──────────┘
//!           (Restart to apply)      [BACK] [OK]
//!  BACK, Escape: changes dropped    OK: kept in the settings, which the game applies and saves
//! ```

use open_pod_formats::menu::{
    Align, Frame, Label, Links, Menu, MenuOption, OptionKind, SCREEN_WIDTH,
};

use crate::front_end::FrontEnd;
use crate::function::Function;
use crate::graphics_settings::{
    Antialiasing, AssetGroups, CarView, FrameRate, GraphicsSettings, Resolution, Style, VSync,
    WindowMode, resolutions,
};

use crate::graphics_texts::{self, Words};
use crate::menu_id::MenuId;
use open_pod_hud::{FontId, TextSize};

use crate::handlers::Flow;

use crate::{MenuFrame, Part, Split, SpriteDraw, SpriteMirror, TextDraw, UNTINTED};
use open_pod_formats::menu::OptionState;

/// The menu whose screen file it draws from: the pause menu's.
const SCREEN: i32 = MenuId::Pause.id();

/// Options' graphics button.
const OPTIONS_GRAPHICS: usize = 26;

/// The functions run here.
pub(crate) const FUNCTIONS: [Function; 5] = [
    Function::InitGraphics,
    Function::GraphicsLess,
    Function::GraphicsMore,
    Function::GraphicsOk,
    Function::GraphicsBack,
];

/// Images borrowed from other screens, as (menu, its image, the sprite id here).
pub const BORROWED_IMAGES: [(i32, i32, i32); 10] = [
    (
        MenuId::Options.id(),
        OPTIONS_SCREEN,
        BORROWED + OPTIONS_SCREEN,
    ),
    (MenuId::Options.id(), LESS[0], BORROWED + LESS[0]),
    (MenuId::Options.id(), LESS[1], BORROWED + LESS[1]),
    (MenuId::Options.id(), MORE[0], BORROWED + MORE[0]),
    (MenuId::Options.id(), MORE[1], BORROWED + MORE[1]),
    (CONTROLS, BACK[0], BORROWED + CONTROLS_BASE + BACK[0]),
    (CONTROLS, BACK[1], BORROWED + CONTROLS_BASE + BACK[1]),
    (CONTROLS, OK[0], BORROWED + CONTROLS_BASE + OK[0]),
    (CONTROLS, OK[1], BORROWED + CONTROLS_BASE + OK[1]),
    (SCREEN, SCREEN_PLATE, PLATE),
];
/// The pause menu's background (its id in the file): the bare plate.
const SCREEN_PLATE: i32 = 0;
/// The bare plate, for screens drawn on it whose own images are loaded (the connection
/// screen's).
pub(crate) const PLATE: i32 = BORROWED + SCREEN_BASE + SCREEN_PLATE;
/// Menu 10's screen, borrowed.
pub(crate) const OPTIONS_IMAGE: i32 = BORROWED + OPTIONS_SCREEN;
/// Menu 13's BACK and OK, borrowed: shown, pressed.
pub(crate) const BORROWED_BACK: [i32; 2] = [
    BORROWED + CONTROLS_BASE + BACK[0],
    BORROWED + CONTROLS_BASE + BACK[1],
];
pub(crate) const BORROWED_OK: [i32; 2] = [
    BORROWED + CONTROLS_BASE + OK[0],
    BORROWED + CONTROLS_BASE + OK[1],
];
/// Clear of every screen's, preview's and the controls screen's borrowed ids.
const BORROWED: i32 = 4352;
const CONTROLS_BASE: i32 = 256;
const SCREEN_BASE: i32 = 512;
const CONTROLS: i32 = MenuId::Controls.id();
/// Menu 10's − and + (opponents), menu 13's BACK and OK: shown, pressed.
const LESS: [i32; 2] = [56, 57];
const MORE: [i32; 2] = [58, 59];
const BACK: [i32; 2] = [82, 49];
const OK: [i32; 2] = [83, 50];

/// Menu 10's screen: its part makes the value field.
const OPTIONS_SCREEN: i32 = 22;

/// An image cut in three: its ends kept, a clean strip of its middle stretched between them.
pub(crate) struct Slices {
    pub(crate) part: Part,
    /// The ends' width.
    pub(crate) end: i32,
    /// Where the strip starts, from the part's left.
    pub(crate) strip: i32,
}

/// The number of opponents' black field, from menu 10's screen.
const FIELD: Slices = Slices {
    part: Part {
        x: 102,
        y: 340,
        width: 100,
        height: 45,
    },
    end: 12,
    strip: 40,
};
/// The stretched strip's width.
const STRIP: i32 = 8;

/// `slices` of image `id` filling `frame`, its height scaled to the frame's.
pub(crate) fn sliced(id: i32, slices: &Slices, frame: &Frame) -> [SpriteDraw; 3] {
    let Slices { part, end, strip } = *slices;
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let end_width = end * height / part.height;
    let piece = |x: i32, from: i32, source_width: i32, drawn: i32| SpriteDraw {
        id,
        x,
        y: frame.top,
        mirror: SpriteMirror::None,
        part: Some(Part {
            x: part.x + from,
            width: source_width,
            ..part
        }),
        size: Some((drawn, height)),
    };
    [
        piece(frame.left, 0, end, end_width),
        piece(frame.left + end_width, strip, STRIP, width - 2 * end_width),
        piece(frame.right - end_width, part.width - end, end, end_width),
    ]
}

/// `part` of image `id` filling `frame`: its corners kept, its edges and middle stretched.
///
/// ```text
///  ┌c┬───────┬c┐
///  ├─┼───────┼─┤   c: `corner` pixels, as drawn
///  └─┴───────┴─┘
/// ```
pub(crate) fn framed(id: i32, part: Part, corner: i32, frame: &Frame) -> [SpriteDraw; 9] {
    // Each axis's three pieces: (source start, source length, drawn start, drawn length).
    let thirds = |source: i32, drawn_start: i32, drawn_end: i32| {
        let drawn = drawn_end - drawn_start;
        [
            (0, corner, drawn_start, corner),
            (
                corner,
                source - 2 * corner,
                drawn_start + corner,
                drawn - 2 * corner,
            ),
            (source - corner, corner, drawn_end - corner, corner),
        ]
    };
    let columns = thirds(part.width, frame.left, frame.right);
    let rows = thirds(part.height, frame.top, frame.bottom);
    std::array::from_fn(|k| {
        let (sx, sw, x, w) = columns[k % 3];
        let (sy, sh, y, h) = rows[k / 3];
        SpriteDraw {
            id,
            x,
            y,
            mirror: SpriteMirror::None,
            part: Some(Part {
                x: part.x + sx,
                y: part.y + sy,
                width: sw,
                height: sh,
            }),
            size: Some((w, h)),
        }
    })
}

/// The menu font of the rows' and values' words, at half size.
const TEXT_FONT: u8 = 2;
const HALF: u8 = 1;
/// The style's captions: the rows' font, at half size, centred on lines this far off the
/// preview.
const CAPTION_FONT: FontId = FontId(TEXT_FONT as usize);
const CAPTION_GAP: i32 = 14;
/// The headings' font and band: the track menu's title's (font 0, 40–80).
const HEADING_FONT: FontId = FontId(0);
const HEADING_BAND: (i32, i32) = (40, 80);
/// The headings' inset: ¾ of the buttons'.
const HEADING_LEFT: i32 = OK_INSET * 3 / 4;

/// A row's places: the label, −, the value's plate, +; its height. Font 2 at half size is 7
/// pixels a character: the longest label (13) and value (12) fit.
const ROW_HEIGHT: i32 = 34;
const LABEL_X: [i32; 2] = [20, 120];
const LESS_X: [i32; 2] = [122, 177];
const VALUE_X: [i32; 2] = [181, 301];
const MORE_X: [i32; 2] = [305, 360];
/// The rows, from here, this far apart: the last ends above BACK and OK.
const ROWS_TOP: i32 = 90;
const ROW_STEP: i32 = 40;
/// The style's preview, right of the rows, 4:3.
pub(crate) const PREVIEW: Frame = Frame {
    top: 149,
    bottom: 329,
    left: 376,
    right: 616,
};
/// BACK and OK, where the controls screen has them.
pub(crate) const BACK_FRAME: Frame = Frame {
    top: 407,
    bottom: 453,
    left: 328,
    right: 424,
};
pub(crate) const OK_FRAME: Frame = Frame {
    top: 406,
    bottom: 452,
    left: 442,
    right: 538,
};
/// The line BACK's letters stand on, in its image (menu 13's).
const BACK_BASELINE: i32 = 438;
/// Font 2's descent at full size: the line its glyphs stand on lies this far below its
/// letters' baseline.
const DESCENT: i32 = 5;
/// A setting waiting for a restart: its label and value, and the hint, in green.
const PENDING_TINT: [u8; 3] = [90, 255, 90];

/// OK's right inset, the multi player buttons' left.
pub(crate) const OK_INSET: i32 = SCREEN_WIDTH - OK_FRAME.right;

/// A 3-D view the game draws into a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelView {
    /// Where, in the 640×480 menu.
    pub frame: Frame,
    /// What.
    pub kind: ModelKind,
}

/// What a [`ModelView`] shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelKind {
    /// A track in a style: the look screen's preview.
    StylePreview(Style),
    /// A car, by file stem, turning: the car choice with models; chromed after `DURAL`.
    Car(String, crate::CarFinish),
}

/// A setting of the screens, in the screen's order: its index is its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Mode,
    Resolution,
    Antialiasing,
    VSync,
    FrameRate,
    Style,
    Split,
    Cars,
}

const ROWS: [Row; 8] = [
    Row::Mode,
    Row::Resolution,
    Row::Antialiasing,
    Row::VSync,
    Row::FrameRate,
    Row::Style,
    Row::Split,
    Row::Cars,
];

impl Row {
    /// The row's place on the screen, and its word's in [`Words::rows`].
    const fn index(self) -> usize {
        self as usize
    }
}

/// A row's options: label, −, value, +.
const PER_ROW: usize = 4;
const LESS_OPTION: usize = 1;
const VALUE_OPTION: usize = 2;
const MORE_OPTION: usize = 3;

/// A step through a row's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Back,
    On,
}

/// The screens' state: the settings being changed and what the game found.
#[derive(Clone, Debug)]
pub(crate) struct GraphicsScreen {
    editing: GraphicsSettings,
    split: Split,
    /// The monitor's size, which bounds the resolutions.
    monitor: Resolution,
    /// The asset groups, which decide the styles.
    assets: AssetGroups,
    /// The window's, chosen when it opened: another waits for a restart.
    window_antialiasing: Antialiasing,
}

/// A common monitor, until the game tells.
const DEFAULT_MONITOR: Resolution = Resolution::new(1920, 1080);

impl Default for GraphicsScreen {
    fn default() -> Self {
        Self {
            editing: GraphicsSettings::default(),
            split: Split::default(),
            monitor: DEFAULT_MONITOR,
            assets: AssetGroups::default(),
            window_antialiasing: Antialiasing::default(),
        }
    }
}

/// The next value of `list` from `current`, wrapping; the first if `current` is not in it.
fn stepped<T: Copy + PartialEq>(list: &[T], current: T, step: Step) -> T {
    let Some(at) = list.iter().position(|&value| value == current) else {
        return list[0];
    };
    let next = match step {
        Step::On => (at + 1) % list.len(),
        Step::Back => (at + list.len() - 1) % list.len(),
    };
    list[next]
}

fn label(text: &str, align: Align) -> Label {
    Label {
        text: text.to_owned(),
        align,
        size: HALF,
        font: TEXT_FONT,
    }
}

fn frame((left, right): (i32, i32), top: i32, height: i32) -> Frame {
    Frame {
        top,
        bottom: top + height,
        left,
        right,
    }
}

/// A row's options at `base`: its label, −, value and +. The arrows link up and down to the
/// options above and below − and +, and to each other.
fn row_options(
    base: usize,
    top: i32,
    (up, down): ([usize; 2], [usize; 2]),
    sound: i32,
) -> [MenuOption; 4] {
    let link = |option: usize| option as i16;
    let option =
        |x: [i32; 2], kind: OptionKind, align: Align, activate: u16, links: Links| MenuOption {
            frame: frame((x[0], x[1]), top, ROW_HEIGHT),
            label: label("", align),
            activate_sound: sound,
            links,
            activate,
            repeats: false,
            state: OptionState::Shown,
            kind,
        };
    let still = Links {
        up: -1,
        down: -1,
        left: -1,
        right: -1,
    };
    let arrow = |other: usize, (above, below): (usize, usize)| Links {
        up: link(above),
        down: link(below),
        left: link(base + other),
        right: link(base + other),
    };
    let images = |[shown, pressed]: [i32; 2]| OptionKind::Image {
        images: [BORROWED + shown, BORROWED + shown, BORROWED + pressed],
    };
    [
        option(LABEL_X, OptionKind::Text, Align::Left, 0, still),
        option(
            LESS_X,
            images(LESS),
            Align::Left,
            Function::GraphicsLess.id(),
            arrow(MORE_OPTION, (up[0], down[0])),
        ),
        option(VALUE_X, OptionKind::Text, Align::Centre, 0, still),
        option(
            MORE_X,
            images(MORE),
            Align::Left,
            Function::GraphicsMore.id(),
            arrow(LESS_OPTION, (up[1], down[1])),
        ),
    ]
}

/// The screen's options: per row its label, −, value and +, then BACK and OK. The arrows link
/// the − and + of the rows, the last row's down to BACK and OK and theirs up again.
fn rows_menu(background: i32, sound: i32) -> Menu {
    let count = ROWS.len();
    let back = count * PER_ROW;
    let ok = back + 1;
    let mut options = Vec::new();
    for k in 0..count {
        let base = k * PER_ROW;
        let top = ROWS_TOP + k as i32 * ROW_STEP;
        let arrows = |row: usize| [row + LESS_OPTION, row + MORE_OPTION];
        // The first row's arrows lead up to BACK and OK.
        let up = if k == 0 {
            [back, ok]
        } else {
            arrows(base - PER_ROW)
        };
        // The last row's arrows lead down to OK.
        let down = if k + 1 == count {
            [ok; 2]
        } else {
            arrows(base + PER_ROW)
        };
        options.extend(row_options(base, top, (up, down), sound));
    }
    let last = back - PER_ROW;
    for (frame, images, activate, (side, other)) in [
        (
            BACK_FRAME,
            BACK,
            Function::GraphicsBack.id(),
            (LESS_OPTION, ok),
        ),
        (OK_FRAME, OK, Function::GraphicsOk.id(), (MORE_OPTION, back)),
    ] {
        let image = |id: i32| BORROWED + CONTROLS_BASE + id;
        options.push(MenuOption {
            frame,
            label: label("", Align::Left),
            activate_sound: sound,
            links: Links {
                up: (last + side) as i16,
                down: side as i16,
                left: other as i16,
                right: other as i16,
            },
            activate,
            repeats: false,
            state: OptionState::Selectable,
            kind: OptionKind::Image {
                images: [image(images[0]), image(images[0]), image(images[1])],
            },
        });
    }
    Menu {
        name: String::new(),
        id: MenuId::Graphics.id() as i16,
        init: Some(Function::InitGraphics.id()),
        previous: MenuId::Options.id(),
        background,
        options,
    }
}

/// Options' graphics button opens the screen, which joins the others.
pub(crate) fn install(front_end: &mut FrontEnd) {
    let background = front_end.menu_mut(MenuId::Pause).background;
    let options = front_end.menu_mut(MenuId::Options);
    let sound = options.options[OPTIONS_GRAPHICS].activate_sound;
    if let OptionKind::SubMenuImage { menu, .. } = &mut options.options[OPTIONS_GRAPHICS].kind {
        *menu = MenuId::Graphics.id();
    }
    front_end.add_menu(rows_menu(background, sound));
}

/// The options' pulse (menu 10), fitted to the borrowed images: their − and + as there; BACK and
/// OK as menu 13 insets them.
const LESS_BORDER: [i32; 4] = [1, 3, 2, 5];
const MORE_BORDER: [i32; 4] = [0, 1, 3, 5];
pub(crate) const BACK_OK_BORDER: [i32; 4] = [7, 8, 15, 14];

/// The graphics screen option's focus border.
pub(crate) fn border(menu: MenuId, option: usize) -> Option<crate::focus::Border> {
    let insets = match menu {
        MenuId::Graphics if option >= ROWS.len() * PER_ROW => BACK_OK_BORDER,
        MenuId::Graphics if option % PER_ROW == LESS_OPTION => LESS_BORDER,
        MenuId::Graphics => MORE_BORDER,
        _ => return None,
    };
    Some(crate::focus::Border::new(
        crate::focus::Style::Pulse,
        insets,
    ))
}

/// The menu whose screen file a menu's images come from.
pub(crate) const fn screen(menu: MenuId) -> i32 {
    match menu {
        MenuId::Graphics => SCREEN,
        _ => menu.id(),
    }
}

impl FrontEnd {
    /// The monitor's size, which bounds the resolutions offered.
    #[must_use]
    pub fn with_monitor(mut self, monitor: Resolution) -> Self {
        self.graphics.monitor = monitor;
        self
    }

    /// The antialiasing the window opened with.
    #[must_use]
    pub fn with_window_antialiasing(mut self, antialiasing: Antialiasing) -> Self {
        self.graphics.window_antialiasing = antialiasing;
        self
    }

    /// The asset groups found: the style offered, and the setting fitted to them.
    #[must_use]
    pub fn with_assets(mut self, assets: AssetGroups) -> Self {
        self.graphics.assets = assets;
        self.settings.graphics.style = assets.fit(self.settings.graphics.style);
        self
    }

    pub(crate) fn run_graphics(&mut self, function: Function) -> Option<Flow> {
        match function {
            Function::InitGraphics => {
                // Each entry starts from the settings in use.
                self.graphics.editing = self.settings.graphics;
                self.graphics.split = self.settings.split;
                self.show_graphics();
            }
            Function::GraphicsLess | Function::GraphicsMore => {
                let step = if function == Function::GraphicsLess {
                    Step::Back
                } else {
                    Step::On
                };
                if let Some(&row) = ROWS.get(self.focus / PER_ROW) {
                    self.change(row, step);
                    self.show_graphics();
                }
            }
            Function::GraphicsOk => {
                self.settings.graphics = self.graphics.editing;
                self.settings.split = self.graphics.split;
                self.back();
            }
            Function::GraphicsBack => self.back(),
            _ => return None,
        }
        Some(Flow::Handled)
    }

    fn change(&mut self, row: Row, step: Step) {
        let screen = &mut self.graphics;
        let editing = &mut screen.editing;
        match row {
            Row::Mode => {
                let modes = [
                    WindowMode::Windowed,
                    WindowMode::Borderless,
                    WindowMode::Exclusive,
                ];
                editing.window = stepped(&modes, editing.window, step);
            }
            Row::Resolution => {
                let sizes = resolutions(screen.monitor);
                editing.resolution = stepped(&sizes, editing.resolution, step);
            }
            Row::Antialiasing => {
                editing.antialiasing = stepped(&Antialiasing::ALL, editing.antialiasing, step);
            }
            Row::VSync => editing.vsync = stepped(&[VSync::On, VSync::Off], editing.vsync, step),
            Row::FrameRate => {
                editing.frame_rate = stepped(&FrameRate::ALL, editing.frame_rate, step);
            }
            Row::Style => {
                editing.style = stepped(&screen.assets.styles(), editing.style, step);
            }
            Row::Split => {
                screen.split = stepped(&[Split::Horizontal, Split::Vertical], screen.split, step);
            }
            Row::Cars => {
                editing.cars = stepped(&[CarView::Portrait, CarView::Model], editing.cars, step);
            }
        }
    }

    /// A row's word and whether it can change.
    fn row_value(&self, row: Row, words: &Words) -> (String, Change) {
        let screen = &self.graphics;
        let editing = &screen.editing;
        match row {
            Row::Mode => (words.window(editing.window).to_owned(), Change::Free),
            // Borderless takes the monitor's size.
            Row::Resolution => match editing.window {
                WindowMode::Borderless => {
                    (graphics_texts::resolution(screen.monitor), Change::Fixed)
                }
                WindowMode::Windowed | WindowMode::Exclusive => {
                    (graphics_texts::resolution(editing.resolution), Change::Free)
                }
            },
            Row::Antialiasing => (
                words.antialiasing(editing.antialiasing).to_owned(),
                Change::Free,
            ),
            Row::VSync => (words.vsync(editing.vsync).to_owned(), Change::Free),
            Row::FrameRate => (
                graphics_texts::frame_rate(editing.frame_rate, words),
                Change::Free,
            ),
            Row::Style => {
                let change = if screen.assets.styles().len() > 1 {
                    Change::Free
                } else {
                    Change::Fixed
                };
                (words.style(editing.style).to_owned(), change)
            }
            Row::Split => (words.split(screen.split).to_owned(), Change::Free),
            Row::Cars => (words.cars(editing.cars).to_owned(), Change::Free),
        }
    }

    /// The rows' words and arrows as the settings being changed stand.
    fn show_graphics(&mut self) {
        let words = graphics_texts::words(self.settings.language);
        for (k, &row) in ROWS.iter().enumerate() {
            let base = k * PER_ROW;
            let (value, change) = self.row_value(row, words);
            row_word(row, words).clone_into(&mut self.option_mut(base).label.text);
            self.option_mut(base + VALUE_OPTION).label.text = value;
            // A fixed row has no arrows: the links pass them.
            let arrows = match change {
                Change::Free => OptionState::Selectable,
                Change::Fixed => OptionState::Hidden,
            };
            self.set_state(base + LESS_OPTION, arrows);
            self.set_state(base + MORE_OPTION, arrows);
        }
    }

    /// The 3-D views the game draws over the frame: the style's preview, the car choice's
    /// model; none under the help.
    pub fn model_views(&self) -> Vec<ModelView> {
        if self.help == crate::help::Help::Shown {
            return Vec::new();
        }
        match self.menu_id() {
            MenuId::Graphics => vec![ModelView {
                frame: PREVIEW,
                kind: ModelKind::StylePreview(self.graphics.editing.style),
            }],
            MenuId::Cars if self.car_models() => vec![ModelView {
                frame: self.option(crate::handlers::cars::IMAGE).frame,
                kind: ModelKind::Car(
                    self.catalog.cars[self.car].file.clone(),
                    self.finish(self.car),
                ),
            }],
            _ => Vec::new(),
        }
    }

    /// The car choice shows models in place of the portraits.
    pub(crate) fn car_models(&self) -> bool {
        self.settings.graphics.cars == CarView::Model
    }

    /// The graphics screen's plates under its values; its title and the style's captions; a
    /// setting waiting for a restart in green.
    pub(crate) fn graphics_extras(&self, menu: MenuId, frame: &mut MenuFrame) {
        if menu != MenuId::Graphics {
            return;
        }
        frame.sprites.extend((0..ROWS.len()).flat_map(|k| {
            let value = self.option(k * PER_ROW + VALUE_OPTION).frame;
            sliced(BORROWED + OPTIONS_SCREEN, &FIELD, &value)
        }));
        let words = graphics_texts::words(self.settings.language);
        frame.texts.extend(self.heading(words.graphics));
        frame.texts.extend(self.style_captions(words));
        if self.restart_pending() {
            self.tint_row(Row::Antialiasing, &mut frame.texts);
            frame.texts.push(self.restart_hint(words));
        }
    }

    /// The antialiasing chosen differs from the window's, which keeps its own until a restart.
    fn restart_pending(&self) -> bool {
        let screen = &self.graphics;
        screen.editing.antialiasing != screen.window_antialiasing
    }

    /// The row's label and value, drawn in their options' frames, in [`PENDING_TINT`].
    fn tint_row(&self, row: Row, texts: &mut [TextDraw]) {
        let first = row.index() * PER_ROW;
        let frames = [first, first + VALUE_OPTION].map(|option| self.option(option).frame);
        let inside = |frame: &Frame, text: &TextDraw| {
            (frame.left..=frame.right).contains(&text.x)
                && (frame.top..=frame.bottom).contains(&text.y)
        };
        for text in texts {
            if frames.iter().any(|frame| inside(frame, text)) {
                text.tint = PENDING_TINT;
            }
        }
    }

    /// That the antialiasing waits for a restart: full size, on BACK's baseline, ending as far
    /// left of BACK as OK is right of it.
    fn restart_hint(&self, words: &Words) -> TextDraw {
        let text = words.restart;
        let size = TextSize::Full;
        let (width, _) = self.fonts.get(CAPTION_FONT).measure(text.as_bytes(), size);
        let gap = OK_FRAME.left - BACK_FRAME.right;
        TextDraw {
            font: CAPTION_FONT,
            size,
            x: BACK_FRAME.left - gap - width,
            y: BACK_BASELINE + DESCENT,
            text: text.to_owned(),
            tint: PENDING_TINT,
        }
    }

    /// The previewed style's captions: its look above the preview, its assets below.
    fn style_captions(&self, words: &Words) -> Vec<TextDraw> {
        let [above, below] = words.style_caption(self.graphics.editing.style);
        let lines = [
            (above, PREVIEW.top - CAPTION_GAP),
            (below, PREVIEW.bottom + CAPTION_GAP),
        ];
        let font = self.fonts.get(CAPTION_FONT);
        let centre = i32::midpoint(PREVIEW.left, PREVIEW.right);
        lines
            .into_iter()
            .map(|(text, y)| {
                let (width, _) = font.measure(text.as_bytes(), TextSize::Half);
                TextDraw {
                    font: CAPTION_FONT,
                    size: TextSize::Half,
                    x: centre - width / 2,
                    y,
                    text: text.to_owned(),
                    tint: UNTINTED,
                }
            })
            .collect()
    }

    /// A port screen's heading: the track menu's title's size, at ¾ of the buttons' inset,
    /// centred in its band; letter by letter, squeezed when it would pass OK's right edge
    /// (Varios Jugadores).
    pub(crate) fn heading(&self, heading: &str) -> Vec<TextDraw> {
        let font = HEADING_FONT;
        let size = TextSize::Full;
        let measure = |text: &[u8]| self.fonts.get(font).measure(text, size);
        let (_, height) = measure(heading.as_bytes());
        let (top, bottom) = HEADING_BAND;
        let widths: Vec<i32> = heading.bytes().map(|c| measure(&[c]).0).collect();
        squeezed(&widths, OK_FRAME.right - HEADING_LEFT)
            .into_iter()
            .zip(heading.chars())
            .map(|(at, letter)| TextDraw {
                font,
                size,
                x: HEADING_LEFT + at,
                y: top + (bottom - top - height) / 2 + height,
                text: letter.to_string(),
                tint: UNTINTED,
            })
            .collect()
    }
}

/// Whether a row's value can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Free,
    Fixed,
}

const fn row_word(row: Row, words: &Words) -> &'static str {
    words.rows[row.index()]
}

/// Each letter's place from the text's start: as the font sets them or, wider than `room`,
/// with the excess taken evenly from the gaps (the glyphs carry their spacing).
/// `[40, 40, 40]` in 100: `[0, 30, 60]`, the last ending at 100.
fn squeezed(widths: &[i32], room: i32) -> Vec<i32> {
    let width: i32 = widths.iter().sum();
    let excess = (width - room).max(0);
    let gaps = i32::try_from(widths.len().saturating_sub(1))
        .unwrap_or(i32::MAX)
        .max(1);
    let mut place = 0;
    (0..)
        .zip(widths)
        .map(|(k, w)| {
            let at = place - excess * k / gaps;
            place += w;
            at
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Assets;
    use crate::navigation::tests::{click, front_end};

    /// The rows: the look's after the display's.
    const ANTIALIASING: usize = Row::Antialiasing.index();
    const FRAME_RATE: usize = Row::FrameRate.index();
    const STYLE: usize = Row::Style.index();
    const SPLIT: usize = Row::Split.index();
    const CARS: usize = Row::Cars.index();
    const BACK_OPTION: usize = ROWS.len() * PER_ROW;
    const OK_OPTION: usize = BACK_OPTION + 1;

    /// Each row stands at its index.
    #[test]
    fn rows_stand_at_their_index() {
        for (k, row) in ROWS.iter().enumerate() {
            assert_eq!(row.index(), k, "{row:?}");
        }
    }

    /// Options' graphics button.
    fn open(fe: &mut FrontEnd) {
        fe.enter(MenuId::Options);
        assert_eq!(fe.option(OPTIONS_GRAPHICS).state, OptionState::Selectable);
        click(fe, OPTIONS_GRAPHICS);
        assert_eq!(fe.menu_id(), MenuId::Graphics);
    }

    fn value(fe: &FrontEnd, row: usize) -> String {
        fe.option(row * PER_ROW + VALUE_OPTION).label.text.clone()
    }

    /// The mode's + steps it on; borderless fixes the resolution at the monitor's; OK keeps
    /// the change and goes back to the options.
    #[test]
    fn ok_keeps_the_changes() {
        let Some(fe) = front_end() else {
            return;
        };
        let mut fe = fe.with_monitor(Resolution::new(1920, 1080));
        open(&mut fe);
        assert_eq!(value(&fe, 0), "Windowed");
        assert_eq!(value(&fe, 1), "1280 x 800");
        click(&mut fe, MORE_OPTION);
        assert_eq!(value(&fe, 0), "Borderless");
        assert_eq!(value(&fe, 1), "1920 x 1080");
        assert_eq!(fe.option(PER_ROW + LESS_OPTION).state, OptionState::Hidden);
        click(&mut fe, FRAME_RATE * PER_ROW + LESS_OPTION);
        assert_eq!(value(&fe, FRAME_RATE), "Unlimited");
        click(&mut fe, FRAME_RATE * PER_ROW + LESS_OPTION);
        assert_eq!(value(&fe, FRAME_RATE), "240 Hz");
        click(&mut fe, OK_OPTION);
        assert_eq!(fe.menu_id(), MenuId::Options);
        let graphics = fe.settings().graphics;
        assert_eq!(graphics.window, WindowMode::Borderless);
        assert_eq!(graphics.frame_rate, FrameRate::Hz240);
    }

    /// MSAA 4× first; + steps to off, OK keeps it.
    #[test]
    fn the_antialiasing_changes() {
        let Some(mut fe) = front_end() else {
            return;
        };
        open(&mut fe);
        assert_eq!(value(&fe, ANTIALIASING), "MSAA 4x");
        click(&mut fe, ANTIALIASING * PER_ROW + MORE_OPTION);
        assert_eq!(value(&fe, ANTIALIASING), "Off");
        click(&mut fe, OK_OPTION);
        assert_eq!(fe.settings().graphics.antialiasing, Antialiasing::Off);
    }

    /// The restart's hint shows while the antialiasing differs from the window's.
    #[test]
    fn a_new_antialiasing_waits_for_a_restart() {
        let Some(fe) = front_end() else {
            return;
        };
        let mut fe = fe.with_window_antialiasing(Antialiasing::Msaa4);
        let hint = graphics_texts::words(fe.settings.language).restart;
        let shown = |fe: &mut FrontEnd| fe.frame().texts.iter().any(|t| t.text == hint);
        open(&mut fe);
        assert!(!shown(&mut fe));
        click(&mut fe, ANTIALIASING * PER_ROW + MORE_OPTION);
        assert!(shown(&mut fe));
        click(&mut fe, ANTIALIASING * PER_ROW + MORE_OPTION);
        assert!(!shown(&mut fe));
    }

    /// While pending, the row's label and value and the hint are green; back, white and gone.
    #[test]
    fn a_pending_antialiasing_is_green() {
        let Some(fe) = front_end() else {
            return;
        };
        let mut fe = fe.with_window_antialiasing(Antialiasing::Msaa4);
        open(&mut fe);
        let words = graphics_texts::words(fe.settings.language);
        let tint = |fe: &mut FrontEnd, text: &str| {
            let frame = fe.frame();
            frame.texts.iter().find(|t| t.text == text).map(|t| t.tint)
        };
        click(&mut fe, ANTIALIASING * PER_ROW + MORE_OPTION);
        for text in ["Antialiasing", "Off", words.restart] {
            assert_eq!(tint(&mut fe, text), Some(PENDING_TINT), "{text}");
        }
        click(&mut fe, ANTIALIASING * PER_ROW + MORE_OPTION);
        assert_eq!(tint(&mut fe, "Antialiasing"), Some(UNTINTED));
        assert_eq!(tint(&mut fe, "MSAA 4x"), Some(UNTINTED));
        assert_eq!(tint(&mut fe, words.restart), None);
    }

    /// The hint, in every language, ends as far left of BACK as OK is right of it, on BACK's
    /// line, clear of the rows' left.
    #[test]
    fn the_restart_hint_stands_before_back() {
        let Some(fe) = front_end() else {
            return;
        };
        let gap = OK_FRAME.left - BACK_FRAME.right;
        for language in open_pod_data::Language::ALL {
            let hint = fe.restart_hint(graphics_texts::words(language));
            let (width, _) = fe
                .fonts
                .get(hint.font)
                .measure(hint.text.as_bytes(), hint.size);
            assert_eq!(hint.x + width, BACK_FRAME.left - gap, "{}", hint.text);
            assert!(hint.x >= LABEL_X[0], "{}", hint.text);
            assert_eq!(hint.y, BACK_BASELINE + DESCENT, "{}", hint.text);
        }
    }

    /// The last row ends above BACK and OK.
    #[test]
    fn the_rows_fit_above_back_and_ok() {
        let last = ROWS_TOP + (ROWS.len() as i32 - 1) * ROW_STEP + ROW_HEIGHT;
        assert!(last < BACK_FRAME.top.min(OK_FRAME.top), "{last}");
    }

    /// The heading as the connection screen's: the track menu's title's size, at ¾ of the
    /// buttons' inset (76).
    #[test]
    fn the_heading_is_large_and_left() {
        let Some(mut fe) = front_end() else {
            return;
        };
        open(&mut fe);
        let frame = fe.frame();
        let letters: Vec<_> = frame
            .texts
            .iter()
            .filter(|t| (t.font, t.size) == (FontId(0), TextSize::Full))
            .collect();
        let heading: String = letters.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(heading, "Graphics");
        assert_eq!(letters[0].x, 76);
    }

    /// The style's captions: its look above the preview, its assets below, centred.
    #[test]
    fn the_style_is_explained_around_the_preview() {
        let Some(mut fe) = front_end() else {
            return;
        };
        open(&mut fe);
        click(&mut fe, STYLE * PER_ROW + LESS_OPTION);
        assert_eq!(value(&fe, STYLE), "3dfx");
        let frame = fe.frame();
        let line = |text: &str| {
            let found = frame.texts.iter().find(|t| t.text == text);
            found.map(|t| (t.y, t.x)).expect(text)
        };
        let (above, x) = line("Smooth, textured lens flare");
        let (below, _) = line("3dfx assets, less detail");
        assert!(above < PREVIEW.top && below > PREVIEW.bottom);
        assert!(x > PREVIEW.left && x < i32::midpoint(PREVIEW.left, PREVIEW.right));
    }

    /// Every caption, in every language, fits the preview's width.
    #[test]
    fn every_caption_fits_the_preview() {
        let Some(fe) = front_end() else {
            return;
        };
        let font = fe.fonts.get(CAPTION_FONT);
        for language in open_pod_data::Language::ALL {
            for style in Style::ALL {
                for caption in graphics_texts::words(language).style_caption(style) {
                    let (width, _) = font.measure(caption.as_bytes(), TextSize::Half);
                    assert!(width <= PREVIEW.right - PREVIEW.left, "{caption}: {width}");
                }
            }
        }
    }

    /// BACK and Escape drop the changes.
    #[test]
    fn back_drops_the_changes() {
        let Some(mut fe) = front_end() else {
            return;
        };
        open(&mut fe);
        click(&mut fe, SPLIT * PER_ROW + MORE_OPTION);
        assert_eq!(value(&fe, SPLIT), "Vertical");
        click(&mut fe, BACK_OPTION);
        assert_eq!(fe.menu_id(), MenuId::Options);
        assert_eq!(fe.settings().split, Split::Horizontal);

        click(&mut fe, OPTIONS_GRAPHICS);
        click(&mut fe, CARS * PER_ROW + MORE_OPTION);
        fe.update(&crate::MenuInput {
            actions: vec![crate::Action::Escape],
            ..crate::MenuInput::default()
        });
        assert_eq!(fe.menu_id(), MenuId::Options);
        assert_eq!(fe.settings().graphics.cars, CarView::default());
    }

    /// Without the BL3 group only 3dfx is left: the style is fitted and cannot change.
    #[test]
    fn a_missing_group_leaves_one_style() {
        let Some(fe) = front_end() else {
            return;
        };
        let mut fe = fe.with_assets(AssetGroups {
            software: Assets::Incomplete,
            voodoo: Assets::Complete,
        });
        assert_eq!(fe.settings().graphics.style, Style::Voodoo);
        open(&mut fe);
        assert_eq!(value(&fe, STYLE), "3dfx");
        assert_eq!(
            fe.option(STYLE * PER_ROW + MORE_OPTION).state,
            OptionState::Hidden
        );
    }

    /// The screen asks for its preview in the style being chosen.
    #[test]
    fn the_screen_asks_for_its_preview() {
        let Some(mut fe) = front_end() else {
            return;
        };
        open(&mut fe);
        let preview = |fe: &mut FrontEnd| fe.model_views();
        assert_eq!(
            preview(&mut fe),
            [ModelView {
                frame: PREVIEW,
                kind: ModelKind::StylePreview(Style::Optimized),
            }]
        );
        click(&mut fe, STYLE * PER_ROW + LESS_OPTION);
        assert_eq!(
            preview(&mut fe)[0].kind,
            ModelKind::StylePreview(Style::Voodoo)
        );
    }

    /// With models, the car choice asks for the car's in its image's place, the image gone.
    #[test]
    fn the_car_choice_shows_a_model() {
        let Some(mut fe) = front_end() else {
            return;
        };
        fe.settings.graphics.cars = CarView::Model;
        fe.enter(MenuId::Cars);
        let image = fe.option(crate::handlers::cars::IMAGE).frame;
        let preview = fe.catalog.cars[fe.car].preview;
        let frame = fe.frame();
        assert_eq!(
            fe.model_views(),
            [ModelView {
                frame: image,
                kind: ModelKind::Car(
                    fe.catalog.cars[fe.car].file.clone(),
                    crate::CarFinish::Plain
                ),
            }]
        );
        assert!(frame.sprites.iter().all(|s| s.id != preview));
    }

    /// Down from the last row's − and + leads to OK.
    #[test]
    fn the_last_row_leads_down_to_ok() {
        let Some(mut fe) = front_end() else {
            return;
        };
        open(&mut fe);
        let last = (ROWS.len() - 1) * PER_ROW;
        for side in [LESS_OPTION, MORE_OPTION] {
            fe.focus = last + side;
            fe.step(crate::Action::Down);
            assert_eq!(fe.focus, OK_OPTION, "from {side}");
        }
    }

    /// The options' pulse, fitted: − and + as menu 10's, BACK and OK as menu 13 insets them.
    #[test]
    fn the_focus_pulses_fitted_to_the_buttons() {
        use crate::focus::{Border, Style::Pulse, border as focus_border};

        assert_eq!(
            focus_border(MenuId::Graphics, LESS_OPTION),
            Border::new(Pulse, LESS_BORDER)
        );
        assert_eq!(
            focus_border(MenuId::Graphics, SPLIT * PER_ROW + MORE_OPTION),
            Border::new(Pulse, MORE_BORDER)
        );
        assert_eq!(
            focus_border(MenuId::Graphics, OK_OPTION),
            Border::new(Pulse, BACK_OK_BORDER)
        );
    }

    #[test]
    fn steps_wrap() {
        let list = [1, 2, 3];
        assert_eq!(stepped(&list, 3, Step::On), 1);
        assert_eq!(stepped(&list, 1, Step::Back), 3);
        assert_eq!(stepped(&list, 9, Step::On), 1);
    }

    #[test]
    fn a_wide_heading_is_squeezed_into_its_room() {
        assert_eq!(squeezed(&[40, 40, 40], 100), [0, 30, 60]);
    }

    #[test]
    fn a_heading_that_fits_keeps_its_spacing() {
        assert_eq!(squeezed(&[40, 40, 40], 200), [0, 40, 80]);
        assert_eq!(squeezed(&[40], 10), [0]);
    }
}
