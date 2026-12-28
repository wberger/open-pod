// SPDX-License-Identifier: GPL-3.0-or-later
//! The setup wizard: shown when the game's data is not found, it asks where POD is and imports a
//! disc image or GOG's installer if need be. The game's menus need the data, so it draws its own plain screens with
//! raylib's built-in font.
//!
//! ```text
//!  Source ─ folder ─────────────▶ (folder dialog) ─▶ done
//!    │    ─ disc image, installer ▶ (file dialog) ─▶ Target ─ beside open-pod / another ─▶ Import
//!    └─── quit                                         └─ back           Escape: cancel ┘    │
//!                                                                                 done ◀─────┘
//!  a wrong choice or a failed import: Failed ─ Enter ─▶ the step it came from
//! ```

use std::path::{Path, PathBuf};

use open_pod_data::{data_dir_of, program_dir};
use open_pod_menu::Action;
use raylib::prelude::*;
use rfd::FileDialog;

use crate::import::{
    self, ImportError, ImportEvent, ImportJob, Imported, Progress, SourceKind, Stage,
};
use crate::pads::Pads;

/// The canvas the screens are laid out on, scaled to the window.
const CANVAS_WIDTH: f32 = 640.0;
const CANVAS_HEIGHT: f32 = 400.0;
const MARGIN: f32 = 40.0;

/// Font sizes on the canvas.
const TITLE_SIZE: f32 = 28.0;
const TEXT_SIZE: f32 = 18.0;
const NOTE_SIZE: f32 = 14.0;

/// The step's note, below its title.
const NOTE_TOP: f32 = MARGIN + 42.0;
/// The choices' list: where it starts, how tall a choice is.
const LIST_TOP: f32 = 130.0;
const ITEM_HEIGHT: f32 = 56.0;
/// A choice's lit panel: how far it reaches past the margins, the gap below it.
const ITEM_OVERHANG: f32 = 10.0;
const ITEM_GAP: f32 = 6.0;
/// A choice's label and note, below its top.
const LABEL_OFFSET: f32 = 8.0;
const ITEM_NOTE_OFFSET: f32 = 30.0;
/// The failure's message: its first line above the list's top, its lines' spacing in sizes.
const MESSAGE_RISE: f32 = 30.0;
const LINE_SPACING: f32 = 1.4;
/// The letters' spacing in sizes, as raylib's default font sets them.
const LETTER_SPACING: f32 = 0.1;
/// Where the footer's hint goes.
const FOOTER_TOP: f32 = 368.0;
/// The progress bars: the first one's label, the distance to the next, the bar's height.
const BARS_TOP: f32 = 130.0;
const BAR_SPACING: f32 = 80.0;
const BAR_HEIGHT: f32 = 20.0;
/// A bar below its label.
const BAR_OFFSET: f32 = 28.0;
/// The percentage's room at the bar's right end.
const PERCENT_WIDTH: f32 = 40.0;

/// POD's menus: rusted metal, orange stencil titles, phosphor green on black for the focus.
const BACKGROUND: Color = Color::new(34, 20, 10, 255);
const TITLE: Color = Color::new(222, 128, 40, 255);
const TEXT: Color = Color::new(232, 220, 196, 255);
const NOTE: Color = Color::new(168, 136, 100, 255);
const PANEL: Color = Color::new(8, 6, 4, 255);
const GREEN: Color = Color::new(40, 235, 70, 255);
/// The focus frame's width on the canvas.
const FRAME: f32 = 2.0;

const SOURCE_TITLE: &str = "Where is POD?";
const SOURCE_NOTE: &str = "open-pod plays with the original game's data.";
const TARGET_TITLE: &str = "Where should POD's data go?";
const TARGET_NOTE: &str = "DATA and the music are copied there.";
const FAILED_TITLE: &str = "That did not work";
const IMPORT_FAILED: &str = "Import failed:";
const CHOOSE_HINT: &str = "Arrows and Enter, or the mouse. Escape goes back.";
const CANCEL_HINT: &str = "Escape cancels.";
const BACK_HINT: &str = "Enter: back.";
const NO_DATA: &str = "holds no POD data. Choose the game's folder, the one with DATA.";
const NOT_A_SOURCE: &str = "is neither a disc image's cue sheet (.cue) nor GOG's installer (.exe).";
const DIALOG_FOLDER: &str = "open-pod: choose the POD folder";
const DIALOG_TARGET: &str = "open-pod: choose where POD's data goes";

