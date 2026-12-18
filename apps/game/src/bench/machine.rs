// SPDX-License-Identifier: GPL-3.0-or-later
//! The machine a benchmark ran on: what makes its times comparable. No user, host or folder names.

#[cfg(not(windows))]
use std::{fs, path::Path};

use raylib::prelude::*;

use super::gl;

/// The build's commit (`build.rs`).
const COMMIT: &str = env!("OPEN_POD_COMMIT");
const UNKNOWN: &str = "unknown";

/// The window drawn to, and its display.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    width: i32,
    height: i32,
    refresh: i32,
}

impl Screen {
    pub(crate) fn of(rl: &RaylibHandle) -> Self {
        Self {
            width: rl.get_render_width(),
            height: rl.get_render_height(),
            refresh: get_monitor_refresh_rate(get_current_monitor()),
        }
    }
}

/// The machine as `name: value` notes.
pub(super) fn describe(screen: Screen) -> Vec<(&'static str, String)> {
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    let (gpu, driver) = gl::gpu();
    let Screen {
        width,
        height,
        refresh,
    } = screen;
    vec![
        ("commit", COMMIT.to_owned()),
        ("os", or_unknown(os())),
        ("cpu", or_unknown(cpu())),
        ("threads", threads.to_string()),
        ("power", or_unknown(power())),
        ("gpu", gpu),
        ("gl", driver),
        ("window", format!("{width}x{height} at {refresh} Hz")),
    ]
}

fn or_unknown(text: Option<String>) -> String {
    text.unwrap_or_else(|| UNKNOWN.to_owned())
}

/// The value of `name` in lines of `name<separator>value`.
#[cfg(not(windows))]
fn value_of(text: &str, name: &str, separator: char) -> Option<String> {
    text.lines()
        .filter_map(|line| line.split_once(separator))
        .find(|(key, _)| key.trim() == name)
        .map(|(_, value)| value.trim().trim_matches('"').to_owned())
}

#[cfg(not(windows))]
fn os() -> Option<String> {
    let release = fs::read_to_string("/etc/os-release").ok()?;
    let name = value_of(&release, "PRETTY_NAME", '=')?;
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    Some(format!("{name}, kernel {}", kernel.trim()))
}

#[cfg(not(windows))]
fn cpu() -> Option<String> {
    value_of(
        &fs::read_to_string("/proc/cpuinfo").ok()?,
        "model name",
        ':',
    )
}

/// The CPU governor, and whether a laptop is plugged in.
#[cfg(not(windows))]
fn power() -> Option<String> {
    let read = |path: &Path| fs::read_to_string(path).ok().map(|t| t.trim().to_owned());
    let governor = read(Path::new(
        "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor",
    ))?;
    let supplies = fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten();
    let mains = supplies
        .flatten()
        .filter(|supply| read(&supply.path().join("type")).as_deref() == Some("Mains"))
        .find_map(|supply| read(&supply.path().join("online")));
    let source = match mains.as_deref() {
        Some("1") => ", mains",
        Some(_) => ", battery",
        None => "",
    };
    Some(governor + source)
}

/// What a Windows command prints.
#[cfg(windows)]
fn printed(program: &str, arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(arguments)
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()).filter(|text| !text.is_empty())
}

#[cfg(windows)]
fn os() -> Option<String> {
    printed("cmd", &["/c", "ver"])
}

#[cfg(windows)]
fn cpu() -> Option<String> {
    const KEY: &str = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0";
    const KIND: &str = "REG_SZ";
    let text = printed("reg", &["query", KEY, "/v", "ProcessorNameString"])?;
    Some(text.split_once(KIND)?.1.trim().to_owned())
}

/// Whether a laptop is plugged in.
#[cfg(windows)]
#[allow(unsafe_code)]
fn power_source() -> &'static str {
    /// `SYSTEM_POWER_STATUS`.
    #[repr(C)]
    #[derive(Default)]
    struct PowerStatus {
        /// 0 on battery, 1 on mains, else unknown.
        ac_line: u8,
        battery: [u8; 3],
        battery_seconds: [u32; 2],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
    }

    let mut status = PowerStatus::default();
    // SAFETY: the structure Windows fills, laid out as its own.
    let told = unsafe { GetSystemPowerStatus(&raw mut status) } != 0;
    match status.ac_line {
        0 if told => ", battery",
        1 => ", mains",
        _ => "",
    }
}

/// The active power plan, and whether a laptop is plugged in.
#[cfg(windows)]
fn power() -> Option<String> {
    // "Power Scheme GUID: 8c5e7fda-…  (High performance)"
    let text = printed("powercfg", &["/getactivescheme"])?;
    let (_, name) = text.split_once('(')?;
    Some(name.trim_end_matches(')').to_owned() + power_source())
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_by_name() {
        let release = "NAME=\"X\"\nPRETTY_NAME=\"X Linux 3\"\n";
        assert_eq!(
            value_of(release, "PRETTY_NAME", '='),
            Some("X Linux 3".to_owned())
        );
        let cpuinfo = "processor\t: 0\nmodel name\t: A CPU\n";
        assert_eq!(
            value_of(cpuinfo, "model name", ':'),
            Some("A CPU".to_owned())
        );
    }
}
