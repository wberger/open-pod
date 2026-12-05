// SPDX-License-Identifier: GPL-3.0-or-later
//! Asks the player for the game's folder when the data isn't found: the system's folder dialog
//! (Windows, macOS, the desktop portal or zenity on Linux), before the window opens.
use std::path::PathBuf;

use open_pod_data::data_dir_of;
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

const TITLE: &str = "open-pod: choose the POD folder";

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