/// The first step's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Folder,
    File(SourceKind),
    Quit,
}

const CHOICES: [Choice; 4] = [
    Choice::Folder,
    Choice::File(SourceKind::DiscImage),
    Choice::File(SourceKind::Installer),
    Choice::Quit,
];

/// The file dialog's title and its filter's name.
fn file_dialog(kind: SourceKind) -> (&'static str, &'static str) {
    match kind {
        SourceKind::DiscImage => ("open-pod: choose the disc image's cue sheet", "Cue sheet"),
        SourceKind::Installer => (
            "open-pod: choose GOG's installer, setup_pod_….exe",
            "GOG's installer",
        ),
    }
}

/// The first step, with the choice of `kind` in focus: where Back and Escape lead.
fn back_to(kind: SourceKind) -> Step {
    let focus = CHOICES
        .iter()
        .position(|choice| *choice == Choice::File(kind))
        .unwrap_or(0);
    Step::Source { focus }
}

/// The import's destinations.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    /// The program's folder, where the data is found without asking.
    BesideProgram(PathBuf),
    Other,
    Back,
}

/// Where the wizard is.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Source {
        focus: usize,
    },
    Target {
        source: import::Source,
        targets: Vec<Target>,
        focus: usize,
    },
    Import {
        name: String,
        /// Each stage's progress, in the stages' order; `None` before it starts.
        stages: Vec<(Stage, Option<Progress>)>,
    },
    Failed {
        message: String,
        back: Box<Step>,
    },
}

/// What the wizard asks of the window around it.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    Nothing,
    PickFolder,
    PickFile(SourceKind),
    PickTarget(import::Source),
    Import {
        source: import::Source,
        folder: PathBuf,
    },
    Cancel,
    Quit,
}

/// The wizard's state, apart from the window and the dialogs.
#[derive(Debug, PartialEq)]
struct Wizard {
    step: Step,
}

impl Wizard {
    fn new() -> Self {
        Self {
            step: Step::Source { focus: 0 },
        }
    }

    /// Starts at the destination of the file to import: a disc image's cue sheet or GOG's
    /// installer.
    fn importing(file: &Path) -> Self {
        let mut wizard = Self::new();
        match import::Source::of(file) {
            Some(source) => wizard.source_picked(source),
            None => wizard.fail(format!("{} {NOT_A_SOURCE}", file.display())),
        }
        wizard
    }

    /// The step's choices: label and note.
    fn items(&self) -> Vec<(String, String)> {
        match &self.step {
            Step::Source { .. } => CHOICES.iter().map(|choice| choice_item(*choice)).collect(),
            Step::Target { targets, .. } => targets.iter().map(target_item).collect(),
            Step::Import { .. } | Step::Failed { .. } => Vec::new(),
        }
    }

    /// A key, or a pad's button.
    fn act(&mut self, action: Action) -> Request {
        let count = self.items().len();
        match (&mut self.step, action) {
            (Step::Source { focus } | Step::Target { focus, .. }, Action::Up) => {
                *focus = (*focus + count - 1) % count;
                Request::Nothing
            }
            (Step::Source { focus } | Step::Target { focus, .. }, Action::Down) => {
                *focus = (*focus + 1) % count;
                Request::Nothing
            }
            (Step::Source { focus } | Step::Target { focus, .. }, Action::Activate) => {
                let chosen = *focus;
                self.choose(chosen)
            }
            (Step::Source { .. }, Action::Escape) => Request::Quit,
            (Step::Target { source, .. }, Action::Escape) => {
                self.step = back_to(source.kind);
                Request::Nothing
            }
            (Step::Import { .. }, Action::Escape) => Request::Cancel,
            (Step::Failed { back, .. }, Action::Activate | Action::Escape) => {
                self.step = (**back).clone();
                Request::Nothing
            }
            _ => Request::Nothing,
        }
    }

    /// The pointer is over a choice.
    fn hover(&mut self, index: usize) {
        if let Step::Source { focus } | Step::Target { focus, .. } = &mut self.step {
            *focus = index;
        }
    }

