// SPDX-License-Identifier: GPL-3.0-or-later
//! The port's display and look settings, which the graphics options' screens change (`graphics.rs`)
//! and the game applies. The original has none: its graphics button stays disabled.

/// How the window takes the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowMode {
    /// A window.
    #[default]
    Windowed,
    /// A window without borders over the whole monitor, at its size.
    Borderless,
    /// The monitor switched to the resolution.
    Exclusive,
}

/// A window or display size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Resolution {
    /// Pixels across.
    pub width: u32,
    /// Pixels down.
    pub height: u32,
}

impl Resolution {
    /// `width` × `height`.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Fits on a monitor of `monitor`'s size.
    fn fits(self, monitor: Self) -> bool {
        self.width <= monitor.width && self.height <= monitor.height
    }
}

/// The window's size at the first start.
pub(crate) const DEFAULT_RESOLUTION: Resolution = Resolution::new(1280, 800);

/// The common sizes offered, 4:3, 16:10 and 16:9.
const COMMON_RESOLUTIONS: [Resolution; 13] = [
    Resolution::new(640, 480),
    Resolution::new(800, 600),
    Resolution::new(1024, 768),
    Resolution::new(1280, 720),
    Resolution::new(1280, 800),
    Resolution::new(1366, 768),
    Resolution::new(1600, 900),
    Resolution::new(1680, 1050),
    Resolution::new(1920, 1080),
    Resolution::new(1920, 1200),
    Resolution::new(2560, 1440),
    Resolution::new(2560, 1600),
    Resolution::new(3840, 2160),
];

/// The sizes offered on a monitor: the common ones that fit, and its own.
#[must_use]
pub fn resolutions(monitor: Resolution) -> Vec<Resolution> {
    let mut sizes: Vec<_> = COMMON_RESOLUTIONS
        .into_iter()
        .filter(|size| size.fits(monitor))
        .collect();
    if !sizes.contains(&monitor) {
        sizes.push(monitor);
        sizes.sort();
    }
    sizes
}

/// Waiting for the display's refresh.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VSync {
    /// Each frame waits for the refresh.
    #[default]
    On,
    /// Frames go out at once.
    Off,
}

/// No frame limit, in Hz.
const NO_LIMIT: u32 = 0;

/// The most frames a second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameRate {
    /// 60 Hz.
    #[default]
    Hz60,
    /// 120 Hz.
    Hz120,
    /// 240 Hz.
    Hz240,
    /// No limit.
    Unlimited,
}

impl FrameRate {
    /// Every rate, in the cycle's order.
    pub const ALL: [Self; 4] = [Self::Hz60, Self::Hz120, Self::Hz240, Self::Unlimited];

    /// Frames a second; 0 for none, as raylib's `set_target_fps` and the settings file take it.
    #[must_use]
    pub const fn hz(self) -> u32 {
        match self {
            Self::Hz60 => 60,
            Self::Hz120 => 120,
            Self::Hz240 => 240,
            Self::Unlimited => NO_LIMIT,
        }
    }

    /// The rate of `hz` frames a second, if offered.
    #[must_use]
    pub fn from_hz(hz: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|rate| rate.hz() == hz)
    }
}

/// Which assets and renderer the races take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// PODMMX's: BL3/BV3, the software renderer's look.
    Software,
    /// PODX3DFX's: BL4/BV4, Glide's look.
    Voodoo,
    /// Both groups, each part from the richer one, Glide's look with the extended sky.
    #[default]
    Optimized,
}

impl Style {
    /// Every style, in the cycle's order.
    pub const ALL: [Self; 3] = [Self::Software, Self::Voodoo, Self::Optimized];
}

/// Whether an asset group (BL3/BV3 or BL4/BV4) is complete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Assets {
    /// Every track and car.
    #[default]
    Complete,
    /// Some missing.
    Incomplete,
}

/// The asset groups found, which decide the styles offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssetGroups {
    /// BL3 tracks and BV3 cars.
    pub software: Assets,
    /// BL4 tracks and BV4 cars.
    pub voodoo: Assets,
}

impl AssetGroups {
    /// The styles these groups allow, in the cycle's order.
    #[must_use]
    pub fn styles(self) -> Vec<Style> {
        Style::ALL
            .into_iter()
            .filter(|style| match style {
                Style::Software => self.software == Assets::Complete,
                Style::Voodoo => self.voodoo == Assets::Complete,
                Style::Optimized => {
                    self.software == Assets::Complete && self.voodoo == Assets::Complete
                }
            })
            .collect()
    }

