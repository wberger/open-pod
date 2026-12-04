// SPDX-License-Identifier: GPL-3.0-or-later
//! What the vector tests share.

use open_pod_math::{Fixed, FixedVec3};
use open_pod_physics::{Car, PARTS, WHEELS};

/// Below this speed the original's skid flags read an uninitialised stack slot.
pub(crate) const SLOW_TYRE: Fixed = Fixed::from_raw(0xEA60);

/// The fields of `make_pair_vectors.snapshot`.
pub(crate) fn snapshot(car: &Car) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    let mut vec = |name: &str, v: FixedVec3| {
        for (axis, c) in ["x", "y", "z"].iter().zip([v.x, v.y, v.z]) {
            out.push((format!("{name}.{axis}"), c.raw()));
        }
    };
    vec("pos", car.pos);
    vec("X", car.rot[0]);
    vec("Y", car.rot[1]);
    vec("Z", car.rot[2]);
    vec("vel", car.vel);
    vec("omega", car.omega);
    vec("force", car.ext_force);
    vec("torque", car.ext_torque);
    for (name, value) in [
        ("rpmCmd", car.rpm_cmd.raw()),
        ("rpm", car.rpm.raw()),
        ("shiftTimer", car.shift_timer.raw()),
        ("brakeTimer", car.brake_timer.raw()),
        ("steerHold", car.steer_hold.raw()),
        ("stuck", car.stuck_timer()),
        ("gear", i32::from(car.gear)),
    ] {
        out.push((name.into(), value));
    }
    for i in 0..PARTS {
        let p = &car.parts[i];
        for (name, v) in [("pos", p.pos), ("vel", p.vel), ("n", p.normal)] {
            for (axis, c) in ["x", "y", "z"].iter().zip([v.x, v.y, v.z]) {
                out.push((format!("p{i}.{name}.{axis}"), c.raw()));
            }
        }
        for (name, value) in [
            ("offset.z", p.offset.z.raw()),
            ("steer", p.steer.raw()),
            ("spin", p.spin.raw()),
            ("suspVel", p.susp_vel.raw()),
            ("colDepth", p.col_depth.raw()),
            ("age", p.contact_age),
            ("skidHard", i32::from(p.skid_hard)),
            ("skidLight", i32::from(p.skid_light)),
            ("ground", i32::from(p.on_ground)),
        ] {
            out.push((format!("p{i}.{name}"), value));
        }
    }
    for (i, p) in car.parts[..WHEELS].iter().enumerate() {
        out.push((format!("p{i}.friction"), p.wheel_friction.raw()));
        out.push((format!("p{i}.gripX"), p.grip_x.raw()));
        out.push((format!("p{i}.gripY"), p.grip_y.raw()));
    }
    for (z, piece) in car.damage.pieces.iter().enumerate() {
        out.push((format!("zone{z}.state"), i32::from(piece.state)));
        out.push((format!("zone{z}.hp"), piece.hit_points));
    }
    out
}
