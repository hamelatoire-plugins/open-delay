//! The delay engine: one delay line per channel, read through a crossfading tap (ADR 0005),
//! with the low cut, high cut and tape saturation in the feedback loop (ADR 0006), the stereo,
//! ping-pong and dual routings (ADR 0007), then ducking, width and the dry/wet mix (ADR 0008).
//! The bucket-brigade voicing and the time modulation are ADR 0022; the bypass with trails is
//! ADR 0023.

use crate::analogue::Brigade;
use crate::line::{flush, DelayLine, HighPass, LowPass};
use crate::tape::{saturate, Wobble, MAX_WOBBLE_MS};
use std::f64::consts::TAU;

pub const MAX_CHANNELS: usize = 2;
pub const MIN_TIME_MS: f32 = 1.0;
/// The longest delay time, free or synced. A synced time longer than this (a bar below 60 BPM)
/// is held at it.
pub const MAX_TIME_MS: f32 = 4_000.0;
pub const MAX_FEEDBACK: f32 = 0.95;
/// The low cut's lowest setting turns it off.
pub const LOW_CUT_OFF_HZ: f32 = 20.0;
/// The high cut's highest setting turns it off.
pub const HIGH_CUT_OFF_HZ: f32 = 20_000.0;
/// How long a crossfade from the old delay time to the new one takes (ADR 0005).
pub const CROSSFADE_MS: f32 = 60.0;
/// The input level that ducks the echoes by the full duck amount (-12 dBFS).
pub const DUCK_FULL_LEVEL: f32 = 0.25;
const DUCK_ATTACK_MS: f32 = 10.0;
/// The ducking's release by default, in ms, and its range (ADR 0022).
pub const DUCK_RELEASE_MS: f32 = 250.0;
pub const MIN_DUCK_RELEASE_MS: f32 = 50.0;
pub const MAX_DUCK_RELEASE_MS: f32 = 2_000.0;
/// The modulation's deepest setting, in ms either way of its centre, and its rates (ADR 0022).
pub const MAX_MOD_MS: f32 = 2.0;
pub const MIN_MOD_HZ: f32 = 0.1;
pub const MAX_MOD_HZ: f32 = 5.0;
/// How long the input to the loop takes to fade when the plugin is bypassed (ADR 0023).
pub const BYPASS_FADE_MS: f32 = 10.0;
/// A trail parks once the echoes have stayed under this level for a lap of the loop plus
/// `TRAIL_QUIET_MS` (ADR 0023): -80 dB.
pub const TRAIL_PARK_LEVEL: f32 = 1e-4;
pub const TRAIL_QUIET_MS: f32 = 100.0;
/// The longest a trail rings, in ms, or four laps of the loop if that's longer. It then fades
/// out over `TRAIL_FADE_MS` instead of stopping.
pub const TRAIL_CAP_MS: f32 = 6_000.0;
pub const TRAIL_FADE_MS: f32 = 50.0;

/// How the two channels' delay lines are wired (ADR 0007).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Each channel echoes itself, both at the left time.
    Stereo,
    /// The input, summed to mono, goes into the left line, and each line feeds the other:
    /// echoes bounce left, right, left... at the left time.
    PingPong,
    /// Each channel echoes itself at its own time.
    Dual,
}

/// The settings that change only between blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockSettings {
    pub mode: Mode,
    /// The delay time of each channel, in ms (the right is only used in Dual).
    pub time_ms: [f32; MAX_CHANNELS],
    /// The loop voiced as a bucket brigade (ADR 0022).
    pub bbd: bool,
    /// The ducking's release, in ms.
    pub duck_release_ms: f32,
    /// The host's bypass (ADR 0023): the input stops feeding the loop and the dry passes.
    pub bypass: bool,
    /// Whether the echoes ring out when bypassed, or fade with the input.
    pub trails: bool,
}

impl Default for BlockSettings {
    fn default() -> Self {
        Self {
            mode: Mode::Stereo,
            time_ms: [250.0; MAX_CHANNELS],
            bbd: false,
            duck_release_ms: DUCK_RELEASE_MS,
            bypass: false,
            trails: true,
        }
    }
}

impl BlockSettings {
    /// The time each line is read at in this mode, clamped to the range.
    pub fn line_times_ms(&self) -> [f32; MAX_CHANNELS] {
        let clamp = |t: f32| if t.is_finite() { t.clamp(MIN_TIME_MS, MAX_TIME_MS) } else { MIN_TIME_MS };
        let left = clamp(self.time_ms[0]);
        match self.mode {
            Mode::Dual => [left, clamp(self.time_ms[1])],
            _ => [left, left],
        }
    }
}

/// The settings that are smoothed, so they can change every sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SampleSettings {
    /// 0 to 0.95.
    pub feedback: f32,
    /// At or below `LOW_CUT_OFF_HZ` it's off.
    pub low_cut_hz: f32,
    /// At or above `HIGH_CUT_OFF_HZ` it's off.
    pub high_cut_hz: f32,
    /// Wow and flutter, 0 to 1.
    pub wobble: f32,
    /// Tape saturation, 0 to 1.
    pub drive: f32,
    /// The modulation's depth, in ms either way, 0 to `MAX_MOD_MS` (ADR 0022).
    pub mod_ms: f32,
    /// The modulation's rate, in Hz.
    pub mod_hz: f32,
    /// How far a loud input pushes the echoes down, 0 to 1.
    pub duck: f32,
    /// The echoes' stereo width: 0 is mono, 1 as is, 2 twice as wide.
    pub width: f32,
    /// 0 is dry, 1 is wet.
    pub mix: f32,
    /// Linear.
    pub output_gain: f32,
}

impl Default for SampleSettings {
    fn default() -> Self {
        Self {
            feedback: 0.0,
            low_cut_hz: LOW_CUT_OFF_HZ,
            high_cut_hz: HIGH_CUT_OFF_HZ,
            wobble: 0.0,
            drive: 0.0,
            mod_ms: 0.0,
            mod_hz: 0.5,
            duck: 0.0,
            width: 1.0,
            mix: 1.0,
            output_gain: 1.0,
        }
    }
}

/// The dry and wet gains for a mix of 0 to 1 (ADR 0008): the dry stays at full level up to
/// 50%, then fades out, while the wet fades in up to 50%, then stays at full level.
pub fn mix_gains(mix: f32) -> (f32, f32) {
    let mix = mix.clamp(0.0, 1.0);
    ((2.0 * (1.0 - mix)).min(1.0), (2.0 * mix).min(1.0))
}

