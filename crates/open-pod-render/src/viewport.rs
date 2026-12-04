// SPDX-License-Identifier: GPL-3.0-or-later
//! The race's views on the screen: one, or split screen's two.
//!
//! ```text
//!  Horizontal (the original's)     Vertical
//!  ┌──────────────────┐            ┌────────┬────────┐
//!  │     player 1     │            │        │        │
//!  ├──────────────────┤            │   1    │   2    │
//!  │     player 2     │            │        │        │
//!  └──────────────────┘            └────────┴────────┘
//! ```
//!
//! A view keeps the full screen's scale and shows a crop of its picture: a top / bottom view sees
//! less height, a side-by-side view less width. A fixed view angle would stretch a wide view to
//! some 150° across at 16:9.

use open_pod_frame::{ScreenLayout, Split};
use raylib::ffi;
use raylib::prelude::*;

/// A view's rectangle on the screen, in pixels, y down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: i32,
    /// Height.
    pub height: i32,
}

impl Viewport {
    /// The whole screen.
    #[must_use]
    pub const fn full((width, height): (i32, i32)) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    /// Its size.
    #[must_use]
    pub const fn size(self) -> (i32, i32) {
        (self.width, self.height)
    }

    /// The vertical view angle that keeps the full screen's scale: `fov` is the screen's.
    #[must_use]
    pub fn fov_degrees(self, fov: f32, screen_height: i32) -> f32 {
        let share = self.height as f32 / screen_height.max(1) as f32;
        2.0 * ((fov / 2.0).to_radians().tan() * share).atan().to_degrees()
    }

    /// Draws 3-D from here on into the view: call inside the 3-D mode, before drawing. Its
    /// camera's `fovy` is the view's ([`Self::fov_degrees`]).
    pub fn project(self, camera: &Camera3D, screen_height: i32) {
        let aspect = self.width as f32 / self.height.max(1) as f32;
        self.project_squeezed(camera, aspect, screen_height);
    }

    /// As [`Self::project`], but the frustum's sides as for a view of `aspect` (width over height):
    /// a picture squeezed into the view, as the original projects with a view's own width and
    /// height.
    pub fn project_squeezed(self, camera: &Camera3D, aspect: f32, screen_height: i32) {
        #[allow(unsafe_code)]
        // SAFETY: rlgl state calls on the window's thread, inside raylib's drawing.
        unsafe {
            // The clip distances raylib's own 3-D mode projects with.
            let (near, far) = (ffi::rlGetCullDistanceNear(), ffi::rlGetCullDistanceFar());
            let top = near * (f64::from(camera.fovy) / 2.0).to_radians().tan();
            let right = top * f64::from(aspect);
            ffi::rlDrawRenderBatchActive();
            ffi::rlViewport(
                self.x,
                screen_height - self.y - self.height,
                self.width,
                self.height,
            );
            ffi::rlMatrixMode(ffi::RL_PROJECTION as i32);
            ffi::rlLoadIdentity();
            ffi::rlFrustum(-right, right, -top, top, near, far);
            ffi::rlMatrixMode(ffi::RL_MODELVIEW as i32);
        }
    }

    /// Back to the whole screen: call after the 3-D mode has ended.
    pub fn restore(screen: (i32, i32)) {
        #[allow(unsafe_code)]
        // SAFETY: as in `project`.
        unsafe {
            ffi::rlDrawRenderBatchActive();
            ffi::rlViewport(0, 0, screen.0, screen.1);
        }
    }

    /// The 2-D camera that draws view coordinates into the view.
    #[must_use]
    pub fn camera_2d(self) -> Camera2D {
        Camera2D {
            offset: Vector2::new(self.x as f32, self.y as f32),
            target: Vector2::zero(),
            rotation: 0.0,
            zoom: 1.0,
        }
    }
}

/// The views of a layout on a screen of this size: the whole screen for one; for two, split
/// as the layout says, player 1 top or left.
#[must_use]
pub fn views(layout: ScreenLayout, (width, height): (i32, i32)) -> Vec<Viewport> {
    let ScreenLayout::Split(split) = layout else {
        return vec![Viewport::full((width, height))];
    };
    match split {
        Split::Horizontal => {
            let top = height / 2;
            vec![
                Viewport {
                    x: 0,
                    y: 0,
                    width,
                    height: top,
                },
                Viewport {
                    x: 0,
                    y: top,
                    width,
                    height: height - top,
                },
            ]
        }
        Split::Vertical => {
            let left = width / 2;
            vec![
                Viewport {
                    x: 0,
                    y: 0,
                    width: left,
                    height,
                },
                Viewport {
                    x: left,
                    y: 0,
                    width: width - left,
                    height,
                },
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_player_has_the_screen() {
        assert_eq!(
            views(ScreenLayout::Single, (1280, 800)),
            [Viewport::full((1280, 800))]
        );
    }

    #[test]
    fn two_players_split_the_screen() {
        let [top, bottom] = views(ScreenLayout::Split(Split::Horizontal), (1280, 801))[..] else {
            panic!("two views");
        };
        assert_eq!((top.y, top.height, top.width), (0, 400, 1280));
        assert_eq!((bottom.y, bottom.height), (400, 401));

        let [left, right] = views(ScreenLayout::Split(Split::Vertical), (1281, 800))[..] else {
            panic!("two views");
        };
        assert_eq!((left.x, left.width, left.height), (0, 640, 800));
        assert_eq!((right.x, right.width), (640, 641));
    }

    /// A view keeps the screen's scale: half the height, the tangent of half the angle halves.
    #[test]
    fn a_view_crops_the_screens_picture() {
        let full = Viewport::full((1280, 800));
        assert!((full.fov_degrees(90.0, 800) - 90.0).abs() < 1e-4);
        let half = views(ScreenLayout::Split(Split::Horizontal), (1280, 800))[0];
        let fov = half.fov_degrees(90.0, 800);
        assert!(((fov / 2.0).to_radians().tan() - 0.5).abs() < 1e-5, "{fov}");
        let side = views(ScreenLayout::Split(Split::Vertical), (1280, 800))[0];
        assert!((side.fov_degrees(90.0, 800) - 90.0).abs() < 1e-4);
    }
}
