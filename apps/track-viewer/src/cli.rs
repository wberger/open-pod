// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use open_pod_formats::AssetVariant;
use open_pod_formats::track::TrackDirection;
use open_pod_mesh::light::RenderProfile;
use open_pod_mesh::sky::SkyStyle;

/// Interactive 3-D viewer for the POD tracks.
#[derive(Debug, Parser)]
#[command(version, about)]
pub(crate) struct Cli {
    // Plain help string instead of a doc comment: clap prints it verbatim, so no Markdown.
    #[arg(
        long,
        value_name = "DIR",
        help = "The game's DATA directory [default: $OPEN_POD_DATA_DIR, else DATA beside the program or in the current directory]"
    )]
    pub(crate) data: Option<PathBuf>,

    /// Track to show first, by file name (e.g. ALDERON).
    #[arg(long, value_name = "NAME")]
    pub(crate) track: Option<String>,

    /// Asset set: software renderer (BL3, 8-bit) or 3dfx (BL4, 16-bit).
    #[arg(long, value_enum, default_value_t = Variant::Bl3)]
    pub(crate) variant: Variant,

    /// Renderer to imitate: PODMMX or the 3dfx build. Default: mmx for bl3, 3dfx for bl4.
    #[arg(long, value_enum)]
    pub(crate) profile: Option<Profile>,

    /// Sky: as in the game, or extended to the horizon without its hard borders.
    #[arg(long, value_enum, default_value_t = Sky::Original)]
    pub(crate) sky: Sky,

    /// Start with the reverse ("mirror") direction.
    #[arg(long)]
    pub(crate) reverse: bool,

    /// Start with the top view instead of the starting grid.
    #[arg(long)]
    pub(crate) overview: bool,

    /// Render a single frame into this PNG file and exit.
    #[arg(long, value_name = "FILE")]
    pub(crate) screenshot: Option<PathBuf>,
}

impl Cli {
    /// The direction to start with.
    pub(crate) fn direction(&self) -> TrackDirection {
        if self.reverse {
            TrackDirection::Mirrored
        } else {
            TrackDirection::Forward
        }
    }

    /// The render profile to start with.
    pub(crate) fn profile(&self) -> RenderProfile {
        match (self.profile, self.variant) {
            (Some(Profile::Mmx), _) | (None, Variant::Bl3) => RenderProfile::Software,
            (Some(Profile::Glide), _) | (None, Variant::Bl4) => RenderProfile::Glide,
        }
    }
}

/// Command-line spelling of [`RenderProfile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Profile {
    /// The software renderer, PODMMX.EXE.
    Mmx,
    /// The 3dfx renderer, PODX3DFX.EXE.
    #[value(name = "3dfx")]
    Glide,
}

/// Command-line spelling of [`SkyStyle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Sky {
    /// As the game draws it.
    Original,
    /// Without the hard borders.
    Extended,
}

impl From<Sky> for SkyStyle {
    fn from(sky: Sky) -> Self {
        match sky {
            Sky::Original => Self::Original,
            Sky::Extended => Self::Extended,
        }
    }
}

/// Command-line spelling of [`AssetVariant`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Variant {
    /// `.BL3` files of the software renderer.
    Bl3,
    /// `.BL4` files of the 3dfx renderer.
    Bl4,
}

impl From<Variant> for AssetVariant {
    fn from(v: Variant) -> Self {
        match v {
            Variant::Bl3 => Self::Software,
            Variant::Bl4 => Self::Voodoo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_profile_follows_the_variant_unless_given() {
        let profile = |args: &[&str]| {
            Cli::try_parse_from(["track-viewer"].iter().chain(args))
                .unwrap()
                .profile()
        };
        assert_eq!(profile(&[]), RenderProfile::Software);
        assert_eq!(profile(&["--variant", "bl4"]), RenderProfile::Glide);
        assert_eq!(
            profile(&["--variant", "bl4", "--profile", "mmx"]),
            RenderProfile::Software
        );
    }

    #[test]
    fn defaults() {
        let cli = Cli::try_parse_from(["track-viewer"]).unwrap();
        assert_eq!(cli.variant, Variant::Bl3);
        assert!(!cli.reverse && !cli.overview);
        assert!(cli.data.is_none() && cli.track.is_none() && cli.screenshot.is_none());
    }

    #[test]
    fn all_options() {
        let cli = Cli::try_parse_from([
            "track-viewer",
            "--data",
            "/pod/DATA",
            "--track",
            "alderon",
            "--variant",
            "bl4",
            "--reverse",
            "--overview",
            "--screenshot",
            "out.png",
        ])
        .unwrap();
        assert_eq!(cli.data.unwrap(), PathBuf::from("/pod/DATA"));
        assert_eq!(cli.track.as_deref(), Some("alderon"));
        assert_eq!(AssetVariant::from(cli.variant), AssetVariant::Voodoo);
        assert!(cli.reverse && cli.overview);
        assert_eq!(cli.screenshot.unwrap(), PathBuf::from("out.png"));
    }
}
