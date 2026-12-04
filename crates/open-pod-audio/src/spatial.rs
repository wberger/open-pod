// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a sound comes from: the game's own formulas, in floats, as nothing depends on the last
//! bit.

/// Volume at no distance, and the distance it takes to halve: `2032 / (d + 16)`.
const VOLUME_NUMERATOR: f32 = 2032.0;
const VOLUME_DISTANCE: f32 = 16.0;
const MAX_VOLUME: f32 = 127.0;
/// Pan at the centre, and its range.
const PAN_CENTRE: f32 = 64.0;
const MAX_PAN: f32 = 127.0;
/// Closer than this, a sound has no direction.
const LEAST_DISTANCE: f32 = 1.0 / 256.0;
/// `sample · vol · (128 − pan) / 16384`, with both at their scale.
const GAIN_SCALE: f32 = 16384.0;
const PAN_SCALE: f32 = 128.0;

/// The game's cheap length: the larger, and half the smaller.
fn approximate(a: f32, b: f32) -> f32 {
    let (a, b) = (a.abs(), b.abs());
    a.max(b) + a.min(b) / 2.0
}

fn approximate_3d(v: [f32; 3]) -> f32 {
    approximate(approximate(v[0], v[1]), v[2])
}

/// Volume at this offset from the listener, 0 to 127.
#[must_use]
pub fn gain_of(offset: [f32; 3]) -> f32 {
    (VOLUME_NUMERATOR / (approximate_3d(offset) + VOLUME_DISTANCE)).min(MAX_VOLUME)
}

/// Pan at this offset, 0 to 127, by the listener's right axis, in the ground plane only.
#[must_use]
pub fn pan_of(offset: [f32; 3], right: [f32; 3]) -> f32 {
    let distance = (offset[0] * offset[0] + offset[1] * offset[1]).sqrt();
    if distance < LEAST_DISTANCE {
        return PAN_CENTRE;
    }
    let side = (offset[0] * right[0] + offset[1] * right[1]) / distance;
    let pan = if side < -0.5 {
        112.0 + 128.0 * side
    } else if side < 0.5 {
        PAN_CENTRE + 32.0 * side
    } else {
        16.0 + 128.0 * side
    };
    pan.clamp(0.0, MAX_PAN)
}

/// How far behind the listener the rear is measured from, in units (the axis `<< 2`).
const REAR_POINT: f32 = 4.0;
/// The rear value at the listener's side, and where it is when the point coincides.
const REAR_BASE: f32 = 10.0;
const REAR_SCALE: f32 = 128.0;
const REAR_UNDEFINED: f32 = 64.0;
const MAX_REAR: f32 = 127.0;

/// How far behind the listener a sound is, 0 to 127, for the Dolby mixer: `10 − 128·(Δ'·fwd)/|Δ'|`,
/// with `Δ'` from a point 4 units behind the listener, in the ground plane, and the game's cheap
/// length.
#[must_use]
pub fn rear_of(offset: [f32; 3], forward: [f32; 3]) -> f32 {
    let from = [
        offset[0] + REAR_POINT * forward[0],
        offset[1] + REAR_POINT * forward[1],
    ];
    let distance = approximate(from[0], from[1]);
    if distance == 0.0 {
        return REAR_UNDEFINED;
    }
    let ahead = (from[0] * forward[0] + from[1] * forward[1]) / distance;
    (REAR_BASE - REAR_SCALE * ahead).clamp(0.0, MAX_REAR)
}

/// Speed of sound, in units per second (300 times the distance).
const SPEED_OF_SOUND: f32 = 300.0;
/// The shift is kept within an octave either way. The game has no such bound: towards the speed of
/// sound its formula runs off, and a crash can throw the car's velocity there for a tick.
const DOPPLER_RANGE: (f32, f32) = (0.5, 2.0);

/// Pitch factor of a source moving relative to the listener:
/// `(c·|Δ| − Δ·v_source) / (c·|Δ| − Δ·v_listener)`, with `Δ` from the listener to the source. 1 for
/// a source that moves with the listener, such as the listener's own car.
#[must_use]
pub fn doppler(offset: [f32; 3], source: [f32; 3], listener: [f32; 3]) -> f32 {
    let distance = offset.iter().map(|v| v * v).sum::<f32>().sqrt();
    if distance < LEAST_DISTANCE {
        return 1.0;
    }
    let along = |velocity: [f32; 3]| -> f32 { (0..3).map(|i| offset[i] * velocity[i]).sum() };
    let reach = SPEED_OF_SOUND * distance;
    let factor = (reach - along(source)) / (reach - along(listener));
    if factor.is_finite() {
        factor.clamp(DOPPLER_RANGE.0, DOPPLER_RANGE.1)
    } else {
        1.0
    }
}

