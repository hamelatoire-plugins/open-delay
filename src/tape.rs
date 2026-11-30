//! The tape character in the loop (ADR 0006): wow and flutter, which wobble the delay time and
//! so the echoes' pitch, and a soft saturation that rounds off each repeat's peaks.

use std::f64::consts::TAU;

/// How far the slow wow moves the delay at full amount, in ms.
const WOW_MS: f32 = 6.0;
/// How far the fast flutter moves it, in ms.
const FLUTTER_MS: f32 = 0.12;
const WOW_HZ: f64 = 0.55;
/// A slower drift under the wow, at a rate that never lines up with it, so the wobble doesn't
/// repeat bar after bar.
const DRIFT_HZ: f64 = 0.13;
const FLUTTER_HZ: f64 = 6.3;

/// The most wow and flutter can add to the delay, in ms.
pub const MAX_WOBBLE_MS: f32 = WOW_MS + 2.0 * FLUTTER_MS;

/// The transport's wobble. Both channels share it, like the two tracks of one tape.
#[derive(Clone, Debug, Default)]
pub struct Wobble {
    wow: f64,
    drift: f64,
    flutter: f64,
}

impl Wobble {
    /// How much longer the delay is this sample, in ms, at an amount of 0 to 1, then advances
    /// by one sample. Always 0 or more, so the wobble never shortens the delay below its time.
    #[inline]
    pub fn next_ms(&mut self, amount: f32, sample_rate: f32) -> f32 {
        let wow = 0.5 + 0.35 * (TAU * self.wow).sin() as f32 + 0.15 * (TAU * self.drift).sin() as f32;
        let flutter = 1.0 + (TAU * self.flutter).sin() as f32;
        let step = 1.0 / sample_rate as f64;
        self.wow = (self.wow + WOW_HZ * step).fract();
        self.drift = (self.drift + DRIFT_HZ * step).fract();
        self.flutter = (self.flutter + FLUTTER_HZ * step).fract();
        amount.clamp(0.0, 1.0) * (WOW_MS * wow + FLUTTER_MS * flutter)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The drive's gain at an amount of 0 to 1: up to +12 dB into the curve.
fn drive_gain(amount: f32) -> f32 {
    1.0 + 3.0 * amount.clamp(0.0, 1.0)
}

/// The soft saturation: `tanh` of the driven signal, scaled back down by the drive, so quiet
/// repeats pass at unity and only the peaks are rounded off. It never adds gain, which keeps
/// the loop stable however hard it's driven. At 0 the signal passes untouched.
#[inline]
pub fn saturate(x: f32, amount: f32) -> f32 {
    if amount <= 0.0 {
        return x;
    }
    let g = drive_gain(amount);
    (g * x).tanh() / g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wobble_stays_in_range_and_is_off_at_zero() {
        let mut w = Wobble::default();
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for _ in 0..48_000 * 10 {
            let ms = w.next_ms(1.0, 48_000.0);
            lo = lo.min(ms);
            hi = hi.max(ms);
        }
        assert!(lo >= 0.0 && hi <= MAX_WOBBLE_MS, "{lo} {hi}");
        assert!(hi - lo > 4.0, "{lo} {hi}");
        let mut w = Wobble::default();
        assert!((0..10_000).all(|_| w.next_ms(0.0, 48_000.0) == 0.0));
    }

    #[test]
    fn wobble_bends_the_pitch_by_a_few_cents() {
        // The pitch moves by the delay's rate of change: 1 ms per second is 0.1%, ~1.7 cents.
        let sr = 48_000.0;
        let mut w = Wobble::default();
        let mut last = w.next_ms(1.0, sr);
        let mut fastest: f32 = 0.0;
        for _ in 0..(sr as usize * 10) {
            let ms = w.next_ms(1.0, sr);
            fastest = fastest.max((ms - last).abs() * sr / 1000.0);
            last = ms;
        }
        let cents = 1200.0 * (1.0 + fastest).log2();
        assert!(cents > 10.0 && cents < 40.0, "{cents}");
    }

    #[test]
    fn saturation_is_transparent_when_off_and_never_adds_gain() {
        for x in [-2.0, -0.3, 0.0, 1e-30, 0.7, 5.0] {
            assert_eq!(saturate(x, 0.0), x);
        }
        for amount in [0.1, 0.5, 1.0] {
            for i in -400..=400 {
                let x = i as f32 / 100.0;
                assert!(saturate(x, amount).abs() <= x.abs() + 1e-7);
            }
            // Quiet signals pass at nearly unity.
            assert!((saturate(0.01, amount) / 0.01 - 1.0).abs() < 0.03);
        }
        // Full drive holds a loud peak to well under its level.
        assert!(saturate(1.0, 1.0) < 0.3);
    }
}
