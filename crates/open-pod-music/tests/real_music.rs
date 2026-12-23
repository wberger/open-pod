// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests against the GOG release's music. They pass with a notice when it is absent.

use std::path::PathBuf;

use open_pod_data::{DirSource, GameData};
use open_pod_music::Music;

const RATE: u32 = 48_000;

/// The GOG release's game folder in this repository, which has `Track02.mp3`.
const GOG_DATA: &str = "context/POD2_0_GOG/DATA";

fn music_path() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let found = cwd
        .ancestors()
        .map(|dir| dir.join(GOG_DATA))
        .find(|dir| dir.is_dir())
        .and_then(|dir| GameData::new(DirSource::new(dir)).music_path());
    if found.is_none() {
        eprintln!("no game data: skipped");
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
