// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_pbdf::Reader;

use crate::{Parse, ParseContext, Result};

/// The five setup-menu values stored in every car file (0–100 each).
///
/// They drive the advanced-settings editor only; the stock physics ignores them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CarSettings {
    /// Acceleration.
    pub accelerate: i32,
    /// Brakes.
    pub brakes: i32,
    /// Grip.
    pub grip: i32,
    /// Handling.
    pub handling: i32,
    /// Top speed.
    pub speed: i32,
}

impl CarSettings {
    /// The game refuses cars whose values sum to more than this.
    pub const MAX_TOTAL: i32 = 300;

    /// Sum of all values.
    pub fn total(&self) -> i32 {
        self.accelerate + self.brakes + self.grip + self.handling + self.speed
    }

    /// Returns `true` if every value is in 0–100 and the total is allowed.
    pub fn is_valid(&self) -> bool {
        [
            self.accelerate,
            self.brakes,
            self.grip,
            self.handling,
            self.speed,
        ]
        .iter()
        .all(|v| (0..=100).contains(v))
            && self.total() <= Self::MAX_TOTAL
    }
}

impl Parse for CarSettings {
    fn parse(r: &mut Reader<'_>, _ctx: ParseContext) -> Result<Self> {
        Ok(Self {
            accelerate: r.i32()?,
            brakes: r.i32()?,
            grip: r.i32()?,
            handling: r.i32()?,
            speed: r.i32()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validity() {
        let s = CarSettings {
            accelerate: 97,
            brakes: 36,
            grip: 62,
            handling: 65,
            speed: 40,
        };
        assert_eq!(s.total(), 300);
        assert!(s.is_valid());
        assert!(
            !CarSettings {
                accelerate: 101,
                ..s
            }
            .is_valid()
        );
        assert!(!CarSettings { speed: 41, ..s }.is_valid());
    }
}
