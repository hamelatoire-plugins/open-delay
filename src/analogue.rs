//! The bucket-brigade (BBD) voicing of the loop (ADR 0022).
//!
//! A BBD delay passes the signal down a chain of capacitors, one step per tick of its clock, so
//! the clock sets the delay: `stages / delay`. The chip samples and holds at that clock, with an
//! anti-alias low-pass before it and a reconstruction low-pass after it, and both filters have
//! to sit below half the clock. A long delay runs the clock slowly, so its repeats are darker.
//! That band limit is the BBD's sound; the compander's noise and the clock's feedthrough are not
//! modelled.
//!
//! Zero latency and allocation-free: two filters and a held value per channel.

use crate::line::LowPass;

/// The brigade's stages, a 4096-stage chip as in the pedalboard's delay (ADR 0022).
pub const BBD_STAGES: f32 = 4096.0;
/// The band limit's ceiling, in Hz: a short delay's fast clock is still band-limited this far.
pub const BBD_TONE_HZ: f32 = 6_500.0;
/// The band limit's floor, in Hz. A real 4096-stage chip tops out near a second; past that the
/// clock-tracking limit would fall to a few hundred Hz, so it's held here to keep the repeats
/// recognisable on this plugin's four-second line.
pub const BBD_FLOOR_HZ: f32 = 800.0;

/// The band limit for a delay time: a little under the clock's Nyquist, between the floor and
/// the ceiling.
pub fn bbd_band_hz(time_ms: f32) -> f32 {
    let clock = BBD_STAGES / (time_ms.max(0.1) * 0.001);
    (0.45 * clock).clamp(BBD_FLOOR_HZ, BBD_TONE_HZ)
}

/// One channel's brigade around the delay line: `write` before the line, `read` after it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Brigade {
    anti_alias: LowPass,
    reconstruct: LowPass,
    hold: f32,
    phase: f32,
    /// Clock ticks per audio sample, at most one.
    rate: f32,
}

impl Brigade {
    /// Tunes the brigade to a delay time. Cheap when nothing changed.
    pub fn set(&mut self, time_ms: f32, sample_rate: f32) {
        let band = bbd_band_hz(time_ms);
        self.anti_alias.set(band, sample_rate);
        self.reconstruct.set(band, sample_rate);
        self.rate = (BBD_STAGES / (time_ms.max(0.1) * 0.001 * sample_rate)).min(1.0);
    }

    /// What goes into the line: the input, band-limited, then sampled and held at the clock.
    #[inline]
    pub fn write(&mut self, x: f32) -> f32 {
        let filtered = self.anti_alias.process(x);
        self.phase += self.rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.hold = filtered;
        }
        self.hold
    }

    /// What comes out of the line, smoothed by the reconstruction filter.
    #[inline]
    pub fn read(&mut self, y: f32) -> f32 {
        self.reconstruct.process(y)
    }

    pub fn reset(&mut self) {
        self.anti_alias.reset();
        self.reconstruct.reset();
        self.hold = 0.0;
        self.phase = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_delay_has_a_lower_band_limit() {
        assert_eq!(bbd_band_hz(50.0), BBD_TONE_HZ);
        let at_375 = bbd_band_hz(375.0);
        assert!((at_375 - 4_915.2).abs() < 1.0, "{at_375}");
        assert!(bbd_band_hz(700.0) < at_375);
        assert_eq!(bbd_band_hz(4_000.0), BBD_FLOOR_HZ);
    }

    #[test]
    fn the_clock_holds_samples_on_a_long_delay() {
        let mut b = Brigade::default();
        b.set(1_000.0, 48_000.0);
        // 4096 ticks over 48000 samples: a new value about every 11.7 samples.
        let mut changes = 0;
        let mut last = b.write(0.0);
        for i in 0..4_800 {
            let y = b.write((i as f32 * 0.01).sin());
            if y != last {
                changes += 1;
            }
            last = y;
        }
        assert!((405..=415).contains(&changes), "{changes}");
    }

    #[test]
    fn a_short_delay_clocks_every_sample() {
        let mut b = Brigade::default();
        b.set(20.0, 48_000.0);
        let mut last = 0.0;
        for i in 1..1_000 {
            let y = b.write(i as f32);
            assert!(y > last);
            last = y;
        }
    }
}
