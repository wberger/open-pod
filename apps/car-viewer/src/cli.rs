// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use open_pod_formats::AssetVariant;
use open_pod_mesh::light::RenderProfile;

/// Interactive 3-D viewer for the POD car models.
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

    /// Car to show first, by file name (e.g. ALIEN).
    #[arg(long, value_name = "NAME")]
    pub(crate) car: Option<String>,

    /// Asset set: software renderer (BV3, 8-bit) or 3dfx (BV4, 16-bit).
    #[arg(long, value_enum, default_value_t = Variant::Bv3)]
    pub(crate) variant: Variant,

    /// Renderer to imitate: PODMMX or the 3dfx build. Default: mmx for bv3, 3dfx for bv4.
    #[arg(long, value_enum)]
    pub(crate) profile: Option<Profile>,

    /// Render a single frame into this PNG file and exit.
    #[arg(long, value_name = "FILE")]
    pub(crate) screenshot: Option<PathBuf>,
}

impl Cli {
    /// The render profile to start with.
    pub(crate) fn profile(&self) -> RenderProfile {
        match (self.profile, self.variant) {
            (Some(Profile::Mmx), _) | (None, Variant::Bv3) => RenderProfile::Software,
            (Some(Profile::Glide), _) | (None, Variant::Bv4) => RenderProfile::Glide,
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

/// Command-line spelling of [`AssetVariant`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Variant {
    /// `.BV3` files of the software renderer.
    Bv3,
    /// `.BV4` files of the 3dfx renderer.
    Bv4,
}

impl From<Variant> for AssetVariant {
    fn from(v: Variant) -> Self {
        match v {
            Variant::Bv3 => Self::Software,
            Variant::Bv4 => Self::Voodoo,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_profile_follows_the_variant_unless_given() {
        let profile = |args: &[&str]| {
            Cli::try_parse_from(["car-viewer"].iter().chain(args))
                .unwrap()
                .profile()
        };
        assert_eq!(profile(&[]), RenderProfile::Software);
        assert_eq!(profile(&["--variant", "bv4"]), RenderProfile::Glide);
        assert_eq!(
            profile(&["--variant", "bv4", "--profile", "mmx"]),
            RenderProfile::Software
        );
    }

    #[test]
    fn defaults() {
        let cli = Cli::try_parse_from(["car-viewer"]).unwrap();
        assert_eq!(cli.variant, Variant::Bv3);
        assert!(cli.data.is_none() && cli.car.is_none() && cli.screenshot.is_none());
    }

    #[test]
    fn all_options() {
        let cli = Cli::try_parse_from([
            "car-viewer",
            "--data",
            "/pod/DATA",
            "--car",
            "alien",
            "--variant",
            "bv4",
        ])
        .unwrap();
        assert_eq!(cli.data.unwrap(), PathBuf::from("/pod/DATA"));
        assert_eq!(cli.car.as_deref(), Some("alien"));
        assert_eq!(AssetVariant::from(cli.variant), AssetVariant::Voodoo);
    }

    #[test]
    fn rejects_unknown_variant() {
        assert!(Cli::try_parse_from(["car-viewer", "--variant", "bl3"]).is_err());
    }
}
