// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows: exports `src/gpu.rs`'s statics from the executable, which rustc does not do itself.

use std::{env, fs, path::Path};

const EXPORTS: [&str; 2] = [
    "NvOptimusEnablement",
    "AmdPowerXpressRequestHighPerformance",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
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