/// Left and right gain of a volume and a pan, at the game's level.
#[must_use]
pub fn stereo_gains(volume: f32, pan: f32) -> (f32, f32) {
    (
        volume * (PAN_SCALE - pan) / GAIN_SCALE,
        volume * pan / GAIN_SCALE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: [f32; 3] = [0.0, -1.0, 0.0];

    const FORWARD: [f32; 3] = [1.0, 0.0, 0.0];

    /// Ahead and beside: no rear; behind: all of it; at the point behind: undefined, 64.
    #[test]
    fn rear_grows_behind_the_listener() {
        assert_eq!(rear_of([10.0, 0.0, 0.0], FORWARD), 0.0);
        assert_eq!(rear_of([0.0, 10.0, 0.0], FORWARD), 0.0);
        assert_eq!(rear_of([-10.0, 0.0, 5.0], FORWARD), 127.0);
        assert_eq!(rear_of([-4.0, 0.0, 0.0], FORWARD), 64.0);
        // Δ' = (−8, 8): the cheap length 12, so 10 + 128·8/12.
        assert!((rear_of([-12.0, 8.0, 0.0], FORWARD) - (10.0 + 128.0 * 8.0 / 12.0)).abs() < 1e-3);
    }

    #[test]
    fn volume_falls_with_distance_as_the_game_has_it() {
        assert_eq!(gain_of([0.0; 3]), 127.0);
        // The game's documented halving: 16 units away.
        assert_eq!(gain_of([16.0, 0.0, 0.0]), 63.5);
        // The cheap length counts half of the smaller side.
        assert_eq!(gain_of([16.0, 16.0, 0.0]), 2032.0 / 40.0);
    }

    #[test]
    fn pan_has_no_jump_where_its_formula_changes() {
        let at = |side: f32| {
            let along = (1.0 - side * side).sqrt();
            pan_of([along, -side, 0.0], RIGHT)
        };
        assert!((at(0.4999) - at(0.5001)).abs() < 0.1);
        assert!((at(-0.4999) - at(-0.5001)).abs() < 0.1);
    }

    #[test]
    fn pan_follows_the_side() {
        assert_eq!(pan_of([0.0; 3], RIGHT), PAN_CENTRE);
        assert_eq!(pan_of([10.0, 0.0, 0.0], RIGHT), PAN_CENTRE);
        assert!(pan_of([0.0, -10.0, 0.0], RIGHT) > 120.0);
        assert!(pan_of([0.0, 10.0, 0.0], RIGHT) < 8.0);
    }

    #[test]
    fn doppler_raises_the_pitch_of_what_one_drives_towards() {
        let ahead = [100.0, 0.0, 0.0];
        let towards = [60.0, 0.0, 0.0];
        assert_eq!(doppler(ahead, [0.0; 3], [0.0; 3]), 1.0);
        // 1 / (1 − 60/300).
        assert!((doppler(ahead, [0.0; 3], towards) - 1.25).abs() < 1e-5);
        assert!(doppler(ahead, [0.0; 3], [-60.0, 0.0, 0.0]) < 1.0);
    }

    #[test]
    fn doppler_is_one_for_a_source_moving_with_the_listener() {
        let velocity = [50.0, 20.0, 0.0];
        assert_eq!(doppler([10.0, 3.0, 1.0], velocity, velocity), 1.0);
    }

    #[test]
    fn doppler_stays_within_an_octave() {
        let ahead = [100.0, 0.0, 0.0];
        assert_eq!(doppler(ahead, [0.0; 3], [300.0, 0.0, 0.0]), 1.0);
        assert_eq!(doppler(ahead, [0.0; 3], [290.0, 0.0, 0.0]), 2.0);
    }

    #[test]
    fn stereo_gains_share_by_pan() {
        let (left, right) = stereo_gains(127.0, PAN_CENTRE);
        assert_eq!(left, right);
        // The game's level: half of full scale, at most, at the centre.
        assert!((left - 0.496).abs() < 0.001);
        let (left, right) = stereo_gains(127.0, 0.0);
        assert_eq!(right, 0.0);
        assert!(left > 0.99);
    }
}