/// One echo the editor draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    pub time_ms: f32,
    /// 0 is left, 1 is right.
    pub channel: usize,
    /// The echo's level against the input, before the filters and the tape.
    pub gain: f32,
}

/// The echoes of an impulse, echo by echo (in Dual the two sides' echoes interleave), until
/// they fall below `floor` or past `until_ms`. `channels` is 1 or 2; in mono every mode echoes
/// like Stereo. Echo n of a line is at n times its time, at the feedback to the power n - 1.
pub fn echo_taps(block: &BlockSettings, feedback: f32, channels: usize, until_ms: f32, floor: f32, mut emit: impl FnMut(Tap)) {
    let times = block.line_times_ms();
    let feedback = feedback.clamp(0.0, MAX_FEEDBACK);
    let stereo = channels > 1;
    for n in 1..=10_000usize {
        let gain = feedback.powi(n as i32 - 1);
        if gain < floor {
            return;
        }
        let mut any = false;
        let mut tap = |time_ms: f32, channel: usize| {
            if time_ms <= until_ms {
                emit(Tap { time_ms, channel, gain });
                any = true;
            }
        };
        match (block.mode, stereo) {
            (Mode::PingPong, true) => tap(times[0] * n as f32, (n - 1) % 2),
            (_, true) => {
                tap(times[0] * n as f32, 0);
                tap(times[1] * n as f32, 1);
            }
            (_, false) => tap(times[0] * n as f32, 0),
        }
        if !any {
            return;
        }
    }
}

/// Where the engine is, for the editor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    /// The time each line is heading for, in ms.
    pub time_ms: [f32; MAX_CHANNELS],
    /// The echoes' gain from ducking, 1 when not ducked.
    pub duck_gain: f32,
}

/// The echoes ringing out after the plugin is bypassed (ADR 0023). Counts in samples, so it
/// doesn't depend on how the host cuts its blocks.
#[derive(Clone, Copy, Debug, Default)]
struct Trail {
    active: bool,
    quiet: u32,
    age: u32,
    /// 1 while it rings, falling to 0 once it reaches the cap.
    gain: f32,
}

impl Trail {
    fn start(&mut self) {
        *self = Self { active: true, quiet: 0, age: 0, gain: 1.0 };
    }

    fn stop(&mut self) {
        *self = Self::default();
    }

    /// Counts one frame whose echoes peak at `level`. Parks once they've been quiet for
    /// `quiet_len` samples, or fades out from `cap` samples on.
    #[inline]
    fn step(&mut self, level: f32, quiet_len: u32, cap: u32, fade_step: f32) {
        self.age = self.age.saturating_add(1);
        self.quiet = if level < TRAIL_PARK_LEVEL { self.quiet.saturating_add(1) } else { 0 };
        if self.quiet >= quiet_len {
            self.stop();
        } else if self.age >= cap {
            self.gain -= fade_step;
            if self.gain <= 0.0 {
                self.stop();
            }
        }
    }
}

/// A read position that crossfades to a new delay time instead of sliding to it (ADR 0005).
#[derive(Clone, Copy, Debug)]
struct CrossfadeTap {
    /// The delay being read, in samples.
    current: f32,
    /// The delay being faded to while `fade` is under 1.
    next: f32,
    /// 0 to 1; 1 when no crossfade is running.
    fade: f32,
}

impl CrossfadeTap {
    fn new(delay: f32) -> Self {
        Self { current: delay, next: delay, fade: 1.0 }
    }

    /// Starts a crossfade to `target` unless one is running; a running one finishes first and
    /// the next block starts the next.
    #[inline]
    fn retarget(&mut self, target: f32) {
        if self.fade >= 1.0 && target != self.current {
            self.next = target;
            self.fade = 0.0;
        }
    }

    /// Reads the line `extra` samples further back than the tap, advancing the crossfade.
    #[inline]
    fn read(&mut self, line: &DelayLine, extra: f32, step: f32) -> f32 {
        let old = line.read(self.current + extra);
        if self.fade >= 1.0 {
            return old;
        }
        let new = line.read(self.next + extra);
        // A raised-cosine fade: the gains add up to 1 and both ends are flat.
        let w = 0.5 - 0.5 * (std::f32::consts::PI * self.fade).cos();
        self.fade += step;
        if self.fade >= 1.0 {
            self.fade = 1.0;
            self.current = self.next;
        }
        old + w * (new - old)
    }
}

pub struct Echo {
    sample_rate: f32,
    block: BlockSettings,
    lines: [DelayLine; MAX_CHANNELS],
    taps: [CrossfadeTap; MAX_CHANNELS],
    low_cut: [HighPass; MAX_CHANNELS],
    high_cut: [LowPass; MAX_CHANNELS],
    wobble: Wobble,
    /// The bucket brigade around each line, used when `block.bbd` is on.
    brigades: [Brigade; MAX_CHANNELS],
    /// The modulation's phase, 0 to 1, shared by both lines.
    mod_phase: f64,
    fade_step: f32,
    duck_env: f32,
    duck_attack: f32,
    duck_release: f32,
    /// How much of the input feeds the loop and the mix: 1 normally, falling to 0 over
    /// `BYPASS_FADE_MS` when bypassed (ADR 0023).
    send: f32,
    send_step: f32,
    trail: Trail,
    /// A trail parks after this many quiet samples, and fades out after `trail_cap`.
    trail_quiet: u32,
    trail_cap: u32,
    trail_fade_step: f32,
    /// Bypassed with nothing left to ring: the output is the input, bit for bit, and the loop
    /// isn't run. The loop is cleared when the bypass comes off, so no old echo comes back.
    parked: bool,
    /// Set by `reset`: the next block jumps straight to its times instead of crossfading.
    settle: bool,
}

