// SPDX-License-Identifier: GPL-3.0-or-later
//! GOG's installer (Inno Setup): its `DATA` and `Track02.mp3` unpacked as its setup installs them,
//! without running it.
//!
//! ```text
//!  setup_pod_*.exe ─ Inno Setup entries ─┬─ {app}\DATA\…        ─▶ DATA/…
//!                                        ├─ {app}\Track02.mp3   ─▶ Track02.mp3
//!                                        └─ the rest (the original's program, DLLs, …): left out
//! ```

use std::fs::{self, File};
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use inno::Inno;
use open_pod_data::{BINARY_DIR, DATA_DIR_NAME, MP3_MUSIC_FILE};

use super::{ImportError, Progress, Stage};

/// Where Inno Setup puts the game's folder in a destination.
const APP_PREFIX: &str = "{app}";
/// Bytes unpacked between two progress reports.
const COPY_BUFFER: usize = 64 * 1024;

/// Writes the installer's `DATA` and music into `part`.
pub(super) fn fill(
    exe: &Path,
    part: &Path,
    progress: &mut impl FnMut(Progress) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, ImportError> {
    let mut inno = Inno::open(exe)?;

    // The total from the entries' sizes, before unpacking; POD's installer has DATA\BINARY.
    let mut total = 0;
    let mut binary = false;
    for file in inno.file_entries() {
        if let Some(path) = file.destination().and_then(target) {
            let location = inno.file_locations().get(file.location() as usize);
            total += location.map_or(0, inno::entry::FileLocation::uncompressed_size);
            binary |= is_binary(&path);
        }
    }
    if !binary {
        return Err(ImportError::NotPodInstaller);
    }

    let mut done = 0;
    let mut buffer = vec![0; COPY_BUFFER];
    let mut files =
        inno.streaming_files(|entry| entry.file().destination().and_then(target).is_some());
    while let Some(item) = files.next() {
        let (entry, mut reader) = item?;
        let Some(path) = entry.file().destination().and_then(target) else {
            continue;
        };
        let path = part.join(path);
        fs::create_dir_all(path.parent().unwrap_or(part))?;
        let mut out = File::create(&path)?;
        loop {
            let count = reader.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            out.write_all(&buffer[..count])?;
            done += count as u64;
            let flow = progress(Progress {
                stage: Stage::Unpacking,
                done,
                total,
            });
            if flow.is_break() {
                return Ok(flow);
            }
        }
    }
    Ok(ControlFlow::Continue(()))
}

/// Where an installed file goes in the game folder: `{app}\DATA\…` and `{app}\Track02.mp3`;
/// `None` for the rest, and for a destination that would leave the folder (`..`).
fn target(destination: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = destination
        .split('\\')
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [app, ..] if !app.eq_ignore_ascii_case(APP_PREFIX) => None,
        [_, rest @ ..] if rest.iter().any(|part| matches!(*part, "." | "..")) => None,
        [_, name] if name.eq_ignore_ascii_case(MP3_MUSIC_FILE) => {
            Some(PathBuf::from(MP3_MUSIC_FILE))
        }
        [_, data, rest @ ..] if data.eq_ignore_ascii_case(DATA_DIR_NAME) && !rest.is_empty() => {
            Some(
                rest.iter()
                    .fold(PathBuf::from(DATA_DIR_NAME), |path, part| path.join(part)),
            )
        }
        _ => None,
    }
}

