// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows: exports `src/gpu.rs`'s statics from the executable, which rustc does not do itself.
//! Everywhere: the commit built, for the benchmarks' reports.

use std::{env, fs, path::Path, process::Command};

const EXPORTS: [&str; 2] = [
    "NvOptimusEnablement",
    "AmdPowerXpressRequestHighPerformance",
];

/// The commit, given where the build has no repository (a container).
const COMMIT: &str = "OPEN_POD_COMMIT";

/// What git prints for `arguments`.
fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed={COMMIT}");
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={log}");
    }
    let commit = env::var(COMMIT)
        .ok()
        .or_else(|| git(&["describe", "--always", "--dirty", "--exclude", "*"]))
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env={COMMIT}={commit}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for name in EXPORTS {
            println!("cargo:rustc-link-arg-bins=/EXPORT:{name},DATA");
        }
    } else {
        // MinGW's linker takes a module-definition file as an input.
        let def = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("exports.def");
        let mut text = String::from("EXPORTS\n");
        for name in EXPORTS {
            text.push_str(&["    ", name, " DATA\n"].concat());
        }
        fs::write(&def, text).expect("exports.def written");
        println!("cargo:rustc-link-arg-bins={}", def.display());
    }
}