impl Echo {
    pub fn new(sample_rate: f32) -> Self {
        let max_delay = ((MAX_TIME_MS + MAX_WOBBLE_MS + 2.0 * MAX_MOD_MS) * 0.001 * sample_rate).ceil() as usize + 4;
        let coef = |ms: f32| 1.0 - (-1.0 / (ms * 0.001 * sample_rate)).exp();
        let initial = CrossfadeTap::new(250.0 * 0.001 * sample_rate);
        Self {
            sample_rate,
            block: BlockSettings::default(),
            lines: [DelayLine::new(max_delay), DelayLine::new(max_delay)],
            taps: [initial; MAX_CHANNELS],
            low_cut: [HighPass::default(); MAX_CHANNELS],
            high_cut: [LowPass::default(); MAX_CHANNELS],
            wobble: Wobble::default(),
            brigades: [Brigade::default(); MAX_CHANNELS],
            mod_phase: 0.0,
            fade_step: 1.0 / (CROSSFADE_MS * 0.001 * sample_rate),
            duck_env: 0.0,
            duck_attack: coef(DUCK_ATTACK_MS),
            duck_release: coef(DUCK_RELEASE_MS),
            send: 1.0,
            send_step: 1.0 / (BYPASS_FADE_MS * 0.001 * sample_rate),
            trail: Trail::default(),
            trail_quiet: 0,
            trail_cap: 0,
            trail_fade_step: 1.0 / (TRAIL_FADE_MS * 0.001 * sample_rate),
            parked: false,
            settle: true,
        }
    }

    /// The time-constant coefficient of a one-pole follower, per sample.
    fn coef(&self, ms: f32) -> f32 {
        1.0 - (-1.0 / (ms * 0.001 * self.sample_rate)).exp()
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_block(&mut self, settings: &BlockSettings) {
        // A bypass that comes on with trails on lets the echoes ring out (ADR 0023).
        if settings.bypass && !self.block.bypass && settings.trails && !self.settle {
            self.trail.start();
        }
        self.block = *settings;
        let times = settings.line_times_ms();
        let longest = times[0].max(times[1]);
        let samples = |ms: f32| (ms * 0.001 * self.sample_rate) as u32;
        self.trail_quiet = samples(longest + CROSSFADE_MS + TRAIL_QUIET_MS);
        self.trail_cap = samples(TRAIL_CAP_MS.max(4.0 * longest));
        for (brigade, time) in self.brigades.iter_mut().zip(times) {
            brigade.set(time, self.sample_rate);
        }
        let release = settings.duck_release_ms;
        let release = if release.is_finite() { release.clamp(MIN_DUCK_RELEASE_MS, MAX_DUCK_RELEASE_MS) } else { DUCK_RELEASE_MS };
        self.duck_release = self.coef(release);
        for (tap, time) in self.taps.iter_mut().zip(times) {
            // Multiplied before dividing, so whole-ms times at whole-kHz rates land on a sample.
            let target = time * self.sample_rate / 1000.0;
            if self.settle {
                *tap = CrossfadeTap::new(target);
            } else {
                tap.retarget(target);
            }
        }
        if self.settle {
            // A fresh start (or a session that opens bypassed) begins where it should be.
            self.send = if settings.bypass { 0.0 } else { 1.0 };
            self.parked = settings.bypass;
            self.trail.stop();
        }
        self.settle = false;
    }

    /// Empties the loop: the lines, the filters, the brigades and the ducking.
    fn clear_loop(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        for c in 0..MAX_CHANNELS {
            self.low_cut[c].reset();
            self.high_cut[c].reset();
            self.brigades[c].reset();
        }
        self.duck_env = 0.0;
    }

    pub fn reset(&mut self) {
        self.clear_loop();
        self.wobble.reset();
        self.mod_phase = 0.0;
        self.trail.stop();
        self.settle = true;
    }

    /// Whether the plugin is bypassed with no trail left, so the output is the input.
    pub fn parked(&self) -> bool {
        self.parked
    }

    /// Processes one sample frame: `input` and `output` have one value per channel (one or
    /// two). Non-finite input is treated as silence.
    pub fn process(&mut self, s: &SampleSettings, input: &[f32], output: &mut [f32]) -> Frame {
        let channels = input.len().min(output.len()).min(MAX_CHANNELS);
        let sr = self.sample_rate;

        // Bypassed and silent: the input passes untouched (ADR 0023). Coming back, the loop
        // starts from silence rather than replaying what it held when it parked.
        if self.parked {
            if self.block.bypass {
                output[..channels].copy_from_slice(&input[..channels]);
                return Frame { time_ms: self.block.line_times_ms(), duck_gain: 1.0 };
            }
            self.clear_loop();
            self.parked = false;
        }
        let target = if self.block.bypass { 0.0 } else { 1.0 };
        if self.send < target {
            self.send = (self.send + self.send_step).min(1.0);
        } else if self.send > target {
            self.send = (self.send - self.send_step).max(0.0);
        }
        let send = self.send;
        if send >= 1.0 {
            // Back on fully: a trail still ringing has handed its echoes back to the mix.
            self.trail.stop();
        }

        let feedback = if s.feedback.is_finite() { s.feedback.clamp(0.0, MAX_FEEDBACK) } else { 0.0 };
        let low_cut = s.low_cut_hz > LOW_CUT_OFF_HZ;
        let high_cut = s.high_cut_hz < HIGH_CUT_OFF_HZ;
        let drive = if s.drive.is_finite() { s.drive.clamp(0.0, 1.0) } else { 0.0 };
        let wobble = if s.wobble.is_finite() { s.wobble.clamp(0.0, 1.0) } else { 0.0 };
        // The modulation swings from the set time up to twice its depth and back, so it never
        // shortens the delay; its pitch peak is the same as a sine of that depth (ADR 0022).
        let mod_ms = if s.mod_ms.is_finite() { s.mod_ms.clamp(0.0, MAX_MOD_MS) } else { 0.0 };
        let mod_hz = if s.mod_hz.is_finite() { s.mod_hz.clamp(MIN_MOD_HZ, MAX_MOD_HZ) } else { MIN_MOD_HZ };
        let modulation = if mod_ms > 0.0 { mod_ms * (1.0 - (TAU * self.mod_phase).cos() as f32) } else { 0.0 };
        self.mod_phase = (self.mod_phase + mod_hz as f64 / sr as f64).fract();
        let extra = (self.wobble.next_ms(wobble, sr) + modulation) * 0.001 * sr;
        let bbd = self.block.bbd;

        let mut dry = [0.0f32; MAX_CHANNELS];
        let mut level = 0.0f32;
        for c in 0..channels {
            let x = input[c];
            dry[c] = x;
            if x.is_finite() {
                level = level.max(x.abs());
            }
        }
        let clean = |x: f32| if x.is_finite() { x } else { 0.0 };

        // Each line's echo, through the loop's filters and tape. It's read before this sample
        // goes in, one sample nearer, so a delay of D samples is exactly D and the feedback
        // adds no extra sample to each repeat.
        let mut wet = [0.0f32; MAX_CHANNELS];
        #[allow(clippy::needless_range_loop)] // c indexes five per-channel arrays.
        for c in 0..channels {
            let mut y = self.taps[c].read(&self.lines[c], extra - 1.0, self.fade_step);
            if bbd {
                y = self.brigades[c].read(y);
            }
            if low_cut {
                self.low_cut[c].set(s.low_cut_hz, sr);
                y = self.low_cut[c].process(y);
            }
            if high_cut {
                self.high_cut[c].set(s.high_cut_hz, sr);
                y = self.high_cut[c].process(y);
            }
            wet[c] = flush(saturate(y, drive));
        }

        // What goes into each line: the input (faded out when bypassed) plus the echo fed back.
        let mut into = [0.0f32; MAX_CHANNELS];
        if self.block.mode == Mode::PingPong && channels == 2 {
            into[0] = 0.5 * (clean(dry[0]) + clean(dry[1])) * send + feedback * wet[1];
            into[1] = feedback * wet[0];
        } else {
            for c in 0..channels {
                into[c] = clean(dry[c]) * send + feedback * wet[c];
            }
        }
        for c in 0..channels {
            let x = flush(into[c]);
            self.lines[c].push(if bbd { flush(self.brigades[c].write(x)) } else { x });
        }
        let level = wet[..channels].iter().fold(0.0f32, |m, y| m.max(y.abs()));

        // Ducking: the louder the input, the quieter the echoes.
        let coef = if level > self.duck_env { self.duck_attack } else { self.duck_release };
        self.duck_env = flush(self.duck_env + coef * (level - self.duck_env));
        let duck = if s.duck.is_finite() { s.duck.clamp(0.0, 1.0) } else { 0.0 };
        let duck_gain = 1.0 - duck * (self.duck_env / DUCK_FULL_LEVEL).min(1.0);

        if channels == 2 && s.width != 1.0 {
            let mid = 0.5 * (wet[0] + wet[1]);
            let side = 0.5 * (wet[0] - wet[1]) * s.width.clamp(0.0, 2.0);
            wet = [mid + side, mid - side];
        }
        let (dry_gain, wet_gain) = mix_gains(s.mix);
        for c in 0..channels {
            // At mix 0 the dry signal goes through untouched, bit for bit.
            let mixed = if s.mix <= 0.0 { dry[c] } else { clean(dry[c]) * dry_gain + wet[c] * wet_gain * duck_gain };
            let processed = mixed * s.output_gain;
            output[c] = if send >= 1.0 {
                processed
            } else {
                // Bypassing: the plugin's output fades to the dry input, while a trail keeps
                // the echoes at their level as they ring out (ADR 0023).
                let tail = if self.trail.active { wet[c] * wet_gain * duck_gain * s.output_gain * (1.0 - send) * self.trail.gain } else { 0.0 };
                clean(dry[c]) * (1.0 - send) + processed * send + tail
            };
        }
        if self.block.bypass && send <= 0.0 {
            if self.trail.active {
                self.trail.step(level, self.trail_quiet, self.trail_cap, self.trail_fade_step);
            }
            if !self.trail.active {
                self.parked = true;
            }
        }
        Frame { time_ms: self.block.line_times_ms(), duck_gain }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn noise(len: usize, seed: u32) -> Vec<f32> {
        let mut state = seed.max(1);
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
            })
            .collect()
    }