    /// A choice is taken, by Enter or a click.
    fn choose(&mut self, index: usize) -> Request {
        self.hover(index);
        match &self.step {
            Step::Source { .. } => match CHOICES.get(index) {
                Some(Choice::Folder) => Request::PickFolder,
                Some(Choice::File(kind)) => Request::PickFile(*kind),
                Some(Choice::Quit) => Request::Quit,
                None => Request::Nothing,
            },
            Step::Target {
                source, targets, ..
            } => match targets.get(index) {
                Some(Target::BesideProgram(folder)) => Request::Import {
                    source: source.clone(),
                    folder: folder.clone(),
                },
                Some(Target::Other) => Request::PickTarget(source.clone()),
                Some(Target::Back) => {
                    self.step = back_to(source.kind);
                    Request::Nothing
                }
                None => Request::Nothing,
            },
            Step::Import { .. } | Step::Failed { .. } => Request::Nothing,
        }
    }

    /// The file to import is chosen: next its destination.
    fn source_picked(&mut self, source: import::Source) {
        let mut targets: Vec<Target> = program_dir()
            .map(Target::BesideProgram)
            .into_iter()
            .collect();
        targets.extend([Target::Other, Target::Back]);
        self.step = Step::Target {
            source,
            targets,
            focus: 0,
        };
    }

    /// Something went wrong: said, then back to the step before.
    fn fail(&mut self, message: String) {
        let back = match &self.step {
            Step::Import { .. } | Step::Failed { .. } => Step::Source { focus: 0 },
            step => step.clone(),
        };
        self.step = Step::Failed {
            message,
            back: Box::new(back),
        };
    }

    /// The import of `source` has started.
    fn import_started(&mut self, source: &import::Source) {
        let name = source
            .path
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
        let stages = source
            .kind
            .stages()
            .iter()
            .map(|stage| (*stage, None))
            .collect();
        self.step = Step::Import { name, stages };
    }

    fn progress(&mut self, progress: Progress) {
        if let Step::Import { stages, .. } = &mut self.step {
            for (stage, shown) in stages {
                if *stage == progress.stage {
                    *shown = Some(progress);
                }
            }
        }
    }

    /// The import has ended: the data's folder when done. A folder that cannot take the data
    /// leads back to the destination, anything else to the start.
    fn import_ended(
        &mut self,
        result: Result<Imported, ImportError>,
        source: &import::Source,
    ) -> Option<PathBuf> {
        match result {
            Ok(Imported::Done(data)) => return Some(data),
            Ok(Imported::Cancelled) => self.step = back_to(source.kind),
            Err(error @ (ImportError::Occupied(..) | ImportError::Io(_))) => {
                self.source_picked(source.clone());
                self.fail(format!("{IMPORT_FAILED} {error}"));
            }
            Err(error) => {
                self.step = back_to(source.kind);
                self.fail(format!("{IMPORT_FAILED} {error}"));
            }
        }
        None
    }
}

fn choice_item(choice: Choice) -> (String, String) {
    let (label, note) = match choice {
        Choice::Folder => (
            "An installed game folder",
            "The folder with DATA: an installed game, GOG's, or a copied CD.",
        ),
        Choice::File(SourceKind::DiscImage) => (
            "A disc image (.cue/.bin)",
            "Copies DATA and the music from the image, no mounting needed.",
        ),
        Choice::File(SourceKind::Installer) => (
            "GOG's installer (setup_pod_....exe)",
            "Unpacks DATA and the music, without installing.",
        ),
        Choice::Quit => ("Quit", "Come back when the game's data is at hand."),
    };
    (label.to_owned(), note.to_owned())
}

/// A stage's label above its progress bar.
fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Data => "Copying DATA",
        Stage::Music => "Encoding the music (FLAC)",
        Stage::Unpacking => "Unpacking the installer",
    }
}

fn target_item(target: &Target) -> (String, String) {
    match target {
        Target::BesideProgram(folder) => {
            ("Beside open-pod".to_owned(), folder.display().to_string())
        }
        Target::Other => (
            "Another folder...".to_owned(),
            "Chosen in the system's dialog.".to_owned(),
        ),
        Target::Back => ("Back".to_owned(), "Choose another source.".to_owned()),
    }
}

/// How the wizard ends.
pub(crate) enum Setup {
    /// The game's `DATA`.
    Data(PathBuf),
    Quit,
}

