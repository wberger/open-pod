// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a film goes on screen: PODX3DFX's draw modes. Each mode is a stage of its own size, scaled
//! to the screen as the 3dfx build scales it to `grSstScreenWidth` × `grSstScreenHeight`.
//!
//! ```text
//!  Full 640×480         Framed 512×384           Credits 640×480
//! ┌────────────┐       ┌──────────────┐         ┌──────┬──────────┐
//! │            │       │ PLAK3DFX.BBM │         │ page │ (320,60) │
//! │    film    │       │   ┌──────┐   │         │      │  ┌────┐  │
//! │ stretched  │       │   │ film │   │         │      │  │film│  │
//! │            │       │   └──────┘   │         │      │  └────┘  │
//! └────────────┘       └──────────────┘         └──────┴──────────┘
//! ```

/// A rectangle on a stage, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// How a film is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Stretched over the screen (mode 1): the logo.
    Full,
    /// Centred in the frame picture (mode 2): the intro and the championship outros.
    Framed,
    /// Right of the credits page (mode 3).
    Credits,
}

/// The frame picture's size: films are centred in it.
const FRAME_SIZE: (f32, f32) = (512.0, 384.0);
const SCREEN_SIZE: (f32, f32) = (640.0, 480.0);
/// The credits film's corner.
const CREDITS_FILM: (f32, f32) = (320.0, 60.0);

impl Stage {
    /// Its size in pixels.
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Framed => FRAME_SIZE,
            Self::Full | Self::Credits => SCREEN_SIZE,
        }
    }

    /// Where a film of this size goes.
    pub fn film(self, width: usize, height: usize) -> Rect {
        let (width, height) = (width as f32, height as f32);
        let (stage_width, stage_height) = self.size();
        match self {
            Self::Full => Rect {
                x: 0.0,
                y: 0.0,
                width: stage_width,
                height: stage_height,
            },
            Self::Framed => Rect {
                x: (stage_width - width) / 2.0,
                y: (stage_height - height) / 2.0,
                width,
                height,
            },
            Self::Credits => Rect {
                x: CREDITS_FILM.0,
                y: CREDITS_FILM.1,
                width,
                height,
            },
        }
    }

    /// A rectangle of the stage on a screen of `(width, height)` pixels: the stage scaled to fit
    /// and centred, as the menus' 640×480.
    pub fn on_screen(self, rect: Rect, screen: (f32, f32)) -> Rect {
        let (stage_width, stage_height) = self.size();
        let scale = (screen.0 / stage_width).min(screen.1 / stage_height);
        let left = (screen.0 - stage_width * scale) / 2.0;
        let top = (screen.1 - stage_height * scale) / 2.0;
        Rect {
            x: left + rect.x * scale,
            y: top + rect.y * scale,
            width: rect.width * scale,
            height: rect.height * scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The intro (320×208) sits in the frame's hole; on a 1024×768 screen it doubles.
    #[test]
    fn a_framed_film_is_centred_in_the_frame() {
        let film = Stage::Framed.film(320, 208);
        assert_eq!(
            film,
            Rect {
                x: 96.0,
                y: 88.0,
                width: 320.0,
                height: 208.0,
            }
        );
        assert_eq!(
            Stage::Framed.on_screen(film, (1024.0, 768.0)),
            Rect {
                x: 192.0,
                y: 176.0,
                width: 640.0,
                height: 416.0,
            }
        );
    }

    /// A wide window gets bars left and right; the logo fills the rest.
    #[test]
    fn a_full_film_fills_the_four_by_three_area() {
        let film = Stage::Full.film(640, 480);
        assert_eq!(
            Stage::Full.on_screen(film, (1000.0, 600.0)),
            Rect {
                x: 100.0,
                y: 0.0,
                width: 800.0,
                height: 600.0,
            }
        );
    }

    #[test]
    fn the_credits_film_sits_right_of_the_page() {
        let film = Stage::Credits.film(280, 180);
        assert_eq!((film.x, film.y), (320.0, 60.0));
    }
}
