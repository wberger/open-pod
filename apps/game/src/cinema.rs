// SPDX-License-Identifier: GPL-3.0-or-later
//! The films, as PODX3DFX shows them: the logo and the intro at start, a championship's outro and
//! the credits.
//!
//! ```text
//!  Film ─┬─ pictures ─► Reel ─ due at the clock ─► FilmScreen ─► window
//!        └─ sound ────► FilmSound ─► device; its played frames steer the Clock
//! ```
//!
//! A silent film runs on the wall clock. Escape ends a film *(port: the original plays them to the
//! end, outside the rolling demo)*; closing the window ends everything. The intro, ended, holds its
//! last frame but one, the POD plate, while the menus load.

use std::time::{Duration, Instant};

use anyhow::Result;
use open_pod_data::{DirSource, GameData, Language};
use open_pod_formats::Edition;
use open_pod_formats::still::{Bitmap, Still};
use open_pod_hud::OPAQUE;
use open_pod_menu::Showing;
use open_pod_mesh::RgbaImage;
use open_pod_render::{Filtering, GpuTexture, SpriteShader};
use open_pod_video::{Clock, Decoded, Film, Rect, Reel, Stage};
use raylib::prelude::*;

use crate::pads::Pads;
use crate::speakers::{FilmSound, OUTPUT_RATE, Speakers};

const LOGO: &str = "LOGO.AVI";
const INTRO: &str = "INTROPOD.AVI";
/// Played when the intro cannot be opened.
const INTRO_CD: &str = "INTROCD.AVI";
const WON: &str = "FINPOD.AVI";
const LOST: &str = "FINPOD2.AVI";
const CREDITS: &str = "CREDITS.AVI";
/// The 3dfx build's frame around the intro and the outros.
const FRAME: &str = "PLAK3DFX.BBM";
const MILLISECONDS: u32 = 1000;
/// Sound decoded ahead of the clock, so the device never runs dry.
const SOUND_LEAD_MS: u32 = 250;
/// How long the ended intro's picture stays *(port: the original's lasts until the menu loop
/// closes it, `0x429`; about 0.85 s in a recording of PODX3DFX)*.
const HELD: Duration = Duration::from_secs(1);

/// What a film leaves when it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Close {
    /// Nothing: the logo, the outros and the credits are closed at once.
    AtOnce,
    /// Its last frame but one, a while (the intro).
    Held,
}

/// Where a film shows and what it leaves.
#[derive(Clone, Copy, Debug)]
struct Screening {
    stage: Stage,
    close: Close,
}

impl Screening {
    const fn new(stage: Stage, close: Close) -> Self {
        Self { stage, close }
    }
}

/// How a film, or a run of them, ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ending {
    Over,
    /// The window closed.
    Closed,
}

/// Whether the start shows the intro after the logo (`PlayIntroAtStart`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Intro {
    Shown,
    Skipped,
}

impl From<open_pod_menu::Intro> for Intro {
    fn from(intro: open_pod_menu::Intro) -> Self {
        match intro {
            open_pod_menu::Intro::Shown => Self::Shown,
            open_pod_menu::Intro::Skipped => Self::Skipped,
        }
    }
}

impl From<Intro> for open_pod_menu::Intro {
    fn from(intro: Intro) -> Self {
        match intro {
            Intro::Shown => Self::Shown,
            Intro::Skipped => Self::Skipped,
        }
    }
}

/// The frame around the intro and the outros; OEM data, without 3dfx files, has none.
fn frame(data: &GameData<DirSource>) -> Result<Option<Still>> {
    match data.edition() {
        Edition::Oem => Ok(None),
        Edition::Retail => Ok(Some(data.load_still(FRAME)?)),
    }
}

fn backdrops(frame: Option<&Still>) -> Vec<&Bitmap> {
    frame.map(|still| &still.bitmap).into_iter().collect()
}

/// What the films need: the files, the speakers' film way and the language's sound track.
pub(crate) struct Cinema {
    data: GameData<DirSource>,
    /// `None` without a device: films run silent, on the wall clock.
    sound: Option<FilmSound>,
    track: usize,
}

/// The sound track speaking a language: the original's table lists English, French, German,
/// Italian, Spanish.
fn sound_track(language: Language) -> usize {
    match language {
        Language::English => 0,
        Language::French => 1,
        Language::German => 2,
        Language::Italian => 3,
        Language::Spanish => 4,
    }
}

impl Cinema {
    pub(crate) fn new(data: &GameData<DirSource>, speakers: &Speakers, language: Language) -> Self {
        Self {
            data: data.clone(),
            sound: speakers.on().then(|| speakers.film().clone()),
            track: sound_track(language),
        }
    }

