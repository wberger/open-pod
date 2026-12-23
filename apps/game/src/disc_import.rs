// SPDX-License-Identifier: GPL-3.0-or-later
//! A POD disc's image imported into a folder the player chooses: the data track's `DATA`, and the
//! audio track as `Track02.flac` beside it, where the game looks for them.
//!
//! ```text
//!  .cue ─▶ Disc ─┬─ ISO 9660: DATA/… ──── copied ──▶ open-pod-import.part/DATA/…
//!                └─ audio track ── FLAC encoded ──▶ open-pod-import.part/Track02.flac
//!                         done: both moved into the folder, the part folder removed
//! ```
//!
//! They get their names only when complete: a cancelled or failed import leaves nothing the next
//! start would take for the game's data. A folder that already holds them is refused: nothing of
//! the player's is overwritten.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use open_pod_disc::{Disc, DiscError, EntryKind};
use open_pod_music::{MusicError, encode_flac};

/// The folder an import fills before it is complete.
const PART_DIR: &str = "open-pod-import.part";
/// The disc's data folder, and what shows it is POD's.
const DATA_DIR: &str = "DATA";
const BINARY_DIR: &str = "DATA/BINARY";
/// The music's file, which the game finds beside `DATA`.
const MUSIC_FILE: &str = "Track02.flac";

/// What an import is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Copying the data track's `DATA`.
    Data,
    /// Encoding the audio track.
    Music,
}

/// How far a stage is, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub(crate) stage: Stage,
    pub(crate) done: u64,
    pub(crate) total: u64,
}

