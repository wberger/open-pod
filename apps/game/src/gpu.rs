// SPDX-License-Identifier: GPL-3.0-or-later
//! Hybrid-graphics laptops: the exports the GPU drivers look for at start, asking for the
//! dedicated GPU instead of the integrated one. `build.rs` exports them; the user's choice in
//! Windows' graphics settings still wins.

#![allow(unsafe_code, non_upper_case_globals)]

/// NVIDIA Optimus.
#[unsafe(no_mangle)]
#[used]
pub(crate) static NvOptimusEnablement: u32 = 1;

/// AMD switchable graphics.
#[unsafe(no_mangle)]
#[used]
pub(crate) static AmdPowerXpressRequestHighPerformance: i32 = 1;
