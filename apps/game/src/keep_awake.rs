// SPDX-License-Identifier: GPL-3.0-or-later
//! The screensaver and screen lock held off while the game runs, as SDL does: a gamepad's input
//! is no user activity to the desktop. Linux asks `org.freedesktop.ScreenSaver` over D-Bus,
//! Windows sets the thread's execution state, macOS takes a power assertion.

use keepawake::KeepAwake;

/// The macOS bundle's identifier; Linux names the inhibit by it.
const APP_ID: &str = "io.github.wberger.open-pod";
const APP_NAME: &str = "open-pod";
const REASON: &str = "Playing";

/// The display kept on until the handle is dropped; `None` where the system refuses, e.g. without
/// a D-Bus session: the game runs on.
pub(crate) fn hold() -> Option<KeepAwake> {
    keepawake::Builder::default()
        .display(true)
        .reason(REASON)
        .app_name(APP_NAME)
        .app_reverse_domain(APP_ID)
        .create()
        .inspect_err(|error| log::warn!("screensaver not held off: {error}"))
        .ok()
}
