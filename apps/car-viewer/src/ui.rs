// SPDX-License-Identifier: GPL-3.0-or-later
use open_pod_data::CarEntry;
use open_pod_formats::car::{Car, CarPart};
use open_pod_mesh::light::RenderProfile;
use raylib::prelude::*;

use crate::app_state::AppState;
use crate::input::{KEY_BINDINGS, describe};

const FONT_SIZE: i32 = 18;
const LINE_HEIGHT: i32 = 22;
const MARGIN: i32 = 12;
const PANEL_WIDTH: i32 = 430;
const SPARKLINE_HEIGHT: i32 = 60;
const PANEL_BG: Color = Color::new(0, 0, 0, 160);
const TEXT: Color = Color::RAYWHITE;
const ERROR: Color = Color::new(255, 110, 110, 255);

/// What the 2-D overlay shows about the current car.
pub(crate) enum CarInfo<'a> {
    Loaded(&'a Car),
    Failed(&'a str),
}

/// Draws the overlay: info panel (optional), status line and key help.
pub(crate) fn draw(
    d: &mut RaylibDrawHandle<'_>,
    entry: &CarEntry,
    info: &CarInfo<'_>,
    state: &AppState,
) {
    let height = d.get_screen_height();
    if state.info {
        match info {
            CarInfo::Loaded(car) => draw_panel(d, entry, car),
            CarInfo::Failed(message) => {
                d.draw_text(
                    &format!("{}: {message}", entry.path()),
                    MARGIN,
                    MARGIN,
                    FONT_SIZE,
                    ERROR,
                );
            }
        }
    }
    d.draw_text(
        &status_line(state),
        MARGIN,
        height - 2 * LINE_HEIGHT,
        FONT_SIZE,
        TEXT,
    );
    d.draw_text(
        &help_line(),
        MARGIN,
        height - LINE_HEIGHT,
        FONT_SIZE - 2,
        Color::LIGHTGRAY,
    );
}

fn draw_panel(d: &mut RaylibDrawHandle<'_>, entry: &CarEntry, car: &Car) {
    let lines = info_lines(entry, car);
    let text_height = lines.len() as i32 * LINE_HEIGHT;
    let panel_height = text_height + SPARKLINE_HEIGHT + 3 * MARGIN;
    d.draw_rectangle(MARGIN / 2, MARGIN / 2, PANEL_WIDTH, panel_height, PANEL_BG);
    for (i, line) in lines.iter().enumerate() {
        d.draw_text(
            line,
            MARGIN,
            MARGIN + i as i32 * LINE_HEIGHT,
            FONT_SIZE,
            TEXT,
        );
    }

    let curve: Vec<f32> = car.motor_curve.iter().map(|v| v.to_f32()).collect();
    let area = Rectangle::new(
        MARGIN as f32,
        (MARGIN + text_height + MARGIN) as f32,
        (PANEL_WIDTH - 2 * MARGIN) as f32,
        SPARKLINE_HEIGHT as f32,
    );
    d.draw_rectangle_lines_ex(area, 1.0, Color::GRAY);
    d.draw_line_strip(&sparkline(&curve, area), Color::ORANGE);
}

/// Text lines of the info panel.
fn info_lines(entry: &CarEntry, car: &Car) -> Vec<String> {
    let p = &car.params;
    let s = &car.settings;
    let forward = &p.ratios[1..=usize::from(p.gear_count).min(7)];
    let ratios: Vec<String> = forward
        .iter()
        .map(|r| format!("{:.2}", r.to_f32()))
        .collect();
    let radius = |part| p.part(part).radius.to_f32();
    vec![
        format!("{}   [{}]", car.name, entry.path()),
        format!(
            "Settings  acc {} brk {} grip {} hdl {} spd {}  ({}/{})",
            s.accelerate,
            s.brakes,
            s.grip,
            s.handling,
            s.speed,
            s.total(),
            open_pod_formats::car::CarSettings::MAX_TOTAL
        ),
        format!(
            "Drive     {:?}, {} gears, reverse {:.2}",
            p.transmission,
            p.gear_count,
            p.ratios[8].to_f32()
        ),
        format!("Ratios    {}", ratios.join(" ")),
        format!(
            "Mass      {:.0}  gravity x{:.2}",
            p.chassis_mass.to_f32(),
            p.gravity_factor.to_f32()
        ),
        format!(
            "Steering  max {:.1} deg, speed {:.2} rad/s",
            p.steer_max.to_f32().to_degrees(),
            p.steer_speed.to_f32()
        ),
        format!(
            "Wheels    radius front {:.3}, rear {:.3}",
            radius(CarPart::FrontRight),
            radius(CarPart::RearRight)
        ),
        format!(
            "Brakes    max {:.0}, front share {:.2}",
            p.brake_max.to_f32(),
            p.brake_balance.to_f32()
        ),
        format!("Torque curve ({} samples)", car.motor_curve.len()),
    ]
}

fn status_line(state: &AppState) -> String {
    let on_off = |b: bool| if b { "on" } else { "off" };
    format!(
        "{} | Damage {:?} | Detail {:?} | wheels {} | shadow {} | wireframe {}",
        match state.profile {
            RenderProfile::Software => "MMX look",
            RenderProfile::Glide => "3dfx look",
        },
        state.scene.damage,
        state.scene.detail,
        on_off(state.scene.wheels),
        on_off(state.scene.shadow),
        on_off(state.wireframe)
    )
}

fn help_line() -> String {
    let keys: Vec<String> = KEY_BINDINGS
        .iter()
        .map(|&(_, key, command)| format!("{key}: {}", describe(command)))
        .collect();
    format!(
        "{}  |  mouse: L-drag orbit, R-drag pan, wheel zoom",
        keys.join("  ")
    )
}

/// Maps `values` onto `area` (minimum at the bottom, maximum at the top).
fn sparkline(values: &[f32], area: Rectangle) -> Vec<Vector2> {
    let (min, max) = values
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
    let range = if max > min { max - min } else { 1.0 };
    let step = area.width / (values.len().max(2) - 1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            Vector2::new(
                area.x + i as f32 * step,
                area.y + area.height * (1.0 - (v - min) / range),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparkline_spans_the_area() {
        let area = Rectangle::new(10.0, 20.0, 100.0, 50.0);
        let points = sparkline(&[1.0, 3.0, 2.0], area);
        assert_eq!(points[0], Vector2::new(10.0, 70.0));
        assert_eq!(points[1], Vector2::new(60.0, 20.0));
        assert_eq!(points[2], Vector2::new(110.0, 45.0));
    }

    #[test]
    fn flat_sparkline_does_not_divide_by_zero() {
        let points = sparkline(&[5.0, 5.0], Rectangle::new(0.0, 0.0, 10.0, 10.0));
        assert!(points.iter().all(|p| p.y.is_finite()));
        assert_eq!(sparkline(&[], Rectangle::new(0.0, 0.0, 1.0, 1.0)).len(), 0);
    }

    #[test]
    fn help_mentions_every_binding() {
        let help = help_line();
        for (_, key, _) in KEY_BINDINGS {
            assert!(help.contains(key));
        }
    }
}