    /// Runs a stereo signal (the same on both sides, or `right` when given) through.
    fn run(echo: &mut Echo, s: &SampleSettings, left: &[f32], right: Option<&[f32]>) -> (Vec<f32>, Vec<f32>) {
        let mut out = (Vec::with_capacity(left.len()), Vec::with_capacity(left.len()));
        for (i, &l) in left.iter().enumerate() {
            let r = right.map_or(l, |r| r[i]);
            let mut o = [0.0; 2];
            echo.process(s, &[l, r], &mut o);
            out.0.push(o[0]);
            out.1.push(o[1]);
        }
        out
    }

    fn echo(mode: Mode, left_ms: f32, right_ms: f32) -> Echo {
        let mut e = Echo::new(SR);
        e.set_block(&BlockSettings { mode, time_ms: [left_ms, right_ms], ..Default::default() });
        e
    }

    fn impulse(len: usize) -> Vec<f32> {
        let mut x = vec![0.0; len];
        x[0] = 1.0;
        x
    }

    #[test]
    fn mix_zero_is_bit_transparent() {
        let mut input = noise(20_000, 3);
        input[5] = -0.0;
        input[6] = 1e-40;
        input[7] = 30.0;
        input[8] = f32::NAN;
        for mode in [Mode::Stereo, Mode::PingPong, Mode::Dual] {
            let mut e = echo(mode, 10.0, 17.0);
            let s = SampleSettings { feedback: 0.9, low_cut_hz: 300.0, high_cut_hz: 2_000.0, wobble: 1.0, drive: 1.0, duck: 1.0, width: 2.0, mix: 0.0, output_gain: 1.0, ..Default::default() };
            let (l, r) = run(&mut e, &s, &input, None);
            for i in 0..input.len() {
                assert_eq!(l[i].to_bits(), input[i].to_bits(), "{mode:?} {i}");
                assert_eq!(r[i].to_bits(), input[i].to_bits(), "{mode:?} {i}");
            }
        }
    }

    #[test]
    fn the_dry_signal_is_not_delayed() {
        // No latency: at 50% the dry is at full level, and the first echo comes later.
        let mut e = echo(Mode::Stereo, 100.0, 100.0);
        let s = SampleSettings { mix: 0.5, ..Default::default() };
        let (l, _) = run(&mut e, &s, &impulse(100), None);
        assert_eq!(l[0], 1.0);
        assert!(l[1..].iter().all(|&y| y == 0.0));
    }

    #[test]
    fn mix_law() {
        assert_eq!(mix_gains(0.0), (1.0, 0.0));
        assert_eq!(mix_gains(0.25), (1.0, 0.5));
        assert_eq!(mix_gains(0.5), (1.0, 1.0));
        assert_eq!(mix_gains(0.75), (0.5, 1.0));
        assert_eq!(mix_gains(1.0), (0.0, 1.0));
    }

