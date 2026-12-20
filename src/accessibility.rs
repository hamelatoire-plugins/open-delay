//! Keyboard control and the contrast arithmetic for the editor (ADR 0021).
//!
//! The editor draws its own controls, so the keyboard handling and the checks on the colours
//! live here, away from the painting. The palette itself stays in `editor.rs`; its tests sit
//! beside it so they read the real constants.

use egui::{Key, Ui};

/// The change in a control's normalized value for one arrow press.
pub const KEY_STEP: f32 = 0.01;

/// The change a focused knob or slider takes from the keyboard this frame, as a normalized
/// delta. Arrow keys step it, Page Up and Page Down step it ten times as far, and Shift steps
/// a tenth as far (the same fine steps the mouse gets from Shift). Callers check focus first.
pub fn key_step(ui: &Ui) -> f32 {
    ui.input(|i| {
        let mut steps = 0.0;
        if i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowRight) {
            steps += 1.0;
        }
        if i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowLeft) {
            steps -= 1.0;
        }
        if i.key_pressed(Key::PageUp) {
            steps += 10.0;
        }
        if i.key_pressed(Key::PageDown) {
            steps -= 10.0;
        }
        let fine = if i.modifiers.shift { 0.1 } else { 1.0 };
        steps * KEY_STEP * fine
    })
}

/// WCAG 2.x relative luminance of an sRGB colour.
pub fn luminance(c: [u8; 3]) -> f64 {
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG contrast ratio between two colours, from 1 to 21.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The smallest neutral grey whose contrast reaches `target` on every background, if any.
pub fn smallest_grey_for(target: f64, backgrounds: &[[u8; 3]]) -> Option<u8> {
    (0..=255u8).find(|&g| backgrounds.iter().all(|&bg| contrast([g, g, g], bg) >= target))
}

/// Machado, Oliveira and Fernandes (2009) colour-vision simulation at severity 1.0, in linear
/// RGB. `kind` is `"protan"`, `"deutan"` or `"tritan"`.
pub fn simulate(c: [u8; 3], kind: &str) -> [f64; 3] {
    let m: [[f64; 3]; 3] = match kind {
        "protan" => [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
        "deutan" => [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
        _ => [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]],
    };
    let lin = linear(c);
    [0, 1, 2].map(|i| (m[i][0] * lin[0] + m[i][1] * lin[1] + m[i][2] * lin[2]).clamp(0.0, 1.0))
}

/// The linear-light values of an sRGB colour.
pub fn linear(c: [u8; 3]) -> [f64; 3] {
    let f = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    [f(c[0]), f(c[1]), f(c[2])]
}

/// CIE L*a*b* of a linear-light colour.
pub fn lab(rgb_lin: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb_lin;
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIE76 colour difference between two linear-light colours.
pub fn delta_e(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (lab(a), lab(b));
    ((la[0] - lb[0]).powi(2) + (la[1] - lb[1]).powi(2) + (la[2] - lb[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_21_to_1() {
        assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
    }

    #[test]
    fn the_smallest_grey_that_passes_aa_on_a_dark_panel_is_found() {
        let g = smallest_grey_for(4.5, &[[0, 0, 0]]).unwrap();
        assert!(contrast([g, g, g], [0, 0, 0]) >= 4.5);
        assert!(contrast([g - 1, g - 1, g - 1], [0, 0, 0]) < 4.5);
    }

    #[test]
    fn a_colour_identical_to_itself_has_no_difference_under_simulation() {
        let c = [230, 70, 60];
        for kind in ["protan", "deutan", "tritan"] {
            assert!(delta_e(simulate(c, kind), simulate(c, kind)) < 1e-9);
        }
    }

    #[test]
    fn red_and_green_merge_for_a_deuteranope() {
        let (red, green) = ([200, 60, 60], [90, 160, 60]);
        assert!(delta_e(linear(red), linear(green)) > 40.0);
        assert!(delta_e(simulate(red, "deutan"), simulate(green, "deutan")) < 25.0);
    }
}
