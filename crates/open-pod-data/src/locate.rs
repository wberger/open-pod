// SPDX-License-Identifier: GPL-3.0-or-later
use std::env;
use std::path::{Path, PathBuf};

use open_pod_formats::Edition;

/// Environment variable that points at the game's `DATA` directory.
pub const DATA_DIR_ENV: &str = "OPEN_POD_DATA_DIR";

/// The data folder's name in a game folder, in any case.
const DATA_DIR_NAME: &str = "DATA";
/// The folder a data directory holds the game's files in.
const BINARY_DIR: &str = "BINARY";

/// A macOS app: its program's folder in the bundle, and the bundle's extension.
const APP_PROGRAM_DIR: &str = "Contents/MacOS";
const APP_EXTENSION: &str = "app";

/// Set by an `AppImage`'s runtime: the `AppImage` file's path, its program running from a mount.
const APPIMAGE_ENV: &str = "APPIMAGE";

/// Finds the game's `DATA` directory.
///
/// The order is:
/// 1. the explicit path;
/// 2. `$OPEN_POD_DATA_DIR`;
/// 3. `DATA` beside the program: the port dropped into the game's folder, as GOG's
///    (`PODX3Dfx.exe`, `DATA`, `Track02.mp3`);
/// 4. `DATA` in the current directory.
///
/// A candidate is accepted if it contains a `BINARY` directory (any case).
pub fn locate_data_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return looks_like_data_dir(path).then(|| path.to_path_buf());
    }
    if let Some(path) = env::var_os(DATA_DIR_ENV).map(PathBuf::from) {
        if looks_like_data_dir(&path) {
            return Some(path);
        }
        log::warn!(
            "${DATA_DIR_ENV} = {} is not a POD DATA directory",
            path.display()
        );
    }
    let program = program_dir_of(
        env::var_os(APPIMAGE_ENV).map(PathBuf::from),
        env::current_exe().ok(),
    );
    if let Some(data) = program.as_deref().and_then(data_dir_in) {
        return Some(data);
    }
    data_dir_in(&env::current_dir().ok()?)
}

/// The program's folder: an `AppImage`'s file's, a macOS app's
/// (`open-pod.app/Contents/MacOS/open-pod`), else the program file's.
fn program_dir_of(appimage: Option<PathBuf>, program: Option<PathBuf>) -> Option<PathBuf> {
    let program = appimage.or(program)?;
    let folder = program.parent()?;
    let app = folder.ancestors().nth(2).filter(|app| {
        folder.ends_with(APP_PROGRAM_DIR) && app.extension() == Some(APP_EXTENSION.as_ref())
    });
    Some(app.and_then(Path::parent).unwrap_or(folder).to_path_buf())
}

/// The game's `DATA` in `folder`, in any case.
fn data_dir_in(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(DATA_DIR_NAME))
                && looks_like_data_dir(path)
        })
}

/// The game's `DATA` directory from a folder the player chose: the game's folder or `DATA` itself.
pub fn data_dir_of(folder: &Path) -> Option<PathBuf> {
    if looks_like_data_dir(folder) {
        return Some(folder.to_path_buf());
    }
    data_dir_in(folder)
}

/// Environment variable that points at the folder the game saves to.
pub const SAVE_DIR_ENV: &str = "OPEN_POD_SAVE_DIR";

/// The save folder's name in the system's data folder.
const SAVE_DIR_NAME: &str = "open-pod";

/// Finds the folder the game saves to (settings, controls, ghosts, records, setups) and
/// creates it: the explicit path, then `$OPEN_POD_SAVE_DIR`, then `open-pod` in the system's data
/// folder (`~/.local/share`, `%APPDATA%`, `~/Library/Application Support`), never the
/// program's, which may not be writable.
pub fn locate_save_dir(explicit: Option<&Path>) -> Option<PathBuf> {
    let path = choose_save_dir(
        explicit,
        env::var_os(SAVE_DIR_ENV).map(PathBuf::from),
        dirs::data_dir(),
    )?;
    match std::fs::create_dir_all(&path) {
        Ok(()) => Some(path),
        Err(error) => {
            log::warn!("save folder {}: {error}", path.display());
            None
        }
    }
}

/// OEM's saves' subfolder: its cars, tracks and menus differ too much to share any file.
const OEM_SAVE_DIR_NAME: &str = "oem";

