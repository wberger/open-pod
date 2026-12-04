// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the numeric helpers with results of the original routines.

use open_pod_math::{Fixed, FixedVec3, cos, exp2, hypot, sin};

fn fx(raw: i64) -> Fixed {
    Fixed::from_raw(raw as i32)
}

fn vec3(raw: &[i64]) -> FixedVec3 {
    FixedVec3::new(fx(raw[0]), fx(raw[1]), fx(raw[2]))
}

#[test]
fn helpers_match_the_original_code() {
    let vectors = open_pod_data::recorded_text!("helpers.txt");
    let mut mismatches = Vec::new();
    for line in vectors.lines() {
        let (op, rest) = line.split_once(' ').expect("op and values");
        let n: Vec<i64> = rest
            .split(' ')
            .map(|v| v.parse().expect("number"))
            .collect();
        let ok = match op {
            "dot" => vec3(&n[0..3]).dot(vec3(&n[3..6])) == fx(n[6]),
            "cross" => vec3(&n[0..3]).cross(vec3(&n[3..6])) == vec3(&n[6..9]),
            "scale" => vec3(&n[0..3]).scale(fx(n[3])) == vec3(&n[4..7]),
            "length" => vec3(&n[0..3]).length() == fx(n[3]),
            "normalize" => {
                let mut v = vec3(&n[0..3]);
                let length = v.normalize_len();
                v == vec3(&n[3..6]) && length == fx(n[6])
            }
            "unit" => {
                let mut v = vec3(&n[0..3]);
                v.normalize();
                v == vec3(&n[3..6])
            }
            "sincos" => sin(fx(n[0])) == fx(n[1]) && cos(fx(n[0])) == fx(n[2]),
            "exp2" => exp2(fx(n[0])) == fx(n[1]),
            "hypot" => hypot(fx(n[0]), fx(n[1])) == fx(n[2]),
            "squares" => {
                let mut v = vec3(&n[0..3]);
                let length = v.normalize_len_by_squares();
                v == vec3(&n[3..6]) && length == fx(n[6])
            }
            other => panic!("unknown operation {other}"),
        };
        if !ok {
            mismatches.push(line);
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches of {}, first: {:?}",
        mismatches.len(),
        vectors.lines().count(),
        &mismatches[..mismatches.len().min(8)]
    );
}