    /// The start: the logo stretched over the screen, then the intro in its frame.
    pub(crate) fn start(
        &self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        pads: &mut Pads,
        intro: Intro,
    ) -> Result<Ending> {
        if self.play(
            rl,
            thread,
            pads,
            &[LOGO],
            Screening::new(Stage::Full, Close::AtOnce),
            &[],
        )? == Ending::Closed
            || intro == Intro::Skipped
        {
            return Ok(Ending::Over);
        }
        let frame = frame(&self.data)?;
        self.play(
            rl,
            thread,
            pads,
            &[INTRO, INTRO_CD],
            Screening::new(Stage::Framed, Close::Held),
            &backdrops(frame.as_ref()),
        )
    }

    /// A film the front end asked for.
    pub(crate) fn show(
        &self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        pads: &mut Pads,
        showing: Showing,
    ) -> Result<Ending> {
        let outro = match showing {
            Showing::Credits => return self.credits(rl, thread, pads),
            Showing::ChampionshipWon => WON,
            Showing::ChampionshipLost => LOST,
        };
        let frame = frame(&self.data)?;
        let screening = Screening::new(Stage::Framed, Close::AtOnce);
        let backdrops = backdrops(frame.as_ref());
        if self.play(rl, thread, pads, &[outro], screening, &backdrops)? == Ending::Closed {
            return Ok(Ending::Closed);
        }
        if showing == Showing::ChampionshipWon {
            return self.credits(rl, thread, pads);
        }
        Ok(Ending::Over)
    }

    /// The credits film once per page: the first page fills the screen, the later ones are columns
    /// over its left, as the 3dfx build leaves the first page standing beside them.
    fn credits(
        &self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        pads: &mut Pads,
    ) -> Result<Ending> {
        let pages = self.data.load_credit_pages()?;
        let bitmaps: Vec<&Bitmap> = pages.iter().filter_map(|p| p.bitmap.as_ref()).collect();
        let Some((first, later)) = bitmaps.split_first() else {
            return Ok(Ending::Over);
        };
        let mut shown = vec![vec![*first]];
        shown.extend(later.iter().map(|page| vec![*first, *page]));
        for backdrops in shown {
            let screening = Screening::new(Stage::Credits, Close::AtOnce);
            if self.play(rl, thread, pads, &[CREDITS], screening, &backdrops)? == Ending::Closed {
                return Ok(Ending::Closed);
            }
        }
        Ok(Ending::Over)
    }

    /// Plays the first of the films that opens, on its stage before the backdrops. One that
    /// cannot be played is left out (the original shows `NOINDEO.BBM` instead).
    fn play(
        &self,
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        pads: &mut Pads,
        names: &[&str],
        screening: Screening,
        backdrops: &[&Bitmap],
    ) -> Result<Ending> {
        let film = names.iter().find_map(|name| {
            let opened = self
                .data
                .film_path(name)
                .map_err(anyhow::Error::from)
                .and_then(|path| Ok(Film::open(&path, self.track, OUTPUT_RATE)?));
            opened
                .inspect_err(|error| log::warn!("film {name} not shown: {error:#}"))
                .ok()
        });
        let Some(mut film) = film else {
            return Ok(Ending::Over);
        };
        let mut screen = FilmScreen::upload(rl, thread, screening.stage, &film, backdrops)?;
        let sound = self.sound.as_ref().filter(|_| film.has_sound());
        if let Some(sound) = sound {
            sound.stop();
        }

        let start = Instant::now();
        let mut reel = Reel::default();
        let mut film_clock = Clock::default();
        let mut decoded_all = false;
        let mut skipped = false;
        let ending = loop {
            if rl.window_should_close() {
                break Ending::Closed;
            }
            // Escape or a pad's button ends the film a frame later: raylib clears a press only
            // when a frame ends, so the menus would see it too.
            if skipped {
                break Ending::Over;
            }
            pads.poll();
            skipped = rl.is_key_pressed(KeyboardKey::KEY_ESCAPE) || pads.any_pressed();

            let wall = start.elapsed().as_secs_f64() * f64::from(MILLISECONDS);
            let clock = film_clock.at(wall, sound.map(FilmSound::played_ms));
            while !decoded_all
                && (reel.wants(clock) || sound.is_some_and(|s| s.queued_ms() < SOUND_LEAD_MS))
            {
                match film.decode() {
                    Ok(Some(Decoded::Picture(picture))) => reel.push(picture),
                    Ok(Some(Decoded::Sound(frames))) => {
                        if let Some(sound) = sound {
                            sound.queue(&frames);
                        }
                    }
                    Ok(None) => decoded_all = true,
                    Err(error) => {
                        log::warn!("film cut short: {error}");
                        decoded_all = true;
                    }
                }
            }
            if let Some(picture) = reel.due(clock) {
                screen.show(&picture.rgba);
            }
            // With sound, the film ends when its sound has run out; silent, at the stream's end.
            let played = sound.map_or(clock >= film.milliseconds(), |s| s.queued_ms() == 0);
            if decoded_all && reel.is_empty() && played {
                break Ending::Over;
            }

            let mut d = rl.begin_drawing(thread);
            d.clear_background(Color::BLACK);
            let size = (d.get_screen_width() as f32, d.get_screen_height() as f32);
            screen.draw(&mut d, size);
        };
        if let Some(sound) = sound {
            sound.stop();
        }
        if ending == Ending::Over && screening.close == Close::Held {
            return Ok(hold(rl, thread, &mut film, &mut screen));
        }
        Ok(ending)
    }
}

