// SPDX-License-Identifier: GPL-3.0-or-later
//! The graphics options' display settings on the window: mode, size, V-Sync, frame limit, and
//! for the drawing the render size and antialiasing. The
//! command line's `--no-vsync` and `--fps` win over them.
//!
//! ```text
//!  windowed ──resize──▶ windowed       any ──leave the old mode──▶ enter the new one
//!  borderless: the monitor's size      exclusive: the window resized, then fullscreen
//! ```

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use open_pod_menu::{Antialiasing, GraphicsSettings, Resolution, VSync, WindowMode};
use open_pod_physics::FrameSnap;
use raylib::prelude::*;

use crate::cli::Cli;

/// Microseconds in a second.
const MICROS_PER_SECOND: u64 = 1_000_000;

/// The refresh interval the frames are shown on, in microseconds; [`OFF_THE_REFRESH`] without
/// V-Sync or a known refresh rate. As the swap interval it mirrors, it holds for the window.
static REFRESH_MICROS: AtomicU64 = AtomicU64::new(OFF_THE_REFRESH);
const OFF_THE_REFRESH: u64 = 0;

/// The size the race is drawn in, packed as `width << 32 | height`; [`WINDOW_SIZE`] to follow
/// the window. Borderless takes the resolution option, scaled up to the monitor.
static RENDER_SIZE: AtomicU64 = AtomicU64::new(WINDOW_SIZE);
const WINDOW_SIZE: u64 = 0;

/// The antialiasing the race is drawn with, as its [`Antialiasing`]'s place in `ALL`.
static ANTIALIASING: AtomicU8 = AtomicU8::new(0);

/// The antialiasing the race is drawn with.
pub(crate) fn antialiasing() -> open_pod_render::Antialiasing {
    let index = usize::from(ANTIALIASING.load(Ordering::Relaxed));
    match Antialiasing::ALL.get(index).copied().unwrap_or_default() {
        Antialiasing::Off => open_pod_render::Antialiasing::Off,
        Antialiasing::Fxaa => open_pod_render::Antialiasing::Fxaa,
        Antialiasing::Msaa4 => open_pod_render::Antialiasing::Msaa4,
    }
}

/// The size the race is drawn in, for a `window` of this size.
pub(crate) fn render_size(window: (i32, i32)) -> (i32, i32) {
    match RENDER_SIZE.load(Ordering::Relaxed) {
        WINDOW_SIZE => window,
        packed => ((packed >> 32) as i32, packed as u32 as i32),
    }
}

/// Delta-time snapping for a race's frames, while they are shown on the refresh.
pub(crate) fn frame_snap() -> Option<FrameSnap> {
    match REFRESH_MICROS.load(Ordering::Relaxed) {
        OFF_THE_REFRESH => None,
        micros => Some(FrameSnap::new(micros)),
    }
}

/// A step from one window state to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    LeaveFullscreen,
    LeaveBorderless,
    Resize(Resolution),
    EnterFullscreen,
    EnterBorderless,
}

/// The steps from the window as it stands to the one wanted.
fn steps(from: (WindowMode, Resolution), to: (WindowMode, Resolution)) -> Vec<Step> {
    if from == to || (from.0 == WindowMode::Borderless && to.0 == WindowMode::Borderless) {
        return Vec::new();
    }
    let mut steps = Vec::new();
    match from.0 {
        WindowMode::Exclusive => steps.push(Step::LeaveFullscreen),
        WindowMode::Borderless => steps.push(Step::LeaveBorderless),
        WindowMode::Windowed => {}
    }
    match to.0 {
        WindowMode::Windowed => steps.push(Step::Resize(to.1)),
        WindowMode::Borderless => steps.push(Step::EnterBorderless),
        WindowMode::Exclusive => steps.extend([Step::Resize(to.1), Step::EnterFullscreen]),
    }
    steps
}

/// The window as last set, and what the command line forces.
pub(crate) struct Display {
    window: (WindowMode, Resolution),
    applied: Option<GraphicsSettings>,
    vsync: Option<VSync>,
    fps: Option<u32>,
    /// Where the window was before borderless.
    #[cfg(windows)]
    windowed_at: Vector2,
}

