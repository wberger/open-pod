// SPDX-License-Identifier: GPL-3.0-or-later
//! What hits a car in a tick, and how hard: for force feedback, as rumble. Only the views read
//! it; the simulation does not.

use open_pod_math::Fixed;

/// An impact on a car in a tick, with its strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Impact {
    /// A wheel against a steep wall: the length of all parts' impulses together.
    Wall(Fixed),
    /// Against another car or a track object: the impulse.
    Collision(Fixed),
    /// Back on the ground: the fastest suspension speed.
    Landing(Fixed),
    /// A wheel pushed out of the road: how far, along the car's up axis.
    Bump(Fixed),
}