    /// The impulse response's peaks: (sample, channel, level) above a small threshold.
    fn peaks(l: &[f32], r: &[f32]) -> Vec<(usize, usize, f32)> {
        let mut found = Vec::new();
        for (c, ch) in [l, r].into_iter().enumerate() {
            for (i, &y) in ch.iter().enumerate() {
                if y.abs() > 1e-3 {
                    found.push((i, c, y));
                }
            }
        }
        found.sort_by_key(|p| (p.0, p.1));
        found
    }

    #[test]
    fn impulse_responses_match_the_drawn_taps() {
        let cases = [(Mode::Stereo, 10.0, 99.0), (Mode::PingPong, 12.5, 99.0), (Mode::Dual, 10.0, 15.0)];
        for (mode, left, right) in cases {
            let block = BlockSettings { mode, time_ms: [left, right], ..Default::default() };
            let mut e = Echo::new(SR);
            e.set_block(&block);
            let s = SampleSettings { feedback: 0.6, ..Default::default() };
            let len = 4_800;
            let (l, r) = run(&mut e, &s, &impulse(len), None);
            let mut expected = Vec::new();
            echo_taps(&block, 0.6, 2, (len - 1) as f32 / 48.0, 1e-3, |t| {
                expected.push(((t.time_ms * 48.0).round() as usize, t.channel, t.gain));
            });
            expected.sort_by_key(|p| (p.0, p.1));
            // In ping-pong the impulse on both sides sums to one mono impulse.
            let found = peaks(&l, &r);
            assert_eq!(found.len(), expected.len(), "{mode:?} {found:?} {expected:?}");
            for (f, x) in found.iter().zip(&expected) {
                assert_eq!((f.0, f.1), (x.0, x.1), "{mode:?}");
                assert!((f.2 - x.2).abs() < 1e-4, "{mode:?} {f:?} {x:?}");
            }
        }
    }

    #[test]
    fn ping_pong_alternates_sides() {
        let mut e = echo(Mode::PingPong, 10.0, 10.0);
        let s = SampleSettings { feedback: 0.5, ..Default::default() };
        let (l, r) = run(&mut e, &s, &impulse(2_000), Some(&[0.0; 2_000]));
        // A left-only impulse is half of the mono sum.
        assert!((l[480] - 0.5).abs() < 1e-6 && r[480] == 0.0);
        assert!((r[960] - 0.25).abs() < 1e-6 && l[960] == 0.0);
        assert!((l[1440] - 0.125).abs() < 1e-6 && r[1440] == 0.0);
    }

    #[test]
    fn synced_like_times_land_on_the_sample() {
        // A dotted eighth at 120 BPM is 375 ms, 18000 samples.
        let mut e = echo(Mode::Stereo, 375.0, 0.0);
        let (l, _) = run(&mut e, &SampleSettings::default(), &impulse(20_000), None);
        assert_eq!(l[18_000], 1.0);
        assert_eq!(l.iter().filter(|y| **y != 0.0).count(), 1);
    }

    #[test]
    fn time_changes_crossfade_without_clicks() {
        let freq = 220.0;
        let sine: Vec<f32> = (0..SR as usize).map(|i| (std::f32::consts::TAU * freq * i as f32 / SR).sin()).collect();
        let mut e = echo(Mode::Stereo, 100.0, 0.0);
        let s = SampleSettings { feedback: 0.3, ..Default::default() };
        run(&mut e, &s, &sine, None);
        // Jump to a time that puts the echo half a cycle out of phase: the worst case.
        let half_cycle_ms = 1000.0 / freq / 2.0;
        e.set_block(&BlockSettings { mode: Mode::Stereo, time_ms: [100.0 + half_cycle_ms + 50.0, 0.0], ..Default::default() });
        let (l, _) = run(&mut e, &s, &sine, None);
        let biggest_step = l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // A clean 220 Hz sine at this level moves at most ~0.04 per sample (with feedback, ~0.06).
        let sine_step = std::f32::consts::TAU * freq / SR * 1.0 / (1.0 - 0.3);
        assert!(biggest_step < sine_step * 1.5, "{biggest_step} {sine_step}");
    }

    #[test]
    fn a_crossfade_ends_on_the_new_time() {
        let mut e = echo(Mode::Stereo, 50.0, 0.0);
        e.set_block(&BlockSettings { mode: Mode::Stereo, time_ms: [20.0, 0.0], ..Default::default() });
        let fade = (CROSSFADE_MS * 48.0) as usize + 2;
        run(&mut e, &SampleSettings::default(), &vec![0.0; fade], None);
        let (l, _) = run(&mut e, &SampleSettings::default(), &impulse(2_000), None);
        assert_eq!(l[960], 1.0);
        // A change during a crossfade waits for it, then the next block picks it up.
        let mut e = echo(Mode::Stereo, 50.0, 0.0);
        e.set_block(&BlockSettings { mode: Mode::Stereo, time_ms: [20.0, 0.0], ..Default::default() });
        run(&mut e, &SampleSettings::default(), &[0.0; 100], None);
        e.set_block(&BlockSettings { mode: Mode::Stereo, time_ms: [30.0, 0.0], ..Default::default() });
        run(&mut e, &SampleSettings::default(), &vec![0.0; fade], None);
        e.set_block(&BlockSettings { mode: Mode::Stereo, time_ms: [30.0, 0.0], ..Default::default() });
        run(&mut e, &SampleSettings::default(), &vec![0.0; fade], None);
        let (l, _) = run(&mut e, &SampleSettings::default(), &impulse(2_000), None);
        assert_eq!(l[1440], 1.0);
    }

    #[test]
    fn dual_uses_its_own_times_and_mono_uses_the_left() {
        let mut e = echo(Mode::Dual, 10.0, 20.0);
        let (l, r) = run(&mut e, &SampleSettings::default(), &impulse(2_000), None);
        assert_eq!((l[480], r[960]), (1.0, 1.0));
        assert_eq!((l[960], r[480]), (0.0, 0.0));
        for mode in [Mode::Stereo, Mode::PingPong, Mode::Dual] {
            let mut e = echo(mode, 10.0, 20.0);
            let mut out = [0.0];
            let mut ys = Vec::new();
            for x in impulse(2_000) {
                e.process(&SampleSettings::default(), &[x], &mut out);
                ys.push(out[0]);
            }
            assert_eq!(ys[480], 1.0, "{mode:?}");
        }
    }