impl Display {
    /// The window as built: windowed at `size`.
    pub(crate) fn new(cli: &Cli, size: Resolution) -> Self {
        Self {
            window: (WindowMode::Windowed, size),
            applied: None,
            vsync: cli.no_vsync.then_some(VSync::Off),
            fps: (cli.fps > 0).then_some(cli.fps),
            #[cfg(windows)]
            windowed_at: Vector2::default(),
        }
    }

    // Windows: raylib's borderless gives the window the monitor (GLFW's fullscreen), which the
    // driver runs exclusive, turning HDR off for good. An undecorated window over the monitor
    // stays the desktop's, when larger than it (`OVERHANG`).

    #[cfg(windows)]
    fn enter_borderless(&mut self, rl: &mut RaylibHandle) {
        self.windowed_at = rl.get_window_position();
        rl.set_window_state(undecorated());
        let monitors: Vec<Area> = (0..get_monitor_count()).map(Area::of_monitor).collect();
        let window = borderless(Area::of_monitor(get_current_monitor()), &monitors);
        rl.set_window_position(window.x, window.y);
        rl.set_window_size(window.width, window.height);
    }

    #[cfg(windows)]
    fn leave_borderless(&mut self, rl: &mut RaylibHandle) {
        rl.clear_window_state(undecorated());
        rl.set_window_position(self.windowed_at.x as i32, self.windowed_at.y as i32);
    }

    #[cfg(not(windows))]
    #[expect(clippy::unused_self, reason = "Windows' keeps the window's place")]
    fn enter_borderless(&mut self, rl: &mut RaylibHandle) {
        rl.toggle_borderless_windowed();
    }

    #[cfg(not(windows))]
    #[expect(clippy::unused_self, reason = "Windows' keeps the window's place")]
    fn leave_borderless(&mut self, rl: &mut RaylibHandle) {
        rl.toggle_borderless_windowed();
    }

    /// Brings the window to `settings` where it differs.
    pub(crate) fn apply(&mut self, rl: &mut RaylibHandle, settings: &GraphicsSettings) {
        if self.applied.as_ref() == Some(settings) {
            return;
        }
        let wanted = (settings.window, settings.resolution);
        for step in steps(self.window, wanted) {
            match step {
                Step::LeaveFullscreen | Step::EnterFullscreen => rl.toggle_fullscreen(),
                Step::EnterBorderless => self.enter_borderless(rl),
                Step::LeaveBorderless => self.leave_borderless(rl),
                Step::Resize(Resolution { width, height }) => {
                    rl.set_window_size(width as i32, height as i32);
                }
            }
        }
        self.window = wanted;
        let render_size = match settings.window {
            WindowMode::Borderless => match settings.resolution {
                Resolution { width, height } if width > 0 && height > 0 => {
                    u64::from(width) << 32 | u64::from(height)
                }
                _ => WINDOW_SIZE,
            },
            WindowMode::Windowed | WindowMode::Exclusive => WINDOW_SIZE,
        };
        RENDER_SIZE.store(render_size, Ordering::Relaxed);
        let antialiasing = Antialiasing::ALL
            .iter()
            .position(|&a| a == settings.antialiasing);
        ANTIALIASING.store(antialiasing.unwrap_or(0) as u8, Ordering::Relaxed);

        let hint = WindowState::default().set_vsync_hint(true);
        let vsync = self.vsync.unwrap_or(settings.vsync);
        match vsync {
            VSync::On => rl.set_window_state(hint),
            VSync::Off => rl.clear_window_state(hint),
        }
        let limit = self.fps.unwrap_or(settings.frame_rate.hz());
        let refresh = get_monitor_refresh_rate(get_current_monitor()).max(0) as u32;
        let pacing = pacing(vsync, limit, refresh);
        // Always: raylib sets it only when V-Sync or fullscreen change, so a limit's interval
        // (4 at 60 on 240 Hz) would stay after the limit is gone.
        glfw::swap_interval(pacing.interval);
        rl.set_target_fps(pacing.limiter);
        let refresh_micros = match (pacing.interval, refresh) {
            (0, _) | (_, 0) => OFF_THE_REFRESH,
            _ => MICROS_PER_SECOND / u64::from(refresh),
        };
        REFRESH_MICROS.store(refresh_micros, Ordering::Relaxed);
        self.applied = Some(*settings);
    }
}

