// SPDX-License-Identifier: GPL-3.0-or-later
//! How a source's value becomes an amount: the original's response curves (§4.2). Pads' sticks
//! answer as the original's joystick, but steer softer; their triggers as pedals.

use crate::bindings::Source;

/// What a source is, for its shaping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Response {
    /// Keys and buttons: on or off.
    Digital,
    /// A trigger: an amount, as a pedal.
    Trigger,
    /// Half of a stick axis, from the centre.
    Stick,
}

const fn response(source: Source) -> Response {
    match source {
        Source::PadButton { button, .. } if button.is_analog() => Response::Trigger,
        Source::Key(_) | Source::PadButton { .. } => Response::Digital,
        Source::PadAxis { .. } => Response::Stick,
    }
}

/// From this value a digital source counts as down.
const DIGITAL_ON: f32 = 0.5;
/// A trigger's travel taken as rest: worn or not, triggers rest a little above 0 (an Xbox
/// pad: 0.001), which would hold the throttle and brake on the engine.
const TRIGGER_DEAD_ZONE: f32 = 0.05;
/// The joystick's throttle is full at half travel (twice the deflection).
const STICK_PEDAL_GAIN: f32 = 2.0;
/// A stick steers by its deflection squared. *Port:* the original's joystick uses the fourth power,
/// steep near the edge and twitchy on a pad.
const STICK_STEERING_POWER: i32 = 2;

/// The source gives an amount.
pub(crate) const fn is_analog(source: Source) -> bool {
    !matches!(response(source), Response::Digital)
}

/// The action is held: a digital source past half, an analog one at all (the devices' dead
/// zones keep the rest at 0).
pub(crate) fn is_on(source: Source, value: f32) -> bool {
    if is_analog(source) {
        travel(source, value) > 0.0
    } else {
        value >= DIGITAL_ON
    }
}

/// A steering half, 0 … 1.
pub(crate) fn steering(source: Source, value: f32) -> f32 {
    match response(source) {
        Response::Stick => value.powi(STICK_STEERING_POWER),
        Response::Trigger => travel(source, value),
        Response::Digital => value,
    }
}

/// A pedal, 0 … 1.
pub(crate) fn pedal(source: Source, value: f32) -> f32 {
    match response(source) {
        Response::Stick => (value * STICK_PEDAL_GAIN).min(1.0),
        Response::Trigger => travel(source, value),
        Response::Digital => value,
    }
}

/// A trigger's travel past its dead zone, 0 … 1; other sources as they are.
fn travel(source: Source, value: f32) -> f32 {
    match response(source) {
        Response::Trigger => {
            ((value - TRIGGER_DEAD_ZONE) / (1.0 - TRIGGER_DEAD_ZONE)).clamp(0.0, 1.0)
        }
        Response::Stick | Response::Digital => value,
    }
}