    #[test]
    fn filters_in_the_loop_darken_each_repeat() {
        let mut e = echo(Mode::Stereo, 20.0, 0.0);
        let s = SampleSettings { feedback: 0.9, low_cut_hz: 200.0, high_cut_hz: 2_000.0, ..Default::default() };
        let input = noise(960, 7);
        let mut padded = input.clone();
        padded.extend(std::iter::repeat_n(0.0, 960 * 8));
        let (l, _) = run(&mut e, &s, &padded, None);
        // Each repeat is the previous one through the filters again: less and less energy.
        let energy = |k: usize| l[k * 960..(k + 1) * 960].iter().map(|y| y * y).sum::<f32>();
        for k in 1..6 {
            assert!(energy(k + 1) < energy(k) * 0.9, "{k}: {} {}", energy(k), energy(k + 1));
        }
    }

    #[test]
    fn ducking_pushes_the_echoes_down_while_the_input_plays() {
        let s = SampleSettings { feedback: 0.5, duck: 1.0, ..Default::default() };
        let mut e = echo(Mode::Stereo, 50.0, 0.0);
        let loud: Vec<f32> = (0..9_600).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
        let mut input = loud.clone();
        input.extend(std::iter::repeat_n(0.0, SR as usize * 2));
        let mut frames = Vec::new();
        for &x in &input {
            frames.push(e.process(&s, &[x, x], &mut [0.0; 2]).duck_gain);
        }
        assert!(frames[9_000] < 0.05, "{}", frames[9_000]);
        // Once the input stops, the echoes come back up.
        assert!(*frames.last().unwrap() > 0.99);
        // No ducking at 0.
        let mut e = echo(Mode::Stereo, 50.0, 0.0);
        let s = SampleSettings { duck: 0.0, ..s };
        assert!(input.iter().all(|&x| e.process(&s, &[x, x], &mut [0.0; 2]).duck_gain == 1.0));
    }

