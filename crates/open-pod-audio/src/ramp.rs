// SPDX-License-Identifier: GPL-3.0-or-later
//! A value that moves to its target sample by sample: what keeps levels from jumping.

/// A value on its way to a target, sample by sample.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ramp {
    pub(crate) value: f32,
    step: f32,
    pub(crate) remaining: u32,
}

impl Ramp {
    pub(crate) fn at(value: f32) -> Self {
        Self {
            value,
            step: 0.0,
            remaining: 0,
        }
    }

    pub(crate) fn to(&mut self, target: f32, frames: u32) {
        self.step = (target - self.value) / frames.max(1) as f32;
        self.remaining = frames.max(1);
    }

    pub(crate) fn advance(&mut self) -> f32 {
        if self.remaining > 0 {
            self.value += self.step;
            self.remaining -= 1;
        }
        self.value
    }
}
