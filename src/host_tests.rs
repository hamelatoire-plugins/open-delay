//! Host compatibility checks (ADR 0019). Test-only: nothing here is built into the plugin.
//!
//! Each run drives the engine the way `OpenDelay::process` does: per host block, the block
//! settings from the parameters and the host's tempo, then every sample with the parameters'
//! smoothed values. The output must not depend on how the host cuts its blocks, since offline
//! bounces and real-time playback use different sizes.

use crate::echo::{Echo, MAX_CHANNELS};
use crate::sync::Division;
use crate::{DelayParams, ModeParam};
use nice_plug::prelude::*;

const SR: f32 = 48_000.0;

/// Sets a parameter the way a host does, and settles its smoother there.
fn set<P: Param>(param: &P, value: P::Plain) {
    // SAFETY: the parameter outlives the call, and nothing else reads it meanwhile.
    unsafe { param.as_ptr()._internal_set_normalized_value(param.preview_normalized(value)) };
}

/// Settles every smoother on its parameter's value, as the wrapper does on activation.
fn settle(params: &DelayParams) {
    for p in [
        &params.time, &params.time_right, &params.feedback, &params.low_cut, &params.high_cut, &params.wobble, &params.drive,
        &params.mod_depth, &params.mod_rate, &params.duck, &params.duck_release, &params.width, &params.mix, &params.output,
    ] {
        p.smoothed.reset(p.value());
    }
}

/// Every part of the engine on: synced, filtered, wobbling, driven, the brigade, the modulation,
/// ducking and width.
fn busy(mode: ModeParam) -> DelayParams {
    let p = DelayParams::default();
    set(&p.mode, mode);
    set(&p.sync, true);
    set(&p.division, Division::Eighth);
    set(&p.division_right, Division::EighthDotted);
    set(&p.feedback, 0.6);
    set(&p.low_cut, 150.0);
    set(&p.high_cut, 5_000.0);
    set(&p.wobble, 0.4);
    set(&p.drive, 0.5);
    set(&p.bbd, true);
    set(&p.mod_depth, 0.8);
    set(&p.mod_rate, 1.3);
    set(&p.duck, 0.5);
    set(&p.duck_release, 400.0);
    set(&p.width, 1.4);
    set(&p.mix, 0.5);
    settle(&p);
    p
}

/// A decaying pluck with its octave, the right side a little different, at `sr`.
fn pluck(seconds: f32, sr: f32) -> Vec<[f32; MAX_CHANNELS]> {
    use std::f32::consts::TAU;
    (0..(seconds * sr) as usize)
        .map(|n| {
            let t = n as f32 / sr;
            let env = (-t * 2.0).exp() + 0.3 * (-(t - 1.0).abs() * 8.0).exp();
            let l = env * ((TAU * 196.0 * t).sin() + 0.4 * (TAU * 392.0 * t).sin());
            let r = env * (0.8 * (TAU * 196.0 * t).sin() + 0.5 * (TAU * 392.0 * t + 0.3).sin());
            [0.4 * l, 0.4 * r]
        })
        .collect()
}

/// Runs `input` as a host would, `host_block` frames per call. `bypass_from` switches the
/// host's bypass on at the first block that starts at or after that frame.
fn run_as_host(
    params: &DelayParams,
    input: &[[f32; MAX_CHANNELS]],
    channels: usize,
    host_block: usize,
    tempo: Option<f64>,
    sr: f32,
    bypass_from: Option<usize>,
) -> Vec<[f32; MAX_CHANNELS]> {
    let mut engine = Echo::new(sr);
    let mut out = input.to_vec();
    for (b, block) in out.chunks_mut(host_block).enumerate() {
        if bypass_from.is_some_and(|at| b * host_block >= at) {
            set(&params.bypass, true);
        }
        engine.set_block(&params.block_settings(tempo));
        for frame in block {
            let settings = params.next_sample_settings();
            let mut y = [0.0; MAX_CHANNELS];
            engine.process(&settings, &frame[..channels], &mut y[..channels]);
            *frame = y;
        }
    }
    set(&params.bypass, false);
    out
}

fn max_diff(a: &[[f32; MAX_CHANNELS]], b: &[[f32; MAX_CHANNELS]]) -> f32 {
    a.iter().zip(b).flat_map(|(x, y)| (0..MAX_CHANNELS).map(move |c| (x[c] - y[c]).abs())).fold(0.0, f32::max)
}

#[test]
fn block_size_does_not_change_the_output() {
    let input = pluck(2.0, SR);
    for mode in [ModeParam::Stereo, ModeParam::PingPong, ModeParam::Dual] {
        let params = busy(mode);
        let reference = run_as_host(&params, &input, 2, input.len(), Some(120.0), SR, None);
        for host_block in [1usize, 7, 64, 100, 441, 480, 512, 1024, 4096] {
            settle(&params);
            let out = run_as_host(&params, &input, 2, host_block, Some(120.0), SR, None);
            assert_eq!(max_diff(&reference, &out), 0.0, "{mode:?}, host block {host_block}");
        }
    }
}