    #[test]
    fn width_zero_makes_the_echoes_mono() {
        let left = noise(5_000, 1);
        let right = noise(5_000, 2);
        let mut e = echo(Mode::Dual, 7.0, 13.0);
        let s = SampleSettings { feedback: 0.5, width: 0.0, ..Default::default() };
        let (l, r) = run(&mut e, &s, &left, Some(&right));
        assert!(l.iter().zip(&r).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn no_nans_or_denormals_at_extreme_settings() {
        for mode in [Mode::Stereo, Mode::PingPong, Mode::Dual] {
            for &(left, right, feedback, low, high, wobble, drive) in &[
                (MIN_TIME_MS, MAX_TIME_MS, MAX_FEEDBACK, 2_000.0, 1_000.0, 1.0, 1.0),
                (MAX_TIME_MS, MIN_TIME_MS, MAX_FEEDBACK, LOW_CUT_OFF_HZ, HIGH_CUT_OFF_HZ, 0.0, 0.0),
                (f32::NAN, f32::INFINITY, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN),
                (5.0, 5.0, 2.0, 500.0, 5_000.0, 0.5, 0.5),
            ] {
              for bbd in [false, true] {
                let mut e = Echo::new(SR);
                e.set_block(&BlockSettings { mode, time_ms: [left, right], bbd, ..Default::default() });
                let s = SampleSettings { feedback, low_cut_hz: low, high_cut_hz: high, wobble, drive, duck: 0.5, width: 2.0, mix: 1.0, output_gain: 1.0, mod_ms: wobble * MAX_MOD_MS, mod_hz: MAX_MOD_HZ };
                let mut input = noise(24_000, 5);
                input[100] = f32::NAN;
                input[200] = f32::INFINITY;
                input[300] = 1e30;
                input.extend(std::iter::repeat_n(0.0, SR as usize * 4));
                let (l, r) = run(&mut e, &s, &input, None);
                for y in l.iter().chain(&r) {
                    assert!(y.is_finite(), "{mode:?}");
                    assert!(*y == 0.0 || y.abs() >= f32::MIN_POSITIVE, "denormal {y:e} in {mode:?}");
                }
              }
            }
        }
    }

    #[test]
    fn stable_at_max_feedback() {
        for mode in [Mode::Stereo, Mode::PingPong, Mode::Dual] {
            for drive in [0.0, 1.0] {
                let mut e = echo(mode, 5.0, 7.0);
                let s = SampleSettings { feedback: MAX_FEEDBACK, drive, wobble: 1.0, ..Default::default() };
                // A loud, sustained low tone is the worst case for a feedback loop.
                let mut input: Vec<f32> = (0..SR as usize * 2).map(|i| (std::f32::consts::TAU * 60.0 * i as f32 / SR).sin()).collect();
                input.extend(std::iter::repeat_n(0.0, SR as usize * 4));
                let (l, r) = run(&mut e, &s, &input, None);
                let peak = l.iter().chain(&r).fold(0.0f32, |m, y| m.max(y.abs()));
                assert!(peak < 1.0 / (1.0 - MAX_FEEDBACK) + 0.1, "{mode:?} {drive}: {peak}");
                let tail = &l[l.len() - 4_800..];
                assert!(tail.iter().all(|y| y.abs() < 1e-3), "{mode:?} {drive}");
            }
        }
    }

    #[test]
    fn taps_fall_off_with_the_feedback() {
        let block = BlockSettings { mode: Mode::Stereo, time_ms: [100.0, 0.0], ..Default::default() };
        let mut taps = Vec::new();
        echo_taps(&block, 0.5, 1, 10_000.0, 0.01, |t| taps.push(t));
        // 1, 0.5, 0.25, ... 1/64 is the last above 1%.
        assert_eq!(taps.len(), 7);
        assert_eq!(taps[2], Tap { time_ms: 300.0, channel: 0, gain: 0.25 });
        // No feedback: one echo.
        let mut count = 0;
        echo_taps(&block, 0.0, 2, 10_000.0, 0.01, |_| count += 1);
        assert_eq!(count, 2);
        // Stops at the time limit even at high feedback.
        let mut last = 0.0;
        echo_taps(&block, MAX_FEEDBACK, 2, 1_000.0, 1e-6, |t| last = t.time_ms);
        assert_eq!(last, 1_000.0);
    }

    /// The share of a signal's energy above about 2 kHz, from a one-pole split.
    fn bright_share(x: &[f32]) -> f32 {
        let a = (-std::f32::consts::TAU * 2_000.0 / SR).exp();
        let mut low = 0.0;
        let (mut total, mut high) = (0.0f32, 0.0f32);
        for &v in x {
            low = (1.0 - a) * v + a * low;
            total += v * v;
            high += (v - low) * (v - low);
        }
        high / total.max(1e-20)
    }

    fn bbd_block(time: f32) -> BlockSettings {
        BlockSettings { mode: Mode::Stereo, time_ms: [time, time], bbd: true, ..Default::default() }
    }

    #[test]
    fn the_bbd_darkens_long_repeats_and_keeps_their_level() {
        let input = noise(4_800, 9);
        let mut padded = input.clone();
        padded.extend(std::iter::repeat_n(0.0, SR as usize * 2));
        let s = SampleSettings { feedback: 0.5, ..Default::default() };
        let repeat = |bbd: bool| {
            let mut e = Echo::new(SR);
            e.set_block(&BlockSettings { bbd, ..bbd_block(400.0) });
            let (l, _) = run(&mut e, &s, &padded, None);
            // The first repeat, at 400 ms.
            l[19_200..19_200 + 4_800].to_vec()
        };
        let (digital, bbd) = (repeat(false), repeat(true));
        let (d, b) = (bright_share(&digital), bright_share(&bbd));
        assert!(b < d * 0.6, "bright share: digital {d}, bbd {b}");
        // Well below the band the level is the same.
        let low = |x: &[f32]| {
            let (mut a, mut b) = (LowPass::default(), LowPass::default());
            a.set(800.0, SR);
            b.set(800.0, SR);
            x.iter().map(|&v| b.process(a.process(v)).powi(2)).sum::<f32>()
        };
        let ratio = low(&bbd) / low(&digital);
        assert!((0.7..1.3).contains(&ratio), "{ratio}");
    }

    #[test]
    fn the_bbd_repeats_land_near_their_time() {
        let mut e = Echo::new(SR);
        e.set_block(&bbd_block(250.0));
        let s = SampleSettings { feedback: 0.0, ..Default::default() };
        let (l, _) = run(&mut e, &s, &impulse(24_000), None);
        let peak = l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
        // The hold and the two filters add a little delay: well under a millisecond.
        assert!((12_000..12_048).contains(&peak), "{peak}");
    }

    #[test]
    fn modulation_bends_the_pitch_by_its_depth_and_never_shortens_the_delay() {
        // A 1 kHz tone through a 100 ms delay, all wet.
        let tone: Vec<f32> = (0..SR as usize * 4).map(|i| (std::f32::consts::TAU * 1_000.0 * i as f32 / SR).sin()).collect();
        let s = SampleSettings { mod_ms: 1.0, mod_hz: 1.0, ..Default::default() };
        let mut e = echo(Mode::Stereo, 100.0, 0.0);
        let (l, _) = run(&mut e, &s, &tone, None);
        // Zero crossings give the period, and so the pitch, of the echo over time.
        let mut crossings = Vec::new();
        for i in 9_600..l.len() - 1 {
            if l[i] <= 0.0 && l[i + 1] > 0.0 {
                crossings.push(i as f32 + l[i] / (l[i] - l[i + 1]));
            }
        }
        let cents: Vec<f32> = crossings.windows(2).map(|w| 1200.0 * (SR / (w[1] - w[0]) / 1_000.0).log2()).collect();
        let peak = cents.iter().fold(0.0f32, |m, c| m.max(c.abs()));
        // 1731 cents per unit rate of change: 1731 * 0.001 s * 2π * 1 Hz = 10.9 cents.
        assert!((9.5..12.5).contains(&peak), "{peak}");
        // The modulation only lengthens the delay: nothing comes out before 100 ms.
        let mut e = echo(Mode::Stereo, 100.0, 0.0);
        let s = SampleSettings { mod_ms: MAX_MOD_MS, mod_hz: MAX_MOD_HZ, ..Default::default() };
        let (l, _) = run(&mut e, &s, &impulse(9_000), None);
        assert!(l[..4_799].iter().all(|&y| y == 0.0));
    }

    #[test]
    fn modulation_at_zero_changes_nothing() {
        let input = noise(20_000, 4);
        let base = SampleSettings { feedback: 0.6, wobble: 0.5, ..Default::default() };
        let mut a = echo(Mode::Dual, 30.0, 45.0);
        let mut b = echo(Mode::Dual, 30.0, 45.0);
        let (la, ra) = run(&mut a, &base, &input, None);
        let (lb, rb) = run(&mut b, &SampleSettings { mod_ms: 0.0, mod_hz: 3.0, ..base }, &input, None);
        assert_eq!((la, ra), (lb, rb));
    }

    #[test]
    fn a_longer_duck_release_recovers_more_slowly() {
        let recovery = |release: f32| {
            let mut e = Echo::new(SR);
            e.set_block(&BlockSettings { time_ms: [50.0, 50.0], duck_release_ms: release, ..Default::default() });
            let s = SampleSettings { feedback: 0.5, duck: 1.0, ..Default::default() };
            let mut input: Vec<f32> = (0..9_600).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
            input.extend(std::iter::repeat_n(0.0, SR as usize * 5));
            let gains: Vec<f32> = input.iter().map(|&x| e.process(&s, &[x, x], &mut [0.0; 2]).duck_gain).collect();
            gains[9_600..].iter().position(|&g| g > 0.9).unwrap()
        };
        let (fast, default, slow) = (recovery(MIN_DUCK_RELEASE_MS), recovery(DUCK_RELEASE_MS), recovery(1_000.0));
        assert!(fast < default && default < slow, "{fast} {default} {slow}");
        // The release is a time constant, so the recovery scales with it.
        let ratio = slow as f32 / default as f32;
        assert!((3.5..4.5).contains(&ratio), "{slow} / {default}");
    }

    /// Plays `input` with the bypass switched on at `at`.
    fn bypass_at(trails: bool, at: usize, input: &[f32], s: &SampleSettings, time: f32) -> (Echo, Vec<f32>) {
        let mut e = Echo::new(SR);
        let mut block = BlockSettings { time_ms: [time, time], trails, ..Default::default() };
        e.set_block(&block);
        let (mut l, _) = run(&mut e, s, &input[..at], None);
        block.bypass = true;
        e.set_block(&block);
        l.extend(run(&mut e, s, &input[at..], None).0);
        (e, l)
    }

    #[test]
    fn bypassed_echoes_ring_out_then_park_into_a_bit_exact_bypass() {
        let mut input: Vec<f32> = (0..24_000).map(|i| 0.5 * (i as f32 * 0.03).sin()).collect();
        input.extend(noise(SR as usize * 10, 11).iter().map(|x| x * 0.05));
        let s = SampleSettings { feedback: 0.6, mix: 0.5, ..Default::default() };
        // The echoes of the tone keep coming after the switch, at their level.
        let (e, trailing) = bypass_at(true, 24_000, &input, &s, 300.0);
        let (_, kept_on) = run(&mut echo(Mode::Stereo, 300.0, 300.0), &s, &input, None);
        let wet = |out: &[f32], from: usize| out[from..from + 4_800].iter().zip(&input[from..]).map(|(y, x)| (y - x).powi(2)).sum::<f32>();
        // The second repeat of the tone, 600 ms after it stopped.
        let (on, trail) = (wet(&kept_on, 24_000 + 28_800), wet(&trailing, 24_000 + 28_800));
        assert!(trail > on * 0.3, "kept on {on}, trailing {trail}");
        // Then the tail parks, and the output is the input bit for bit.
        assert!(e.parked());
        let end = trailing.len() - SR as usize;
        assert!(trailing[end..].iter().zip(&input[end..]).all(|(y, x)| y.to_bits() == x.to_bits()));
    }

    #[test]
    fn without_trails_the_echoes_stop_with_the_bypass() {
        let mut input: Vec<f32> = (0..24_000).map(|i| 0.5 * (i as f32 * 0.03).sin()).collect();
        input.extend(std::iter::repeat_n(0.0, SR as usize * 2));
        let s = SampleSettings { feedback: 0.6, mix: 0.5, ..Default::default() };
        let (e, l) = bypass_at(false, 24_000, &input, &s, 300.0);
        let fade = (BYPASS_FADE_MS * 48.0) as usize + 1;
        assert!(l[24_000 + fade..].iter().all(|&y| y == 0.0));
        assert!(e.parked());
    }

    #[test]
    fn a_long_delay_s_single_repeat_is_not_cut_by_the_park() {
        // One repeat, two seconds later: the quiet gap before it mustn't park the trail.
        let mut input = impulse(SR as usize * 4);
        input[0] = 0.8;
        let s = SampleSettings { feedback: 0.0, mix: 0.5, ..Default::default() };
        let (_, l) = bypass_at(true, 100, &input, &s, 2_000.0);
        assert!((l[96_000] - 0.8).abs() < 1e-6, "{}", l[96_000]);
    }

    #[test]
    fn coming_back_from_the_bypass_does_not_replay_old_echoes() {
        let mut input: Vec<f32> = (0..24_000).map(|i| 0.5 * (i as f32 * 0.03).sin()).collect();
        input.extend(std::iter::repeat_n(0.0, SR as usize * 4));
        for trails in [false, true] {
            let s = SampleSettings { feedback: 0.95, mix: 1.0, ..Default::default() };
            // Bypassed while the loop is full, without trails, so it parks at once with the
            // echoes still in the line.
            let (mut e, _) = bypass_at(trails, 24_000, &input, &s, 500.0);
            if trails {
                assert!(!e.parked(), "a 0.95 loop still rings after four seconds");
                continue;
            }
            assert!(e.parked());
            e.set_block(&BlockSettings { time_ms: [500.0, 500.0], ..Default::default() });
            let (l, _) = run(&mut e, &s, &vec![0.0; SR as usize], None);
            assert!(l.iter().all(|&y| y == 0.0), "an old echo came back");
        }
    }

    #[test]
    fn un_bypassing_during_a_trail_does_not_click() {
        let tone: Vec<f32> = (0..SR as usize * 2).map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin()).collect();
        let s = SampleSettings { feedback: 0.5, mix: 0.5, ..Default::default() };
        let mut e = Echo::new(SR);
        let mut block = BlockSettings { time_ms: [100.0, 100.0], ..Default::default() };
        e.set_block(&block);
        let (mut l, _) = run(&mut e, &s, &tone[..48_000], None);
        block.bypass = true;
        e.set_block(&block);
        l.extend(run(&mut e, &s, &tone[48_000..60_000], None).0);
        block.bypass = false;
        e.set_block(&block);
        l.extend(run(&mut e, &s, &tone[60_000..], None).0);
        let step = l[59_000..62_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let normal = l[40_000..43_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!(step < normal * 1.5, "{step} against {normal}");
    }

    #[test]
    fn a_session_that_opens_bypassed_passes_the_input_from_the_first_sample() {
        let mut e = Echo::new(SR);
        e.set_block(&BlockSettings { bypass: true, ..Default::default() });
        let input = noise(2_000, 8);
        let s = SampleSettings { feedback: 0.5, mix: 0.7, output_gain: 0.5, ..Default::default() };
        let (l, _) = run(&mut e, &s, &input, None);
        assert!(l.iter().zip(&input).all(|(y, x)| y.to_bits() == x.to_bits()));
    }

    #[test]
    fn processing_never_allocates() {
        let mut e = Echo::new(96_000.0);
        nice_assert_no_alloc::assert_no_alloc(|| {
            for i in 0..20_000 {
                if i % 512 == 0 {
                    let mode = [Mode::Stereo, Mode::PingPong, Mode::Dual][(i / 512) % 3];
                    let (bbd, bypass) = ((i / 1024) % 2 == 1, (i / 2048) % 3 == 2);
                    e.set_block(&BlockSettings { mode, time_ms: [10.0 + i as f32 * 0.01, 30.0], bbd, bypass, ..Default::default() });
                }
                let s = SampleSettings { feedback: 0.7, low_cut_hz: 150.0, high_cut_hz: 5_000.0, wobble: 0.5, drive: 0.5, duck: 0.5, width: 1.5, mix: 0.5, output_gain: 1.0, mod_ms: 1.0, mod_hz: 2.0 };
                let x = (i as f32 * 0.01).sin();
                e.process(&s, &[x, x], &mut [0.0; 2]);
            }
        });
    }
}