/// Why an import failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ImportError {
    #[error("not a POD disc: no DATA/BINARY")]
    NotPodDisc,
    #[error("{0} already holds {1}: choose another folder")]
    Occupied(PathBuf, &'static str),
    #[error("disc image: {0}")]
    Disc(#[from] DiscError),
    #[error("music: {0}")]
    Music(#[from] MusicError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// An import's end.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Imported {
    /// The game folder's `DATA`.
    Done(PathBuf),
    /// Stopped on request; nothing kept.
    Cancelled,
}

/// Imports the image of `cue` into `folder`. `progress` hears how far it is and may stop it.
pub(crate) fn import(
    cue: &Path,
    folder: &Path,
    progress: &mut impl FnMut(Progress) -> ControlFlow<()>,
) -> Result<Imported, ImportError> {
    for name in [DATA_DIR, MUSIC_FILE] {
        if holds(folder, name)? {
            return Err(ImportError::Occupied(folder.to_path_buf(), name));
        }
    }

    let part = folder.join(PART_DIR);
    if part.exists() {
        fs::remove_dir_all(&part)?;
    }

    let result = fill(cue, &part, progress);
    if !matches!(result, Ok(ControlFlow::Continue(()))) {
        // Cancelled or failed: nothing half done stays.
        let _ = fs::remove_dir_all(&part);
    }
    if result?.is_break() {
        return Ok(Imported::Cancelled);
    }

    for name in [DATA_DIR, MUSIC_FILE] {
        let made = part.join(name);
        if made.exists() {
            fs::rename(made, folder.join(name))?;
        }
    }
    fs::remove_dir(&part)?;
    Ok(Imported::Done(folder.join(DATA_DIR)))
}

/// `folder` has an entry `name`, in any case: Windows and macOS would take it for the same.
fn holds(folder: &Path, name: &str) -> std::io::Result<bool> {
    Ok(fs::read_dir(folder)?
        .flatten()
        .any(|entry| entry.file_name().eq_ignore_ascii_case(name)))
}

/// Writes the disc's `DATA` and music into `part`.
fn fill(
    cue: &Path,
    part: &Path,
    progress: &mut impl FnMut(Progress) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, ImportError> {
    let disc = Disc::open(cue)?;
    let mut iso = disc.file_system()?;
    if !iso
        .find(BINARY_DIR)?
        .is_some_and(|entry| entry.kind == EntryKind::Directory)
    {
        return Err(ImportError::NotPodDisc);
    }
    let data = iso.find(DATA_DIR)?.ok_or(ImportError::NotPodDisc)?;

    // DATA, file by file: the total known beforehand from the directories.
    let files = iso.files_below(data.extent)?;
    let total = files
        .iter()
        .map(|(_, file)| u64::from(file.extent.size))
        .sum();
    let mut done = 0;
    let mut flow = ControlFlow::Continue(());
    for (path, file) in &files {
        let target = part.join(DATA_DIR).join(path);
        fs::create_dir_all(target.parent().unwrap_or(part))?;
        let mut out = BufWriter::new(File::create(&target)?);
        iso.copy(file, &mut out, &mut |bytes| {
            done += bytes;
            flow = progress(Progress {
                stage: Stage::Data,
                done,
                total,
            });
        })?;
        out.flush()?;
        if flow.is_break() {
            return Ok(flow);
        }
    }

    // The music, if the disc has an audio track.
    let Some(audio) = disc.audio()? else {
        return Ok(ControlFlow::Continue(()));
    };
    let total = audio.len();
    let mut done = 0;
    Ok(encode_flac(
        &mut audio.samples()?,
        &part.join(MUSIC_FILE),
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

/// What a running import tells.
#[derive(Debug)]
pub(crate) enum ImportEvent {
    Progress(Progress),
    Finished(Result<Imported, ImportError>),
}

/// An import on its own thread.
pub(crate) struct ImportJob {
    events: Receiver<ImportEvent>,
    cancel: Arc<AtomicBool>,
}

impl ImportJob {
    /// Starts importing the image of `cue` into `folder`.
    pub(crate) fn start(cue: PathBuf, folder: PathBuf) -> std::io::Result<Self> {
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = cancel.clone();
        thread::Builder::new()
            .name("import".into())
            .spawn(move || {
                let result = import(&cue, &folder, &mut |progress| {
                    let _ = sender.send(ImportEvent::Progress(progress));
                    if cancelled.load(Ordering::Relaxed) {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                });
                let _ = sender.send(ImportEvent::Finished(result));
            })?;
        Ok(Self { events, cancel })
    }

    /// The events since the last call.
    pub(crate) fn events(&self) -> impl Iterator<Item = ImportEvent> + '_ {
        self.events.try_iter()
    }

    /// Blocks until the import has ended, and with it cleared up.
    pub(crate) fn wait(&self) {
        while let Ok(event) = self.events.recv() {
            if matches!(event, ImportEvent::Finished(_)) {
                break;
            }
        }
    }

    /// Asks the import to stop; it ends with [`Imported::Cancelled`].
    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_pod_data::DATA_DIR_ENV;
    use open_pod_music::{CD_RATE, Music};

    use super::*;

    /// Environment variable that points at the folder of the disc images.
    const IMAGES_DIR_ENV: &str = "OPEN_POD_IMAGES_DIR";
    /// The image whose disc the game's data in the tests was copied from.
    const GOLD_IMAGE: &str = "POD Gold";

    /// A scratch folder for one test.
    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("open-pod-import-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Every file below `root` by its path, upper case.
    fn files(root: &Path) -> BTreeMap<String, PathBuf> {
        let mut found = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let relative = path.strip_prefix(root).unwrap().to_string_lossy();
                    found.insert(relative.to_uppercase(), path);
                }
            }
        }
        found
    }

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
        let imported = import(&cue, &folder, &mut |progress| {
            last.insert(progress.stage as u8, progress);
            ControlFlow::Continue(())
        })
        .unwrap();
        assert_eq!(imported, Imported::Done(folder.join(DATA_DIR)));
        assert!(!folder.join(PART_DIR).exists());
        for progress in last.values() {
            assert_eq!(progress.done, progress.total, "{progress:?}");
        }

        let imported = files(&folder.join(DATA_DIR));
        let original = files(Path::new(&original));
        assert_eq!(
            imported.keys().collect::<Vec<_>>(),
            original.keys().collect::<Vec<_>>()
        );
        for (name, path) in &original {
            assert!(
                fs::read(path).unwrap() == fs::read(&imported[name]).unwrap(),
                "{name}"
            );
        }

        let mut music = Music::open(&folder.join(MUSIC_FILE), CD_RATE).unwrap();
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
        let imported = import(&cue, &folder, &mut |_| {
            calls += 1;
            if calls < 100 {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        })
        .unwrap();
        assert_eq!(imported, Imported::Cancelled);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    /// A folder that holds `DATA` or the music, in any case, is refused and left as it was.
    #[test]
    fn occupied_folder_is_refused() {
        for name in ["data", "TRACK02.FLAC"] {
            let folder = scratch("occupied");
            fs::create_dir_all(folder.join(name)).unwrap();
            let cue = folder.join("x.cue");
            let result = import(&cue, &folder, &mut |_| ControlFlow::Continue(()));
            assert!(matches!(result, Err(ImportError::Occupied(..))), "{name}");
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
            fs::remove_dir_all(folder).unwrap();
        }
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
        let result = import(&cue, &folder, &mut |_| ControlFlow::Continue(()));
        assert!(matches!(
            result,
            Err(ImportError::Disc(DiscError::NotIso9660))
        ));
        assert!(!folder.join(PART_DIR).exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