#[cfg(windows)]
fn undecorated() -> WindowState {
    WindowState::default().set_window_undecorated(true)
}

/// How far the borderless window reaches over the monitor's edge, in pixels: a driver may run
/// an OpenGL window of exactly the monitor's size exclusive (HDR off, or wrong colours).
#[cfg(any(windows, test))]
const OVERHANG: i32 = 2;

/// A monitor's or window's place on the desktop, in pixels.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[cfg(any(windows, test))]
impl Area {
    #[cfg(windows)]
    fn of_monitor(monitor: i32) -> Self {
        let at = get_monitor_position(monitor);
        Self {
            x: at.x as i32,
            y: at.y as i32,
            width: get_monitor_width(monitor),
            height: get_monitor_height(monitor),
        }
    }

    fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

/// The borderless window over `monitor`, one of `monitors`: [`OVERHANG`] taller, or wider where
/// only that keeps it off the monitor below.
#[cfg(any(windows, test))]
fn borderless(monitor: Area, monitors: &[Area]) -> Area {
    let taller = Area {
        height: monitor.height + OVERHANG,
        ..monitor
    };
    let wider = Area {
        width: monitor.width + OVERHANG,
        ..monitor
    };
    let free = |window: &Area| {
        monitors
            .iter()
            .all(|&other| other == monitor || !window.overlaps(other))
    };
    [taller, wider].into_iter().find(free).unwrap_or(taller)
}

/// raylib's limiter off.
const NO_LIMITER: u32 = 0;

/// How the frames are paced: each shown for `interval` refreshes (0: V-Sync off), and raylib's
/// limiter (in frames a second; [`NO_LIMITER`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pacing {
    interval: u32,
    limiter: u32,
}

/// With several refreshes a frame, raylib's limiter runs this much faster than the limit (in
/// 1/x): a net should the driver take the interval for 1 (Wayland), never waiting where the
/// refresh paces.
const NET_MARGIN: u32 = 20;

/// How far a refresh rate may be from a multiple of the limit, in Hz: rates are whole numbers,
/// 59.94 Hz may read 59.
const REFRESH_SLACK: u32 = 1;

/// The pacing of a frame `limit` (0: none) on a display of `refresh` Hz (0: unknown). With
/// V-Sync, the refresh paces the frames wherever it can, exactly: raylib's limiter sleeps,
/// overshooting about 0.5 ms on Windows (240 at 240 Hz gave 209 fps), and out of step with the
/// refresh (60 at 240 Hz: frames shown 3, 4 or 5 refreshes, a stutter).
fn pacing(vsync: VSync, limit: u32, refresh: u32) -> Pacing {
    let paced = |interval| Pacing {
        interval,
        limiter: NO_LIMITER,
    };
    let limited = |interval| Pacing {
        interval,
        limiter: limit,
    };
    match vsync {
        VSync::Off => limited(0),
        VSync::On if limit == 0 => paced(1),
        VSync::On if refresh == 0 => limited(1),
        VSync::On if limit >= refresh => paced(1),
        VSync::On => {
            // The nearest whole number of refreshes a frame.
            let interval = (refresh + limit / 2) / limit;
            if (interval * limit).abs_diff(refresh) <= REFRESH_SLACK {
                Pacing {
                    interval,
                    limiter: limit + limit.div_ceil(NET_MARGIN),
                }
            } else {
                limited(1)
            }
        }
    }
}

/// GLFW's swap interval, which raylib sets only to 0 or 1.
#[allow(unsafe_code)]
mod glfw {
    use std::ffi::c_int;

    unsafe extern "C" {
        fn glfwSwapInterval(interval: c_int);
    }

    /// Shows each frame for `refreshes` refreshes. Called on the main thread, which holds the
    /// window's OpenGL context, after raylib's own calls (fullscreen, V-Sync) reset it.
    pub(super) fn swap_interval(refreshes: u32) {
        let refreshes = c_int::try_from(refreshes).unwrap_or(1);
        // SAFETY: GLFW is initialised and the window's context current on this thread from
        // raylib's `InitWindow` on; the call only sets the context's swap interval.
        unsafe { glfwSwapInterval(refreshes) }
    }
}