/// Runs the wizard in the window until the data is there or the player quits; `import` starts at
/// that file's destination.
pub(crate) fn run(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    pads: &mut Pads,
    import: Option<&Path>,
) -> Setup {
    let mut wizard = import.map_or_else(Wizard::new, Wizard::importing);
    // The system's pointer stays: the game hides it only after the wizard. (raylib's
    // `ShowCursor` would clash with user32's in the Windows link.)
    let mut job: Option<(ImportJob, import::Source)> = None;

    while !rl.window_should_close() {
        pads.poll();
        for request in apply_input(rl, pads, &mut wizard) {
            match request {
                Request::Nothing => {}
                Request::Quit => return Setup::Quit,
                Request::Cancel => {
                    if let Some((job, _)) = &job {
                        job.cancel();
                    }
                }
                Request::PickFolder => {
                    if let Some(folder) = FileDialog::new().set_title(DIALOG_FOLDER).pick_folder() {
                        match data_dir_of(&folder) {
                            Some(data) => return Setup::Data(data),
                            None => wizard.fail(format!("{} {NO_DATA}", folder.display())),
                        }
                    }
                }
                Request::PickFile(kind) => {
                    let (title, filter) = file_dialog(kind);
                    // In both cases: some systems' dialogs match them exactly.
                    let extension = kind.extension();
                    let extensions = [extension.to_owned(), extension.to_ascii_uppercase()];
                    let picked = FileDialog::new()
                        .set_title(title)
                        .add_filter(filter, &extensions)
                        .pick_file();
                    match picked
                        .as_deref()
                        .map(|file| (file, import::Source::of(file)))
                    {
                        Some((_, Some(source))) => wizard.source_picked(source),
                        Some((file, None)) => {
                            wizard.fail(format!("{} {NOT_A_SOURCE}", file.display()));
                        }
                        None => {}
                    }
                }
                Request::PickTarget(source) => {
                    if let Some(folder) = FileDialog::new().set_title(DIALOG_TARGET).pick_folder() {
                        job = start_import(&mut wizard, source, folder);
                    }
                }
                Request::Import { source, folder } => {
                    job = start_import(&mut wizard, source, folder);
                }
            }
        }

        if let Some((running, source)) = &job {
            for event in running.events().collect::<Vec<_>>() {
                match event {
                    ImportEvent::Progress(progress) => wizard.progress(progress),
                    ImportEvent::Finished(result) => {
                        if let Some(data) = wizard.import_ended(result, source) {
                            return Setup::Data(data);
                        }
                        job = None;
                        break;
                    }
                }
            }
        }

        let mut d = rl.begin_drawing(thread);
        draw(&mut d, &wizard);
    }

    // The window closed: an import stops and clears up before the game ends.
    if let Some((running, _)) = job {
        running.cancel();
        running.wait();
    }
    Setup::Quit
}

/// Starts the import, or says why it cannot.
fn start_import(
    wizard: &mut Wizard,
    source: import::Source,
    folder: PathBuf,
) -> Option<(ImportJob, import::Source)> {
    match ImportJob::start(source.clone(), folder) {
        Ok(job) => {
            wizard.import_started(&source);
            Some((job, source))
        }
        Err(error) => {
            wizard.fail(format!("{IMPORT_FAILED} {error}"));
            None
        }
    }
}

/// Applies the frame's keys, pad buttons and clicks to the wizard; what it then asks of the window.
fn apply_input(rl: &RaylibHandle, pads: &Pads, wizard: &mut Wizard) -> Vec<Request> {
    const KEYS: [(KeyboardKey, Action); 5] = [
        (KeyboardKey::KEY_UP, Action::Up),
        (KeyboardKey::KEY_DOWN, Action::Down),
        (KeyboardKey::KEY_ENTER, Action::Activate),
        (KeyboardKey::KEY_KP_ENTER, Action::Activate),
        (KeyboardKey::KEY_ESCAPE, Action::Escape),
    ];
    let mut actions: Vec<Action> = KEYS
        .into_iter()
        .filter(|(key, _)| rl.is_key_pressed(*key))
        .map(|(_, action)| action)
        .collect();
    actions.extend(pads.menu_actions());
    let mut requests: Vec<Request> = actions
        .into_iter()
        .map(|action| wizard.act(action))
        .collect();

    // The pointer: a choice under it takes the focus, a click takes the choice.
    let (scale, origin) = canvas(rl);
    let mouse = (rl.get_mouse_position() - origin) * (1.0 / scale);
    let pointed =
        (0..wizard.items().len()).find(|&index| item_rect(index).check_collision_point_rec(mouse));
    if let Some(index) = pointed {
        if rl.get_mouse_delta() != Vector2::zero() {
            wizard.hover(index);
        }
        if rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_LEFT) {
            requests.push(wizard.choose(index));
        }
    }
    requests
}