/// An edition's saves in the save folder: the later editions' at its root, OEM's apart.
#[must_use]
pub fn edition_save_dir(root: &Path, edition: Edition) -> PathBuf {
    match edition {
        Edition::Retail => root.to_path_buf(),
        Edition::Oem => root.join(OEM_SAVE_DIR_NAME),
    }
}

/// The save folder by precedence: explicit, the variable, the system's data folder.
fn choose_save_dir(
    explicit: Option<&Path>,
    variable: Option<PathBuf>,
    system: Option<PathBuf>,
) -> Option<PathBuf> {
    explicit
        .map(Path::to_path_buf)
        .or(variable)
        .or_else(|| system.map(|dir| dir.join(SAVE_DIR_NAME)))
}

fn looks_like_data_dir(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(BINARY_DIR)
                && e.file_type().is_ok_and(|t| t.is_dir())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_path_must_contain_binary() {
        let root = env::temp_dir().join(format!("pod-locate-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join("binary")).unwrap();
        assert_eq!(locate_data_dir(Some(&root)), Some(root.clone()));
        assert_eq!(locate_data_dir(Some(&root.join("binary"))), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A game folder, the GOG one's layout: `DATA` in any case beside the program.
    #[test]
    fn the_data_beside_the_program_is_found() {
        let root = env::temp_dir().join(format!("pod-beside-test-{}", std::process::id()));
        let data = root.join("Data");
        std::fs::create_dir_all(data.join(BINARY_DIR)).unwrap();
        assert_eq!(data_dir_in(&root), Some(data));
        assert_eq!(data_dir_in(&root.join("Data")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// An `AppImage`'s folder is its file's, not its mount's.
    #[test]
    fn an_appimage_sits_where_its_file_is() {
        let file = PathBuf::from("/games/POD/open-pod.AppImage");
        let mount = PathBuf::from("/tmp/.mount_pod/usr/bin/open-pod");
        assert_eq!(
            program_dir_of(Some(file), Some(mount.clone())),
            Some(PathBuf::from("/games/POD"))
        );
        assert_eq!(
            program_dir_of(None, Some(mount)),
            Some(PathBuf::from("/tmp/.mount_pod/usr/bin"))
        );
        assert_eq!(program_dir_of(None, None), None);
    }

    /// A macOS app's folder is the one holding the app, not its program's inside it.
    #[test]
    fn a_macos_app_sits_where_its_bundle_is() {
        let program = PathBuf::from("/games/POD/open-pod.app/Contents/MacOS/open-pod");
        assert_eq!(
            program_dir_of(None, Some(program)),
            Some(PathBuf::from("/games/POD"))
        );
    }

    /// The player may choose the game's folder or `DATA` itself.
    #[test]
    fn a_chosen_folder_leads_to_the_data() {
        let root = env::temp_dir().join(format!("pod-chosen-test-{}", std::process::id()));
        let data = root.join("DATA");
        std::fs::create_dir_all(data.join(BINARY_DIR)).unwrap();
        assert_eq!(data_dir_of(&root), Some(data.clone()));
        assert_eq!(data_dir_of(&data), Some(data.clone()));
        assert_eq!(data_dir_of(&data.join(BINARY_DIR)), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn save_dir_precedence() {
        let [explicit, variable, system] = ["a", "b", "c"].map(PathBuf::from);
        let choose = |e: Option<&PathBuf>, v: Option<&PathBuf>, s: Option<&PathBuf>| {
            choose_save_dir(e.map(PathBuf::as_path), v.cloned(), s.cloned())
        };

        assert_eq!(
            choose(Some(&explicit), Some(&variable), Some(&system)),
            Some(explicit)
        );
        assert_eq!(choose(None, Some(&variable), Some(&system)), Some(variable));
        assert_eq!(
            choose(None, None, Some(&system)),
            Some(system.join(SAVE_DIR_NAME))
        );
        assert_eq!(choose(None, None, None), None);
    }

    /// The editions save apart: the later ones at the root, OEM in a subfolder.
    #[test]
    fn the_editions_save_apart() {
        let root = PathBuf::from("saves");
        assert_eq!(edition_save_dir(&root, Edition::Retail), root);
        assert_eq!(edition_save_dir(&root, Edition::Oem), root.join("oem"));
    }
}
