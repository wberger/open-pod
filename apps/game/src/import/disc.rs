// SPDX-License-Identifier: GPL-3.0-or-later
//! A POD disc's image: the data track's `DATA` copied, the audio track encoded to `Track02.flac`.
//!
//! ```text
//!  .cue ─▶ Disc ─┬─ ISO 9660: DATA/… ──── copied ──▶ DATA/…
//!                └─ audio track ── FLAC encoded ──▶ Track02.flac
//! ```

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::ops::ControlFlow;
use std::path::Path;

use open_pod_codec::encode_flac;
use open_pod_data::{BINARY_DIR, DATA_DIR_NAME, FLAC_MUSIC_FILE};
use open_pod_disc::{Disc, EntryKind};

use super::{ImportError, Progress, Stage};

/// Writes the disc's `DATA` and music into `part`.
pub(super) fn fill(
    cue: &Path,
    part: &Path,
    progress: &mut impl FnMut(Progress) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, ImportError> {
    let disc = Disc::open(cue)?;
    let mut iso = disc.file_system()?;
    if !iso
        .find(&format!("{DATA_DIR_NAME}/{BINARY_DIR}"))?
        .is_some_and(|entry| entry.kind == EntryKind::Directory)
    {
        return Err(ImportError::NotPodDisc);
    }
    let data = iso.find(DATA_DIR_NAME)?.ok_or(ImportError::NotPodDisc)?;

    // DATA, file by file: the total known beforehand from the directories.
    let files = iso.files_below(data.extent)?;
    let total = files
        .iter()
        .map(|(_, file)| u64::from(file.extent.size))
        .sum();
    let mut done = 0;
    for (path, file) in &files {
        let target = part.join(DATA_DIR_NAME).join(path);
        fs::create_dir_all(target.parent().unwrap_or(part))?;
        let mut out = BufWriter::new(File::create(&target)?);
        let flow = iso.copy(file, &mut out, &mut |bytes| {
            done += bytes;
            progress(Progress {
                stage: Stage::Data,
                done,
                total,
            })
        })?;
        if flow.is_break() {
            return Ok(flow);
        }
        out.flush()?;
    }

    // The music, if the disc has an audio track.
    let Some(audio) = disc.audio()? else {
        return Ok(ControlFlow::Continue(()));
    };
    let total = audio.len();
    let mut done = 0;
    Ok(encode_flac(
        &mut audio.samples()?,
        &part.join(FLAC_MUSIC_FILE),
        &mut |bytes| {
            done += bytes;
            progress(Progress {
                stage: Stage::Music,
                done,
                total,
            })
        },
    )?)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use open_pod_codec::{CD_RATE, Music};
    use open_pod_data::DATA_DIR_ENV;

    use super::super::tests::{assert_same_files, scratch};
    use super::super::{Imported, PART_DIR, Source, SourceKind, import};
    use super::*;

    /// Environment variable that points at the folder of the disc images.
    const IMAGES_DIR_ENV: &str = "OPEN_POD_IMAGES_DIR";
    /// The image whose disc the game's data in the tests was copied from.
    const GOLD_IMAGE: &str = "POD Gold";

    /// The Gold image's cue sheet; `None`, said on stderr, without the images.
    fn gold_cue() -> Option<PathBuf> {
        let Some(images) = std::env::var_os(IMAGES_DIR_ENV) else {
            eprintln!("no ${IMAGES_DIR_ENV}: skipped");
            return None;
        };
        let folder = fs::read_dir(images)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(GOLD_IMAGE))
            })?;
        fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
            })
    }

    /// The Gold disc imports to the very files of its `DATA`, and its music to a FLAC file as
    /// long as the audio track.
    #[test]
    fn gold_disc_imports_whole() {
        let (Some(cue), Some(original)) = (gold_cue(), std::env::var_os(DATA_DIR_ENV)) else {
            return;
        };
        let folder = scratch("gold");
        let mut last = BTreeMap::new();
        let source = Source::new(SourceKind::DiscImage, cue.clone());
        let imported = import(&source, &folder, &mut |progress| {
            last.insert(progress.stage as u8, progress);
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(imported, Imported::Done(folder.join(DATA_DIR_NAME)));
        assert!(!folder.join(PART_DIR).exists());
        for progress in last.values() {
            assert_eq!(progress.done, progress.total, "{progress:?}");
        }

        assert_same_files(&folder.join(DATA_DIR_NAME), Path::new(&original));

        let mut music = Music::open(&folder.join(FLAC_MUSIC_FILE), CD_RATE).unwrap();
        let mut samples = 0;
        while let Some(frames) = music.decode().unwrap() {
            samples += frames.len() as u64;
        }
        let audio = Disc::open(&cue).unwrap().audio().unwrap().unwrap();
        assert_eq!(samples * 2, audio.len());
        fs::remove_dir_all(folder).unwrap();
    }

    /// A cancelled import leaves nothing behind.
    #[test]
    fn cancelled_import_leaves_nothing() {
        let Some(cue) = gold_cue() else {
            return;
        };
        let folder = scratch("cancel");
        let mut calls = 0;
        let imported = import(
            &Source::new(SourceKind::DiscImage, cue),
            &folder,
            &mut |_| {
                calls += 1;
                if calls < 100 {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            },
        )
        .unwrap();
        assert_eq!(imported, Imported::Cancelled);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    /// A cue sheet whose data track is no ISO 9660 fails and leaves nothing.
    #[test]
    fn not_a_disc() {
        let folder = scratch("broken");
        fs::write(folder.join("x.bin"), vec![0; 40 * 2048]).unwrap();
        let cue = folder.join("x.cue");
        fs::write(
            &cue,
            "FILE x.bin BINARY\nTRACK 01 MODE1/2048\nINDEX 01 00:00:00\n",
        )
        .unwrap();
        let result = import(
            &Source::new(SourceKind::DiscImage, cue),
            &folder,
            &mut |_| ControlFlow::Continue(()),
        );
        assert!(matches!(
            result,
            Err(ImportError::Disc(open_pod_disc::DiscError::NotIso9660))
        ));
        assert!(!folder.join(PART_DIR).exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