/// The canvas's scale and its top left corner in the window.
fn canvas(rl: &RaylibHandle) -> (f32, Vector2) {
    let (width, height) = (rl.get_screen_width() as f32, rl.get_screen_height() as f32);
    let scale = (width / CANVAS_WIDTH).min(height / CANVAS_HEIGHT);
    let origin = Vector2::new(
        (width - CANVAS_WIDTH * scale) / 2.0,
        (height - CANVAS_HEIGHT * scale) / 2.0,
    );
    (scale, origin)
}

/// A choice's place on the canvas.
fn item_rect(index: usize) -> Rectangle {
    Rectangle::new(
        MARGIN - ITEM_OVERHANG,
        LIST_TOP + index as f32 * ITEM_HEIGHT,
        CANVAS_WIDTH - 2.0 * (MARGIN - ITEM_OVERHANG),
        ITEM_HEIGHT - ITEM_GAP,
    )
}

/// Draws on the canvas, scaled into the window.
struct Painter {
    scale: f32,
    origin: Vector2,
}

impl Painter {
    fn text(
        &self,
        d: &mut RaylibDrawHandle<'_>,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: Color,
    ) {
        let at = self.origin + Vector2::new(x, y) * self.scale;
        let font = d.get_font_default();
        let size = size * self.scale;
        d.draw_text_ex(&font, text, at, size, size * LETTER_SPACING, color);
    }

    /// `rect` from the canvas to the window.
    fn place(&self, rect: Rectangle) -> Rectangle {
        Rectangle::new(
            self.origin.x + rect.x * self.scale,
            self.origin.y + rect.y * self.scale,
            rect.width * self.scale,
            rect.height * self.scale,
        )
    }

    fn rect(&self, d: &mut RaylibDrawHandle<'_>, rect: Rectangle, color: Color) {
        d.draw_rectangle_rec(self.place(rect), color);
    }

    /// A black panel in a green frame: the focus, as POD's lit buttons.
    fn lit(&self, d: &mut RaylibDrawHandle<'_>, rect: Rectangle) {
        let placed = self.place(rect);
        d.draw_rectangle_rec(placed, PANEL);
        d.draw_rectangle_lines_ex(placed, FRAME * self.scale, GREEN);
    }

    /// `text` cut at its start to fit `width` at `size`: a long path keeps its end.
    fn fit(d: &RaylibDrawHandle<'_>, text: &str, width: f32, size: f32) -> String {
        let fits = |text: &str| d.measure_text(text, size as i32) as f32 <= width;
        if fits(text) {
            return text.to_owned();
        }
        let mut chars = text.chars();
        while chars.next().is_some() {
            let shorter = format!("...{}", chars.as_str());
            if fits(&shorter) {
                return shorter;
            }
        }
        String::new()
    }

    /// `text` broken into lines that fit `width` at `size`.
    fn wrap(d: &RaylibDrawHandle<'_>, text: &str, width: f32, size: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && d.measure_text(&longer, size as i32) as f32 > width {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = longer;
            }
        }
        lines.push(line);
        lines
    }
}

fn draw(d: &mut RaylibDrawHandle<'_>, wizard: &Wizard) {
    d.clear_background(BACKGROUND);
    let (scale, origin) = canvas(d);
    let painter = Painter { scale, origin };

    match &wizard.step {
        Step::Source { focus } => {
            draw_choices(d, &painter, wizard, *focus, SOURCE_TITLE, SOURCE_NOTE);
        }
        Step::Target { focus, .. } => {
            draw_choices(d, &painter, wizard, *focus, TARGET_TITLE, TARGET_NOTE);
        }
        Step::Import { name, stages } => {
            painter.text(
                d,
                &format!("Importing {name}"),
                MARGIN,
                MARGIN,
                TITLE_SIZE,
                TITLE,
            );
            for (index, (stage, progress)) in stages.iter().enumerate() {
                let top = BARS_TOP + index as f32 * BAR_SPACING;
                draw_bar(d, &painter, top, stage_label(*stage), *progress);
            }
            painter.text(d, CANCEL_HINT, MARGIN, FOOTER_TOP, NOTE_SIZE, NOTE);
        }
        Step::Failed { message, .. } => {
            painter.text(d, FAILED_TITLE, MARGIN, MARGIN, TITLE_SIZE, TITLE);
            let width = CANVAS_WIDTH - 2.0 * MARGIN;
            for (index, line) in Painter::wrap(d, message, width, TEXT_SIZE)
                .iter()
                .enumerate()
            {
                let y = LIST_TOP - MESSAGE_RISE + index as f32 * TEXT_SIZE * LINE_SPACING;
                painter.text(d, line, MARGIN, y, TEXT_SIZE, TEXT);
            }
            painter.text(d, BACK_HINT, MARGIN, FOOTER_TOP, NOTE_SIZE, NOTE);
        }
    }
}

