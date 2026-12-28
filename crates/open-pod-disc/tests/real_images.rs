// SPDX-License-Identifier: GPL-3.0-or-later
//! The POD discs' images, one folder each with its cue sheet: skipped without them.

use std::ops::ControlFlow;
use std::path::PathBuf;

use open_pod_disc::{Disc, EntryKind};

/// Environment variable that points at the folder of the disc images.
const IMAGES_DIR_ENV: &str = "OPEN_POD_IMAGES_DIR";

/// The cue sheets in the images' folders.
fn cue_sheets() -> Vec<PathBuf> {
    let Some(dir) = std::env::var_os(IMAGES_DIR_ENV) else {
        eprintln!("no ${IMAGES_DIR_ENV}: skipped");
        return Vec::new();
    };
    let mut sheets: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter_map(|folder| std::fs::read_dir(folder.path()).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
        })
        .collect();
    sheets.sort();
    assert!(!sheets.is_empty(), "no cue sheets in ${IMAGES_DIR_ENV}");
    sheets
}

/// Every image has the game's DATA on its data track and the music as an audio track.
#[test]
fn images_hold_data_and_music() {
    for cue in cue_sheets() {
        let disc = Disc::open(&cue).unwrap();
        assert!(disc.sheet().audio_track().is_some(), "{}", cue.display());

        let mut iso = disc.file_system().unwrap();
        let binary = iso.find("DATA/BINARY").unwrap().unwrap();
        assert_eq!(binary.kind, EntryKind::Directory);

        let files = iso.files_below(binary.extent).unwrap();
        assert!(
            files.len() > 100,
            "{}: {} files",
            cue.display(),
            files.len()
        );

        // The last file: its data ends where its extent says.
        let (_, file) = files.last().unwrap();
        let mut copied = Vec::new();
        let flow = iso.copy(file, &mut copied, &mut |_| ControlFlow::Continue(()));
        assert_eq!(flow.unwrap(), ControlFlow::Continue(()));
        assert_eq!(copied.len(), file.extent.size as usize);
    }
}