/// The ended film's last frame but one, shown a while.
fn hold(
    rl: &mut RaylibHandle,
    thread: &RaylibThread,
    film: &mut Film,
    screen: &mut FilmScreen,
) -> Ending {
    match film.closing_picture() {
        Ok(Some(picture)) => screen.show(&picture.rgba),
        Ok(None) => {}
        Err(error) => log::warn!("film's last picture not held: {error}"),
    }
    let start = Instant::now();
    while start.elapsed() < HELD {
        if rl.window_should_close() {
            return Ending::Closed;
        }
        let mut d = rl.begin_drawing(thread);
        d.clear_background(Color::BLACK);
        let size = (d.get_screen_width() as f32, d.get_screen_height() as f32);
        screen.draw(&mut d, size);
    }
    Ending::Over
}

/// A film's pictures in GPU memory: its backdrops and the current picture, scaled with
/// filtering as the 3dfx build's are.
struct FilmScreen {
    stage: Stage,
    picture: Texture2D,
    film: Rect,
    backdrops: Vec<GpuTexture>,
    sprites: SpriteShader,
}

impl FilmScreen {
    fn upload(
        rl: &mut RaylibHandle,
        thread: &RaylibThread,
        stage: Stage,
        film: &Film,
        backdrops: &[&Bitmap],
    ) -> Result<Self> {
        let (width, height) = (film.width(), film.height());
        let blank = Image::gen_image_color(width as i32, height as i32, Color::BLACK);
        let picture = rl.load_texture_from_image(thread, &blank)?;
        picture.set_texture_filter(thread, TextureFilter::TEXTURE_FILTER_BILINEAR);
        let backdrops = backdrops
            .iter()
            .map(|bitmap| {
                Ok(GpuTexture::upload(
                    rl,
                    thread,
                    &image(bitmap),
                    Filtering::Bilinear,
                )?)
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            stage,
            picture,
            film: stage.film(width, height),
            backdrops,
            sprites: SpriteShader::load(rl, thread),
        })
    }

    fn show(&mut self, rgba: &[u8]) {
        if let Err(error) = self.picture.update_texture(rgba) {
            log::warn!("film picture not shown: {error}");
        }
    }

    /// The backdrops from the stage's corner, then the picture.
    fn draw(&mut self, d: &mut (impl RaylibDraw + RaylibShaderModeExt), screen: (f32, f32)) {
        let mut d = self.sprites.begin(d);
        let place = |texture: &Texture2D, rect: Rect| {
            let target = self.stage.on_screen(rect, screen);
            (
                Rectangle::new(0.0, 0.0, texture.width as f32, texture.height as f32),
                Rectangle::new(target.x, target.y, target.width, target.height),
            )
        };
        for backdrop in &self.backdrops {
            let raw = backdrop.raw();
            let rect = Rect {
                x: 0.0,
                y: 0.0,
                width: raw.width as f32,
                height: raw.height as f32,
            };
            let (source, target) = place(raw, rect);
            d.draw_texture_pro(raw, source, target, Vector2::zero(), 0.0, Color::WHITE);
        }
        let (source, target) = place(&self.picture, self.film);
        d.draw_texture_pro(
            &self.picture,
            source,
            target,
            Vector2::zero(),
            0.0,
            Color::WHITE,
        );
    }
}

fn image(bitmap: &Bitmap) -> RgbaImage {
    let mut image = RgbaImage::filled(bitmap.width, bitmap.height, [0; 4]);
    if bitmap.width > 0 {
        for (y, row) in bitmap.pixels.chunks_exact(bitmap.width).enumerate() {
            for (pixel, &[r, g, b]) in image.row_mut(y).iter_mut().zip(row) {
                *pixel = [r, g, b, OPAQUE];
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The track order is the original's table, not the dictionaries'.
    #[test]
    fn each_language_has_its_sound_track() {
        assert_eq!(sound_track(Language::Italian), 3);
        assert_eq!(sound_track(Language::Spanish), 4);
    }

    /// OEM data has no 3dfx files: the films play unframed.
    #[test]
    fn oem_films_have_no_frame() {
        let Some(dir) = std::env::var_os("OPEN_POD_OEM_DATA_DIR") else {
            eprintln!("OPEN_POD_OEM_DATA_DIR unset; skipping");
            return;
        };
        let data = GameData::new(DirSource::new(dir));
        assert!(frame(&data).unwrap().is_none());
    }
}