fn draw_choices(
    d: &mut RaylibDrawHandle<'_>,
    painter: &Painter,
    wizard: &Wizard,
    focus: usize,
    title: &str,
    note: &str,
) {
    painter.text(d, title, MARGIN, MARGIN, TITLE_SIZE, TITLE);
    painter.text(d, note, MARGIN, NOTE_TOP, NOTE_SIZE, NOTE);
    for (index, (label, item_note)) in wizard.items().iter().enumerate() {
        let rect = item_rect(index);
        let color = if index == focus {
            painter.lit(d, rect);
            GREEN
        } else {
            TEXT
        };
        painter.text(d, label, MARGIN, rect.y + LABEL_OFFSET, TEXT_SIZE, color);
        let item_note = Painter::fit(d, item_note, CANVAS_WIDTH - 2.0 * MARGIN, NOTE_SIZE);
        painter.text(
            d,
            &item_note,
            MARGIN,
            rect.y + ITEM_NOTE_OFFSET,
            NOTE_SIZE,
            NOTE,
        );
    }
    painter.text(d, CHOOSE_HINT, MARGIN, FOOTER_TOP, NOTE_SIZE, NOTE);
}

/// A stage's label, bar and percentage; empty before the stage starts.
fn draw_bar(
    d: &mut RaylibDrawHandle<'_>,
    painter: &Painter,
    top: f32,
    label: &str,
    progress: Option<Progress>,
) {
    let fraction = progress.map_or(0.0, |p| p.done as f32 / p.total.max(1) as f32);
    let width = CANVAS_WIDTH - 2.0 * MARGIN;
    painter.text(d, label, MARGIN, top, TEXT_SIZE, TEXT);
    let bar_top = top + BAR_OFFSET;
    painter.lit(d, Rectangle::new(MARGIN, bar_top, width, BAR_HEIGHT));
    let inner = width - 4.0 * FRAME;
    painter.rect(
        d,
        Rectangle::new(
            MARGIN + 2.0 * FRAME,
            bar_top + 2.0 * FRAME,
            inner * fraction,
            BAR_HEIGHT - 4.0 * FRAME,
        ),
        GREEN,
    );
    let percent = format!("{:.0}%", fraction * 100.0);
    painter.text(
        d,
        &percent,
        CANVAS_WIDTH - MARGIN - PERCENT_WIDTH,
        top,
        TEXT_SIZE,
        TEXT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(stage: Stage, done: u64) -> Progress {
        Progress {
            stage,
            done,
            total: 10,
        }
    }

    #[test]
    fn choices_wrap_around() {
        let mut wizard = Wizard::new();
        assert_eq!(wizard.act(Action::Up), Request::Nothing);
        assert_eq!(wizard.step, Step::Source { focus: 3 });
        assert_eq!(wizard.act(Action::Down), Request::Nothing);
        assert_eq!(wizard.step, Step::Source { focus: 0 });
    }

    #[test]
    fn choices_lead_to_their_dialogs() {
        let mut wizard = Wizard::new();
        assert_eq!(wizard.act(Action::Activate), Request::PickFolder);
        assert_eq!(wizard.choose(1), Request::PickFile(SourceKind::DiscImage));
        assert_eq!(wizard.choose(2), Request::PickFile(SourceKind::Installer));
        assert_eq!(wizard.choose(3), Request::Quit);
        assert_eq!(Wizard::new().act(Action::Escape), Request::Quit);
    }

    #[test]
    fn file_goes_to_a_chosen_folder() {
        for (file, kind) in [
            ("/images/POD.cue", SourceKind::DiscImage),
            ("/gog/setup_pod_2.0.0.19.exe", SourceKind::Installer),
        ] {
            let source = import::Source::of(Path::new(file)).unwrap();
            let mut wizard = Wizard::importing(Path::new(file));
            let Step::Target { targets, .. } = &wizard.step else {
                panic!("{:?}", wizard.step);
            };
            let other = targets.iter().position(|t| *t == Target::Other).unwrap();
            assert_eq!(targets.last(), Some(&Target::Back));
            if let Some(Target::BesideProgram(folder)) = targets.first().cloned() {
                let source = source.clone();
                assert_eq!(wizard.choose(0), Request::Import { source, folder });
            }

            assert_eq!(wizard.choose(other), Request::PickTarget(source));
            assert_eq!(wizard.act(Action::Escape), Request::Nothing);
            assert_eq!(wizard.step, back_to(kind), "{file}");
        }
    }

    #[test]
    fn other_files_are_refused() {
        let wizard = Wizard::importing(Path::new("/images/POD.bin"));
        assert!(
            matches!(&wizard.step, Step::Failed { message, .. } if message.contains("POD.bin"))
        );
    }

    #[test]
    fn import_shows_progress_and_cancels() {
        let source =
            import::Source::new(SourceKind::DiscImage, PathBuf::from("/images/POD Gold.cue"));
        let mut wizard = Wizard::new();
        wizard.import_started(&source);
        wizard.progress(progress(Stage::Data, 4));
        wizard.progress(progress(Stage::Music, 1));
        assert_eq!(
            wizard.step,
            Step::Import {
                name: "POD Gold".to_owned(),
                stages: vec![
                    (Stage::Data, Some(progress(Stage::Data, 4))),
                    (Stage::Music, Some(progress(Stage::Music, 1))),
                ],
            }
        );

        assert_eq!(wizard.act(Action::Escape), Request::Cancel);
        assert_eq!(wizard.import_ended(Ok(Imported::Cancelled), &source), None);
        assert_eq!(wizard.step, back_to(SourceKind::DiscImage));
    }

    #[test]
    fn installer_unpacks_in_one_stage() {
        let source = import::Source::new(
            SourceKind::Installer,
            PathBuf::from("/gog/setup_pod_2.0.0.19.exe"),
        );
        let mut wizard = Wizard::new();
        wizard.import_started(&source);
        wizard.progress(progress(Stage::Unpacking, 7));
        assert_eq!(
            wizard.step,
            Step::Import {
                name: "setup_pod_2.0.0.19".to_owned(),
                stages: vec![(Stage::Unpacking, Some(progress(Stage::Unpacking, 7)))],
            }
        );
    }

    #[test]
    fn finished_import_gives_the_data() {
        let source = import::Source::new(SourceKind::DiscImage, PathBuf::from("/images/POD.cue"));
        let mut wizard = Wizard::new();
        wizard.import_started(&source);
        let data = PathBuf::from("/games/POD/DATA");
        assert_eq!(
            wizard.import_ended(Ok(Imported::Done(data.clone())), &source),
            Some(data)
        );
    }

    /// A folder that cannot take the data leads back to the destinations, a bad file to the start.
    #[test]
    fn failures_go_back_to_their_step() {
        let source = import::Source::new(
            SourceKind::Installer,
            PathBuf::from("/gog/setup_pod_2.0.0.19.exe"),
        );
        let mut wizard = Wizard::importing(&source.path);
        let target = wizard.step.clone();
        wizard.import_started(&source);
        let occupied = ImportError::Occupied(PathBuf::from("/games"), "DATA");
        wizard.import_ended(Err(occupied), &source);
        assert!(
            matches!(&wizard.step, Step::Failed { message, .. } if message.contains("/games already holds DATA"))
        );
        wizard.act(Action::Activate);
        assert_eq!(wizard.step, target);

        wizard.import_started(&source);
        wizard.import_ended(Err(ImportError::NotPodInstaller), &source);
        wizard.act(Action::Escape);
        assert_eq!(wizard.step, back_to(SourceKind::Installer));
    }

    #[test]
    fn wrong_folder_is_said_and_left() {
        let mut wizard = Wizard::new();
        wizard.fail("no data".to_owned());
        assert_eq!(wizard.items(), Vec::new());
        assert_eq!(wizard.act(Action::Up), Request::Nothing);
        wizard.act(Action::Activate);
        assert_eq!(wizard.step, Step::Source { focus: 0 });
    }
}