/// Each part alone, so a dependence can be pinned on the part that causes it.
#[test]
fn block_size_does_not_change_any_single_part() {
    let input = pluck(1.0, SR);
    let parts: [(&str, fn(&DelayParams)); 7] = [
        ("free time", |p| set(&p.sync, false)),
        ("filters", |p| set(&p.low_cut, 300.0)),
        ("wow", |p| set(&p.wobble, 1.0)),
        ("drive", |p| set(&p.drive, 1.0)),
        ("bbd", |p| set(&p.bbd, true)),
        ("modulation", |p| set(&p.mod_depth, 2.0)),
        ("duck", |p| set(&p.duck, 1.0)),
    ];
    for (name, on) in parts {
        let params = DelayParams::default();
        set(&params.feedback, 0.7);
        on(&params);
        settle(&params);
        let reference = run_as_host(&params, &input, 2, input.len(), Some(120.0), SR, None);
        for host_block in [1usize, 7, 512] {
            settle(&params);
            let out = run_as_host(&params, &input, 2, host_block, Some(120.0), SR, None);
            assert_eq!(max_diff(&reference, &out), 0.0, "{name}, host block {host_block}");
        }
    }
}

#[test]
fn block_size_does_not_change_the_mono_output() {
    let input: Vec<_> = pluck(1.0, SR).into_iter().map(|f| [f[0], 0.0]).collect();
    let params = busy(ModeParam::PingPong);
    let reference = run_as_host(&params, &input, 1, input.len(), Some(120.0), SR, None);
    for host_block in [1usize, 64, 512] {
        settle(&params);
        let out = run_as_host(&params, &input, 1, host_block, Some(120.0), SR, None);
        assert_eq!(max_diff(&reference, &out), 0.0, "mono, host block {host_block}");
    }
}

/// The bypass comes from the host at a block's start, so a switch at a frame every block size
/// lands on gives the same trail, the same park and the same bit-exact bypass after it.
#[test]
fn block_size_does_not_change_the_bypass_or_its_trail() {
    let input = pluck(8.0, SR);
    let at = SR as usize; // One second in: a multiple of each block size below.
    for trails in [true, false] {
        let params = busy(ModeParam::Stereo);
        set(&params.trails, trails);
        let reference = run_as_host(&params, &input, 2, at, Some(120.0), SR, Some(at));
        for host_block in [1usize, 64, 100, 480, 960] {
            settle(&params);
            let out = run_as_host(&params, &input, 2, host_block, Some(120.0), SR, Some(at));
            assert_eq!(max_diff(&reference, &out), 0.0, "trails {trails}, host block {host_block}");
        }
        // The last second is the input, bit for bit.
        let end = input.len() - SR as usize;
        assert!(reference[end..].iter().zip(&input[end..]).all(|(y, x)| y[0].to_bits() == x[0].to_bits()), "trails {trails}");
    }
}

/// Some offline renders and stopped transports send no tempo: the synced times fall back to
/// 120 BPM (ADR 0004) and the output stays finite and audible.
#[test]
fn a_host_without_tempo_still_gives_a_finite_signal() {
    let input = pluck(1.0, SR);
    let out = run_as_host(&busy(ModeParam::Dual), &input, 2, 512, None, SR, None);
    assert!(out.iter().all(|f| f.iter().all(|x| x.is_finite())));
    assert!(out.iter().flat_map(|f| f.iter()).any(|x| x.abs() > 0.01));
}

/// Hosts run at 44.1, 48, 88.2, 96 and 192 kHz.
#[test]
fn every_common_sample_rate_gives_a_finite_signal() {
    for sr in [44_100.0f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
        let input = pluck(1.0, sr);
        let out = run_as_host(&busy(ModeParam::PingPong), &input, 2, 512, Some(120.0), sr, None);
        let finite = out.iter().all(|f| f.iter().all(|x| x.is_finite() && (*x == 0.0 || x.abs() >= f32::MIN_POSITIVE)));
        let rms = (out.iter().map(|f| f[0] * f[0]).sum::<f32>() / out.len() as f32).sqrt();
        assert!(finite && rms > 0.01, "{sr} Hz: finite {finite}, rms {rms}");
    }
}

/// CLAP 1.2 lets a plugin report a latency change only from `activate` (ADR 0019). The plugin
/// has none, and it says so in `activate` and nowhere else, so no parameter can change it.
#[test]
fn the_latency_is_reported_only_from_activate() {
    let source = include_str!("lib.rs");
    // Not matched across a line break: a Windows checkout has CRLF endings.
    let code = &source[..source.find("mod tests {").unwrap()];
    assert_eq!(code.matches("set_latency_samples").count(), 1);
    let at = code.find("set_latency_samples(0)").expect("reports no latency");
    let activate = code.find("fn activate(").unwrap();
    let next = code[activate + 1..].find("\n    fn ").map(|i| i + activate + 1).unwrap();
    assert!(activate < at && at < next, "set_latency_samples must sit in activate()");
}

/// Hosts save parameters by id (AGENTS.md): every id a released version had is still here.
#[test]
fn saved_parameter_ids_are_still_there() {
    let params = DelayParams::default();
    let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
    for id in [
        "mode", "sync", "time", "time_r", "division", "division_r", "feedback", "low_cut", "high_cut", "wobble", "drive", "duck",
        "width", "mix", "output", "bbd", "mod_depth", "mod_rate", "duck_release", "trails", "bypass",
    ] {
        assert!(ids.iter().any(|i| i == id), "{id} is missing");
    }
}

/// The host's bypass is the plugin's own parameter, so hosts keep running it while bypassed
/// and the echoes can ring out (ADR 0023).
#[test]
fn the_bypass_is_the_host_s_bypass() {
    let params = DelayParams::default();
    let flags = params.bypass.flags();
    assert!(flags.contains(ParamFlags::BYPASS), "{flags:?}");
}