    /// `style` if allowed, else the richest allowed: Optimized, 3dfx, Software.
    #[must_use]
    pub fn fit(self, style: Style) -> Style {
        let styles = self.styles();
        if styles.contains(&style) {
            return style;
        }
        styles.last().copied().unwrap_or(style)
    }
}

/// What the car choice shows of a car.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarView {
    /// The car's image.
    Portrait,
    /// Its model, turning.
    #[default]
    Model,
}

/// How the 3-D pictures' edges are smoothed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Antialiasing {
    /// Hard edges, as the original's.
    Off,
    /// Fast approximate antialiasing: the finished picture's edges blended, cheap on any GPU.
    #[default]
    Fxaa,
    /// Multisampling, 4 samples a pixel: the finest, and the dearest.
    Msaa4,
}

impl Antialiasing {
    /// Every mode, in the cycle's order.
    pub const ALL: [Self; 3] = [Self::Off, Self::Fxaa, Self::Msaa4];
}

/// The graphics options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsSettings {
    /// Window or fullscreen.
    pub window: WindowMode,
    /// The window's size; the display mode's when exclusive.
    pub resolution: Resolution,
    /// Waiting for the refresh.
    pub vsync: VSync,
    /// The frame limit.
    pub frame_rate: FrameRate,
    /// The races' assets and look.
    pub style: Style,
    /// The car choice's image.
    pub cars: CarView,
    /// The 3-D pictures' edges.
    pub antialiasing: Antialiasing,
}

impl GraphicsSettings {
    /// The first start's on a monitor of `monitor`'s size: borderless at its size, V-Sync
    /// pacing the frames, no limit. A monitor of no size (unknown) keeps the window's.
    #[must_use]
    pub fn for_monitor(monitor: Resolution) -> Self {
        let resolution = if monitor.width > 0 && monitor.height > 0 {
            monitor
        } else {
            DEFAULT_RESOLUTION
        };
        Self {
            window: WindowMode::Borderless,
            resolution,
            vsync: VSync::On,
            frame_rate: FrameRate::Unlimited,
            ..Self::default()
        }
    }
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            window: WindowMode::default(),
            resolution: DEFAULT_RESOLUTION,
            vsync: VSync::default(),
            frame_rate: FrameRate::default(),
            style: Style::default(),
            cars: CarView::default(),
            antialiasing: Antialiasing::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first start fills the monitor: borderless at its size (exclusive's mode change
    /// turns Windows' HDR off), V-Sync, no limit; a monitor of no size keeps the window's.
    #[test]
    fn the_first_start_fills_the_monitor() {
        let monitor = Resolution::new(2560, 1600);
        let settings = GraphicsSettings::for_monitor(monitor);
        assert_eq!(settings.window, WindowMode::Borderless);
        assert_eq!(settings.resolution, monitor);
        assert_eq!(settings.vsync, VSync::On);
        assert_eq!(settings.frame_rate, FrameRate::Unlimited);
        assert_eq!(
            GraphicsSettings::for_monitor(Resolution::new(0, 0)).resolution,
            DEFAULT_RESOLUTION
        );
    }

    /// The common sizes that fit, the monitor's own added in order.
    #[test]
    fn a_monitor_offers_the_sizes_that_fit_and_its_own() {
        let sizes = resolutions(Resolution::new(1440, 900));
        assert_eq!(sizes.first(), Some(&Resolution::new(640, 480)));
        assert_eq!(
            sizes[sizes.len() - 2..],
            [Resolution::new(1366, 768), Resolution::new(1440, 900)]
        );
        assert!(!sizes.contains(&Resolution::new(1600, 900)));
        assert_eq!(resolutions(Resolution::new(1920, 1080)).len(), 9);
    }

    /// Optimized needs both groups; a missing style falls to the richest one left.
    #[test]
    fn the_styles_follow_the_assets() {
        let both = AssetGroups::default();
        assert_eq!(both.styles(), Style::ALL);
        let voodoo = AssetGroups {
            software: Assets::Incomplete,
            voodoo: Assets::Complete,
        };
        assert_eq!(voodoo.styles(), [Style::Voodoo]);
        assert_eq!(voodoo.fit(Style::Optimized), Style::Voodoo);
        let software = AssetGroups {
            software: Assets::Complete,
            voodoo: Assets::Incomplete,
        };
        assert_eq!(software.fit(Style::Voodoo), Style::Software);
        assert_eq!(both.fit(Style::Software), Style::Software);
    }

    #[test]
    fn frame_rates_by_hz() {
        assert_eq!(FrameRate::from_hz(120), Some(FrameRate::Hz120));
        assert_eq!(FrameRate::from_hz(90), None);
        assert_eq!(FrameRate::from_hz(0), Some(FrameRate::Unlimited));
    }
}
