// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel's time formats, `mm'ss"cc`.

use open_pod_math::Fixed;

const HUNDREDTHS_PER_SECOND: i32 = 100;
const SECONDS_PER_MINUTE: i32 = 60;
const MINUTES_SHOWN: i32 = 100;

/// A running time: hundredths cut off, from the 16.16 value in two 8-bit steps.
///
/// `71.25 s → 01'11"25`; `52.0299 s → 00'52"02`.
#[must_use]
pub fn running(time: Fixed) -> String {
    let hundredths = ((time.raw().wrapping_abs() >> 8) * HUNDREDTHS_PER_SECOND) >> 8;
    let seconds = hundredths / HUNDREDTHS_PER_SECOND;
    format!(
        "{:02}'{:02}\"{:02}",
        seconds / SECONDS_PER_MINUTE % MINUTES_SHOWN,
        seconds % SECONDS_PER_MINUTE,
        hundredths % HUNDREDTHS_PER_SECOND
    )
}

/// A finished time: minutes and seconds cut off, hundredths rounded, a rounded 100 carried.
///
/// `49.37 s → 00'49"37`; `59.996 s → 01'00"00`.
#[must_use]
pub fn finished(time: Fixed) -> String {
    const SECOND: i64 = 1 << 16;
    const MINUTE: i64 = SECONDS_PER_MINUTE as i64 * SECOND;
    let raw = i64::from(time.raw()).max(0);
    let mut minutes = raw / MINUTE;
    let rest = raw - minutes * MINUTE;
    let mut seconds = rest / SECOND;
    let fraction = rest - seconds * SECOND;
    let hundred = i64::from(HUNDREDTHS_PER_SECOND);
    let mut hundredths = (fraction * hundred + SECOND / 2) / SECOND;
    if hundredths >= hundred {
        seconds += 1;
        hundredths -= hundred;
    }
    if seconds >= i64::from(SECONDS_PER_MINUTE) {
        minutes += 1;
        seconds -= i64::from(SECONDS_PER_MINUTE);
    }
    format!("{minutes:02}'{seconds:02}\"{hundredths:02}")
}

/// A race total in the ranking: the finished time with its leading zeros turned into spaces,
/// `  2'30"50`; the ranking cuts it to seven characters.
#[must_use]
pub fn total(time: Fixed) -> String {
    let full = finished(time);
    let digits: Vec<char> = full.chars().collect();
    if digits[0] > '0' {
        format!(" {full}")
    } else if digits[1] > '0' {
        format!("  {}", &full[1..])
    } else {
        format!("    {}", &full[3..])
    }
}

/// A gap in seconds: signed, its minutes left out when 0, and `+ 00"00` for nothing at all.
#[must_use]
pub fn gap(time: Fixed) -> String {
    const NOTHING: &str = "+ 00\"00";
    const NO_MINUTES: &str = "00'";
    let shown = match time.raw().signum() {
        0 => String::new(),
        sign => {
            let (prefix, size) = if sign > 0 {
                ("+ ", time)
            } else {
                ("- ", -time)
            };
            let full = finished(size);
            format!("{prefix}{}", full.strip_prefix(NO_MINUTES).unwrap_or(&full))
        }
    };
    if shown.len() < 3 {
        NOTHING.to_owned()
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(s: f64) -> Fixed {
        Fixed::from_raw((s * 65536.0) as i32)
    }

    #[test]
    fn a_running_time_cuts_the_hundredths() {
        assert_eq!(running(seconds(71.25)), "01'11\"25");
        assert_eq!(running(seconds(52.03)), "00'52\"02");
        assert_eq!(running(Fixed::ZERO), "00'00\"00");
    }

    #[test]
    fn totals_and_gaps_read_as_the_ranking_shows_them() {
        assert_eq!(total(seconds(150.5)), "  2'30\"50");
        assert_eq!(total(seconds(30.5)), "    30\"50");
        assert_eq!(gap(seconds(1.25)), "+ 01\"25");
        assert_eq!(gap(seconds(-61.0)), "- 01'01\"00");
        assert_eq!(gap(Fixed::ZERO), "+ 00\"00");
    }

    #[test]
    fn a_finished_time_rounds_and_carries() {
        assert_eq!(finished(seconds(49.37)), "00'49\"37");
        assert_eq!(finished(seconds(59.996)), "01'00\"00");
        assert_eq!(finished(seconds(77.92)), "01'17\"92");
        assert_eq!(finished(Fixed::ZERO), "00'00\"00");
    }
}