/// `DATA/BINARY/…`, in any case.
fn is_binary(path: &Path) -> bool {
    path.components()
        .nth(1)
        .is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(BINARY_DIR))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{files, scratch};
    use super::super::{Imported, PART_DIR, Source, SourceKind, import};
    use super::*;

    /// Environment variable that points at the folder of GOG's installers.
    const INSTALLERS_DIR_ENV: &str = "OPEN_POD_INSTALLERS_DIR";
    /// The installers of other languages than English, by their names' start.
    const LANGUAGES: [(&str, &str); 2] = [
        ("setup_pod_french", "FRENCH"),
        ("setup_pod_german", "GERMAN"),
    ];
    /// Environment variable that points at GOG's installed game folder, which the English
    /// installer made.
    const GOG_DIR_ENV: &str = "OPEN_POD_GOG_DIR";
    /// The installer whose files the installed folder holds.
    const ENGLISH: &str = "ENGLISH";

    #[test]
    fn data_and_music_are_taken() {
        let target =
            |destination| target(destination).map(|path| path.to_string_lossy().into_owned());
        assert_eq!(
            target(r"{app}\DATA\BINARY\Video\X.BBM").as_deref(),
            Some("DATA/BINARY/Video/X.BBM")
        );
        assert_eq!(
            target(r"{APP}\data\loader.exe").as_deref(),
            Some("DATA/loader.exe")
        );
        assert_eq!(target(r"{app}\Track02.mp3").as_deref(), Some("Track02.mp3"));
        for left_out in [
            r"{app}\PODX3Dfx.exe",
            r"{app}\\goggame.dll",
            r"{app}\SCOPE\FANTOME\Nuke___1.BCH",
            r"{tmp}\DATA\x",
            r"{sys}\IR41_32.DLL",
            r"{app}\DATA",
            r"{app}\DATA\..\..\evil",
        ] {
            assert_eq!(target(left_out), None, "{left_out}");
        }
    }

    /// GOG's installers in `$OPEN_POD_INSTALLERS_DIR`; none, said on stderr, without it.
    fn installers() -> Vec<PathBuf> {
        let Some(dir) = std::env::var_os(INSTALLERS_DIR_ENV) else {
            eprintln!("no ${INSTALLERS_DIR_ENV}: skipped");
            return Vec::new();
        };
        let mut installers: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                Source::of(path).is_some_and(|source| source.kind == SourceKind::Installer)
            })
            .collect();
        installers.sort();
        assert!(
            !installers.is_empty(),
            "no installers in ${INSTALLERS_DIR_ENV}"
        );
        installers
    }

    /// GOG's installed game folder, which the English installer made.
    fn gog_folder() -> Option<PathBuf> {
        std::env::var_os(GOG_DIR_ENV).map(PathBuf::from)
    }

    /// Each installer gives `DATA` with `BINARY`, its language's texts, and the music. The
    /// English one gives the very files GOG's setup installed: all of `DATA/BINARY`, the rest of
    /// `DATA` that it ships (not what the game made since), and the music.
    #[test]
    fn gog_installers_import_whole() {
        for installer in installers() {
            let name = installer
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let folder = scratch("installer");
            let mut reported = None;
            let imported = import(
                &Source::new(SourceKind::Installer, installer),
                &folder,
                &mut |progress| {
                    reported = Some(progress);
                    ControlFlow::Continue(())
                },
            )
            .unwrap();
            assert_eq!(
                imported,
                Imported::Done(folder.join(DATA_DIR_NAME)),
                "{name}"
            );
            assert!(!folder.join(PART_DIR).exists());
            let reported = reported.unwrap();
            assert_eq!(reported.done, reported.total, "{name}");

            let made = files(&folder);
            assert!(made.contains_key("TRACK02.MP3"), "{name}");
            let language = LANGUAGES
                .iter()
                .find(|(prefix, _)| name.starts_with(prefix))
                .map_or(ENGLISH, |(_, language)| language);
            let texts = format!("DATA/BINARY/DICOS/{language}/");
            assert!(
                made.keys().any(|file| file.starts_with(&texts)),
                "{name}: {texts}"
            );

            if language == ENGLISH
                && let Some(gog_folder) = gog_folder()
            {
                let gog_files = files(&gog_folder);
                for (file, path) in &made {
                    let same = fs::read(path).unwrap() == fs::read(&gog_files[file]).unwrap();
                    assert!(same, "{file}");
                }
                let binary = |files: &std::collections::BTreeMap<String, PathBuf>| {
                    files
                        .keys()
                        .filter(|file| file.starts_with("DATA/BINARY/"))
                        .count()
                };
                assert_eq!(binary(&made), binary(&gog_files));
            }
            fs::remove_dir_all(folder).unwrap();
        }
    }

    /// A file that is no installer fails and leaves nothing.
    #[test]
    fn not_an_installer() {
        let folder = scratch("no-installer");
        let exe = folder.join("setup.exe");
        fs::write(&exe, vec![0; 4096]).unwrap();
        let result = import(
            &Source::new(SourceKind::Installer, exe),
            &folder,
            &mut |_| ControlFlow::Continue(()),
        );
        assert!(
            matches!(result, Err(ImportError::Installer(_))),
            "{result:?}"
        );
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
