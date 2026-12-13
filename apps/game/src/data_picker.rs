// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks the player for the game's folder when the data isn't found: the system's folder dialog
//! (Windows, macOS, the desktop portal or zenity on Linux), before the window opens.
use std::path::{Path, PathBuf};

use open_pod_data::{SETTINGS_FILE, data_dir_of};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

const TITLE: &str = "open-pod: choose the POD folder";

/// The chosen `DATA` folder, at the save folder's root: read before the edition, and so its
/// save subfolder, is known.
const DATA_MEMORY_FILE: &str = "data.toml";

/// The `DATA` folder chosen last; before [`DATA_MEMORY_FILE`], Gold's settings kept it.
pub(crate) fn remembered_data_dir(saves: &Path) -> Option<PathBuf> {
    [DATA_MEMORY_FILE, SETTINGS_FILE].iter().find_map(|file| {
        let text = std::fs::read_to_string(saves.join(file)).ok()?;
        open_pod_menu::data_dir_in_settings(&text)
    })
}

/// Keeps the chosen `DATA` folder for the next start.
pub(crate) fn remember_data_dir(saves: &Path, data: &Path) {
    let Some(text) = open_pod_menu::data_dir_toml(data) else {
        log::warn!("{} is not UTF-8: not remembered", data.display());
        return;
    };
    if let Err(error) = std::fs::write(saves.join(DATA_MEMORY_FILE), text) {
        log::warn!("{DATA_MEMORY_FILE}: {error}");
    }
}

/// The `DATA` directory in the folder the player chooses; asked again after a wrong folder.
/// `None` if the player cancels.
pub(crate) fn pick_data_dir() -> Option<PathBuf> {
    loop {
        let folder = FileDialog::new().set_title(TITLE).pick_folder()?;
        if let Some(data) = data_dir_of(&folder) {
            return Some(data);
        }

        let answer = MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title(TITLE)
            .set_description(format!(
                "{} holds no POD data. Choose the game's folder, the one with DATA.",
                folder.display()
            ))
            .set_buttons(MessageButtons::OkCancel)
            .show();
        if answer != MessageDialogResult::Ok {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chosen folder is kept at the save folder's root, for every edition.
    #[test]
    fn the_chosen_data_is_remembered() {
        let saves =
            std::env::temp_dir().join(format!("open-pod-data-memory-{}", std::process::id()));
        std::fs::create_dir_all(&saves).unwrap();
        assert_eq!(remembered_data_dir(&saves), None);

        // The earlier place: Gold's settings.
        std::fs::write(saves.join(SETTINGS_FILE), "data = \"/games/GOLD/DATA\"\n").unwrap();
        assert_eq!(
            remembered_data_dir(&saves),
            Some(PathBuf::from("/games/GOLD/DATA"))
        );

        remember_data_dir(&saves, Path::new("/games/OEM/data"));
        assert_eq!(
            remembered_data_dir(&saves),
            Some(PathBuf::from("/games/OEM/data"))
        );
        std::fs::remove_dir_all(&saves).unwrap();
    }
}
