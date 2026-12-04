// SPDX-License-Identifier: GPL-3.0-or-later
//! Recorded runs of the original game, which some tests compare the port with. They are not
//! part of the repository: the tests that need them are skipped without them.

use std::env;
use std::fs;
use std::path::Path;

/// Environment variable that points at the directory of the recordings.
pub const VECTORS_DIR_ENV: &str = "OPEN_POD_VECTORS_DIR";

/// The recording `name` from `$OPEN_POD_VECTORS_DIR`; `None`, said on stderr, without it.
#[must_use]
pub fn recording(name: &str) -> Option<Vec<u8>> {
    let bytes =
        env::var_os(VECTORS_DIR_ENV).and_then(|dir| fs::read(Path::new(&dir).join(name)).ok());
    if bytes.is_none() {
        eprintln!("no recording {name}: skipped");
    }
    bytes
}

/// The bytes of a [`recording`], or returns from the test: it is skipped without them.
#[macro_export]
macro_rules! recorded {
    ($name:expr) => {
        match $crate::recording($name) {
            Some(bytes) => bytes,
            None => return,
        }
    };
}

/// The text of a [`recording`], or returns from the test.
#[macro_export]
macro_rules! recorded_text {
    ($name:expr) => {
        String::from_utf8($crate::recorded!($name)).expect("a UTF-8 recording")
    };
}
