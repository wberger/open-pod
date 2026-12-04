// SPDX-License-Identifier: GPL-3.0-or-later
//! The clipboard's text. raylib-rs's `get_clipboard_text` reads GLFW's pointer unchecked, and
//! GLFW gives none when the clipboard holds no text (X11: "Failed to convert selection to
//! string"): a crash on opening the Internet menu, which pastes a ticket.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};

use raylib::RaylibHandle;

/// The clipboard's text, if it holds any. The handle proves the window, and GLFW, are up.
pub(crate) fn text(_rl: &RaylibHandle) -> Option<String> {
    // SAFETY: GLFW is initialised (the handle); raylib returns GLFW's string or null.
    unsafe { text_at(raylib::ffi::GetClipboardText()) }
}

/// The UTF-8 text at `pointer`, if any.
///
/// # Safety
/// `pointer` is null or points to a NUL-terminated string.
unsafe fn text_at(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: not null, so a NUL-terminated string, as the caller promises.
    let text = unsafe { CStr::from_ptr(pointer) };
    text.to_str().ok().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    /// No text is none; text is read.
    #[test]
    fn a_missing_text_is_none() {
        // SAFETY: null, and a string kept alive over the call.
        assert_eq!(unsafe { text_at(std::ptr::null()) }, None);
        let ticket = CString::new("ticket").expect("text");
        assert_eq!(
            unsafe { text_at(ticket.as_ptr()) },
            Some("ticket".to_owned())
        );
    }
}
