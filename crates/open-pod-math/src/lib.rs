// SPDX-License-Identifier: GPL-3.0-or-later
//! Numeric primitives of the POD engine.
//!
//! The original game runs all of its simulation in signed 16.16 fixed point. This crate provides
//! that representation as a proper type so data parsers and — later — a bit-exact physics port can
//! share it. Floating point is only produced at the boundary via [`Fixed::to_f32`] and the optional
//! `glam` conversions.

mod fixed;
mod integer;
mod rand;
mod tables;
mod vector;
mod x87;

pub use fixed::Fixed;
pub use integer::hypot;
pub use rand::Rand;
pub use tables::{HALF_PI, cos, exp2, sin};
pub use vector::{FixedMat3, FixedVec3};