/// The monitor the window is on, in pixels.
pub(crate) fn monitor() -> Resolution {
    let monitor = get_current_monitor();
    Resolution::new(
        get_monitor_width(monitor).max(0) as u32,
        get_monitor_height(monitor).max(0) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With V-Sync, the refresh paces the frames wherever it can: the limiter's sleep
    /// overshoots (240 Hz limited at 240 ran at 209 fps) and is not in step with the refresh
    /// (60 at 240 Hz shown for 3, 4 or 5 refreshes: stutter). A limit dividing the refresh
    /// shows each frame for as many refreshes; another limit, or no V-Sync, takes the limiter.
    #[test]
    fn v_sync_paces_wherever_the_refresh_can() {
        let limited = |interval, limiter| Pacing { interval, limiter };
        let paced = |interval| limited(interval, NO_LIMITER);
        assert_eq!(pacing(VSync::On, 240, 240), paced(1));
        assert_eq!(pacing(VSync::On, 240, 144), paced(1));
        assert_eq!(pacing(VSync::On, 0, 240), paced(1));
        assert_eq!(pacing(VSync::On, 60, 60), paced(1));
        // Several refreshes a frame, the limiter a little faster as a net, should a driver
        // (Wayland's) take the interval for 1: it never waits where the refresh paces.
        assert_eq!(pacing(VSync::On, 60, 240), limited(4, 63));
        assert_eq!(
            pacing(VSync::On, 60, 239),
            limited(4, 63),
            "a refresh rounded down"
        );
        assert_eq!(pacing(VSync::On, 120, 240), limited(2, 126));

        assert_eq!(pacing(VSync::On, 60, 144), limited(1, 60));
        assert_eq!(
            pacing(VSync::On, 240, 0),
            limited(1, 240),
            "refresh unknown"
        );
        assert_eq!(pacing(VSync::Off, 60, 240), limited(0, 60));
    }

    /// The borderless window covers the monitor but never matches its size, and shows on no
    /// other monitor where one side is free.
    #[test]
    fn borderless_is_larger_than_the_monitor() {
        let at = |x, y| Area {
            x,
            y,
            width: 1920,
            height: 1080,
        };
        let main = at(0, 0);
        let (right, below) = (at(1920, 0), at(0, 1080));
        let taller = Area {
            height: 1082,
            ..main
        };
        let wider = Area {
            width: 1922,
            ..main
        };

        assert_eq!(borderless(main, &[main]), taller);
        assert_eq!(borderless(main, &[main, right]), taller);
        assert_eq!(borderless(main, &[main, below]), wider);
        assert_eq!(borderless(main, &[main, right, below]), taller, "none free");

        let left = at(-1920, 0);
        assert_eq!(
            borderless(left, &[main, left]),
            Area {
                height: 1082,
                ..left
            }
        );
    }

    const SMALL: Resolution = Resolution::new(1280, 800);
    const LARGE: Resolution = Resolution::new(1920, 1080);

    /// A window resizes; exclusive leaves and enters fullscreen around a new size; borderless
    /// keeps the monitor's size whatever the resolution.
    #[test]
    fn the_steps_leave_the_old_mode_and_enter_the_new() {
        let windowed = |size| (WindowMode::Windowed, size);
        let exclusive = |size| (WindowMode::Exclusive, size);
        let borderless = |size| (WindowMode::Borderless, size);
        assert_eq!(steps(windowed(SMALL), windowed(SMALL)), []);
        assert_eq!(
            steps(windowed(SMALL), windowed(LARGE)),
            [Step::Resize(LARGE)]
        );
        assert_eq!(
            steps(exclusive(SMALL), exclusive(LARGE)),
            [
                Step::LeaveFullscreen,
                Step::Resize(LARGE),
                Step::EnterFullscreen
            ]
        );
        assert_eq!(
            steps(borderless(SMALL), windowed(SMALL)),
            [Step::LeaveBorderless, Step::Resize(SMALL)]
        );
        assert_eq!(steps(borderless(SMALL), borderless(LARGE)), []);
        assert_eq!(
            steps(windowed(SMALL), borderless(SMALL)),
            [Step::EnterBorderless]
        );
    }
}
