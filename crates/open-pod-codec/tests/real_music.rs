// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests against the GOG release's music. They pass with a notice when it is absent.

use std::path::{Path, PathBuf};

use open_pod_codec::Music;
use open_pod_data::{DirSource, GameData, data_dir_of};

const RATE: u32 = 48_000;

/// Environment variable that points at GOG's installed game folder, with `Track02.mp3`.
const GOG_DIR_ENV: &str = "OPEN_POD_GOG_DIR";

fn music_path() -> Option<PathBuf> {
    let found = std::env::var_os(GOG_DIR_ENV)
        .and_then(|dir| data_dir_of(Path::new(&dir)))
        .and_then(|data| GameData::new(DirSource::new(data)).music_path());
    if found.is_none() {
        eprintln!("no ${GOG_DIR_ENV}: skipped");
    }
    found
}

/// GOG's `Track02.mp3` decodes to stereo at the output's rate: its first 10 s.
#[test]
fn the_gog_music_decodes() {
    let Some(path) = music_path() else { return };
    let mut music = Music::open(&path, RATE).unwrap();
    let mut frames = 0;
    let mut loudest: f32 = 0.0;
    while frames < RATE as usize * 10 {
        let Some(sound) = music.decode().unwrap() else {
            panic!("ended after {frames} frames");
        };
        frames += sound.len() / 2;
        loudest = sound.iter().fold(loudest, |l, s| l.max(s.abs()));
    }
    assert!(loudest > 0.1, "{loudest}");
}
