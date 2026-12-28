// SPDX-License-Identifier: GPL-3.0-or-later
//! The game's data imported into a folder the player chooses, from a POD disc's image
//! ([`disc`]) or GOG's installer ([`installer`]): `DATA`, and the music beside it, where the game
//! looks for them.
//!
//! ```text
//!  .cue / setup_pod_*.exe ─▶ DATA/…, Track02.flac or .mp3 ─▶ open-pod-import.part/
//!                     done: moved into the folder, the part folder removed
//! ```
//!
//! They get their names only when complete: a cancelled or failed import leaves nothing the next
//! start would take for the game's data. A folder that already holds them is refused: nothing of
//! the player's is overwritten.

mod disc;
mod installer;

use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use open_pod_codec::CodecError;
use open_pod_data::{DATA_DIR_NAME, FLAC_MUSIC_FILE, MP3_MUSIC_FILE};
use open_pod_disc::DiscError;

/// The folder an import fills before it is complete.
const PART_DIR: &str = "open-pod-import.part";
/// What an import may make beside `DATA`: the disc's music encoded, or GOG's file.
const MUSIC_FILES: [&str; 2] = [FLAC_MUSIC_FILE, MP3_MUSIC_FILE];

/// A file the game's data comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceKind {
    /// A disc image's cue sheet.
    DiscImage,
    /// GOG's installer, `setup_pod_*.exe`.
    Installer,
}

impl SourceKind {
    const ALL: [Self; 2] = [Self::DiscImage, Self::Installer];

    /// The file's extension, in any case.
    pub(crate) const fn extension(self) -> &'static str {
        match self {
            Self::DiscImage => "cue",
            Self::Installer => "exe",
        }
    }

    /// The stages its import goes through, in order.
    pub(crate) fn stages(self) -> &'static [Stage] {
        match self {
            Self::DiscImage => &[Stage::Data, Stage::Music],
            Self::Installer => &[Stage::Unpacking],
        }
    }
}

/// Where the game's data comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) kind: SourceKind,
    pub(crate) path: PathBuf,
}

impl Source {
    pub(crate) fn new(kind: SourceKind, path: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            path: path.into(),
        }
    }

    /// The source a file is, by its extension: `.cue` or `.exe`.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?;
        let kind = SourceKind::ALL
            .into_iter()
            .find(|kind| extension.eq_ignore_ascii_case(kind.extension()))?;
        Some(Self::new(kind, path))
    }
}

/// What an import is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Copying the data track's `DATA`.
    Data,
    /// Encoding the audio track.
    Music,
    /// Unpacking the installer's `DATA` and music, in its own order.
    Unpacking,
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
    #[error("not POD's installer: no DATA\\BINARY")]
    NotPodInstaller,
    #[error("{0} already holds {1}: choose another folder")]
    Occupied(PathBuf, &'static str),
    #[error("disc image: {0}")]
    Disc(#[from] DiscError),
    #[error("installer: {0}")]
    Installer(#[from] inno::error::InnoError),
    #[error("music: {0}")]
    Codec(#[from] CodecError),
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

/// Imports `source` into `folder`. `progress` hears how far it is and may stop it.
pub(crate) fn import(
    source: &Source,
    folder: &Path,
    progress: &mut impl FnMut(Progress) -> ControlFlow<()>,
) -> Result<Imported, ImportError> {
    for name in std::iter::once(DATA_DIR_NAME).chain(MUSIC_FILES) {
        if holds(folder, name)? {
            return Err(ImportError::Occupied(folder.to_path_buf(), name));
        }
    }

    let part = folder.join(PART_DIR);
    if part.exists() {
        fs::remove_dir_all(&part)?;
    }

    let result = match source.kind {
        SourceKind::DiscImage => disc::fill(&source.path, &part, progress),
        SourceKind::Installer => installer::fill(&source.path, &part, progress),
    };
    if !matches!(result, Ok(ControlFlow::Continue(()))) {
        // Cancelled or failed: nothing half done stays.
        let _ = fs::remove_dir_all(&part);
    }
    if result?.is_break() {
        return Ok(Imported::Cancelled);
    }

    for entry in fs::read_dir(&part)?.flatten() {
        fs::rename(entry.path(), folder.join(entry.file_name()))?;
    }
    fs::remove_dir(&part)?;
    Ok(Imported::Done(folder.join(DATA_DIR_NAME)))
}

/// `folder` has an entry `name`, in any case: Windows and macOS would take it for the same.
fn holds(folder: &Path, name: &str) -> std::io::Result<bool> {
    Ok(fs::read_dir(folder)?
        .flatten()
        .any(|entry| entry.file_name().eq_ignore_ascii_case(name)))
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
    /// Starts importing `source` into `folder`.
    pub(crate) fn start(source: Source, folder: PathBuf) -> std::io::Result<Self> {
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = cancel.clone();
        thread::Builder::new()
            .name("import".into())
            .spawn(move || {
                let result = import(&source, &folder, &mut |progress| {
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
pub(crate) mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A scratch folder for one test.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("open-pod-import-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Every file below `root` by its path, upper case.
    pub(crate) fn files(root: &Path) -> BTreeMap<String, PathBuf> {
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

    /// The same files with the same bytes.
    pub(crate) fn assert_same_files(made: &Path, original: &Path) {
        let made = files(made);
        let original = files(original);
        assert_eq!(
            made.keys().collect::<Vec<_>>(),
            original.keys().collect::<Vec<_>>()
        );
        for (name, path) in &original {
            assert!(
                fs::read(path).unwrap() == fs::read(&made[name]).unwrap(),
                "{name}"
            );
        }
    }

    #[test]
    fn sources_by_extension() {
        let source = |name: &str| Source::of(Path::new(name));
        assert_eq!(
            source("/a/POD.CUE"),
            Some(Source::new(SourceKind::DiscImage, "/a/POD.CUE"))
        );
        assert_eq!(
            source("setup_pod_2.0.0.19.exe"),
            Some(Source::new(SourceKind::Installer, "setup_pod_2.0.0.19.exe"))
        );
        assert_eq!(source("POD.bin"), None);
        assert_eq!(source("POD"), None);
    }

    /// A folder that holds `DATA` or a music file, in any case, is refused and left as it was.
    #[test]
    fn occupied_folder_is_refused() {
        for name in ["data", "TRACK02.FLAC", "track02.mp3"] {
            let folder = scratch("occupied");
            fs::create_dir_all(folder.join(name)).unwrap();
            let source = Source::new(SourceKind::DiscImage, folder.join("x.cue"));
            let result = import(&source, &folder, &mut |_| ControlFlow::Continue(()));
            assert!(matches!(result, Err(ImportError::Occupied(..))), "{name}");
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
            fs::remove_dir_all(folder).unwrap();
        }
    }
}
