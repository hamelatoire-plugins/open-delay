use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

pub mod accessibility;
pub mod analogue;
pub mod echo;
mod editor;
#[cfg(test)]
mod host_tests;
pub mod line;
pub mod presets;
pub mod sync;
pub mod tape;
pub mod update_check;
pub mod user_presets;

use echo::{
    BlockSettings, Echo, Mode, SampleSettings, DUCK_RELEASE_MS, HIGH_CUT_OFF_HZ, LOW_CUT_OFF_HZ, MAX_CHANNELS,
    MAX_DUCK_RELEASE_MS, MAX_FEEDBACK, MAX_MOD_HZ, MAX_MOD_MS, MAX_TIME_MS, MIN_DUCK_RELEASE_MS, MIN_MOD_HZ, MIN_TIME_MS,
};
use sync::{tempo_or_default, Division};

/// The meters' floor, in dB.
pub const FLOOR_DB: f32 = -120.0;

pub fn gain_to_db(gain: f32) -> f32 {
    if gain > 0.0 {
        (20.0 * gain.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

/// What the audio thread hands to the editor.
pub struct Shared {
    /// The peak of each input and output channel since the editor last read it, in dB. The
    /// editor swaps them back to the floor, so peaks between frames aren't lost.
    pub input_peak: [AtomicF32; MAX_CHANNELS],
    pub output_peak: [AtomicF32; MAX_CHANNELS],
    /// The lowest ducking gain since the editor last read it, 1 when not ducked.
    pub duck_gain: AtomicF32,
    pub sample_rate: AtomicF32,
    pub channels: AtomicUsize,
    /// The host's tempo, or 0 when it gives none.
    pub tempo: AtomicF32,
    pub playing: AtomicBool,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            input_peak: std::array::from_fn(|_| AtomicF32::new(FLOOR_DB)),
            output_peak: std::array::from_fn(|_| AtomicF32::new(FLOOR_DB)),
            duck_gain: AtomicF32::new(1.0),
            sample_rate: AtomicF32::new(48_000.0),
            channels: AtomicUsize::new(2),
            tempo: AtomicF32::new(0.0),
            playing: AtomicBool::new(false),
        }
    }
}

fn store_max(atomic: &AtomicF32, value: f32) {
    if value > atomic.load(Ordering::Relaxed) {
        atomic.store(value, Ordering::Relaxed);
    }
}

fn store_min(atomic: &AtomicF32, value: f32) {
    if value < atomic.load(Ordering::Relaxed) {
        atomic.store(value, Ordering::Relaxed);
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeParam {
    #[id = "stereo"]
    #[name = "Stereo"]
    Stereo,
    #[id = "ping_pong"]
    #[name = "Ping-pong"]
    PingPong,
    #[id = "dual"]
    #[name = "Dual"]
    Dual,
}

impl ModeParam {
    pub fn mode(self) -> Mode {
        match self {
            Self::Stereo => Mode::Stereo,
            Self::PingPong => Mode::PingPong,
            Self::Dual => Mode::Dual,
        }
    }
}

#[derive(Params)]
pub struct DelayParams {
    /// Whether the editor shows every control or only the main ones (ADR 0013). Saved with
    /// the session but not a parameter: it changes nothing in the sound.
    #[persist = "advanced_view"]
    pub advanced_view: Arc<AtomicBool>,
    #[id = "mode"]
    pub mode: EnumParam<ModeParam>,
    /// Lock the delay times to the host's tempo instead of ms.
    #[id = "sync"]
    pub sync: BoolParam,
    /// The delay time in ms: both sides', or the left's in Dual.
    #[id = "time"]
    pub time: FloatParam,
    /// The right's time in ms in Dual.
    #[id = "time_r"]
    pub time_right: FloatParam,
    #[id = "division"]
    pub division: EnumParam<Division>,
    #[id = "division_r"]
    pub division_right: EnumParam<Division>,
    #[id = "feedback"]
    pub feedback: FloatParam,
    /// The high-pass in the loop.
    #[id = "low_cut"]
    pub low_cut: FloatParam,
    /// The low-pass in the loop.
    #[id = "high_cut"]
    pub high_cut: FloatParam,
    /// Tape wow and flutter.
    #[id = "wobble"]
    pub wobble: FloatParam,
    /// Tape saturation in the loop.
    #[id = "drive"]
    pub drive: FloatParam,
    /// The loop voiced as a bucket brigade (ADR 0022).
    #[id = "bbd"]
    pub bbd: BoolParam,
    /// A sine on the delay time: its depth in ms and its rate (ADR 0022).
    #[id = "mod_depth"]
    pub mod_depth: FloatParam,
    #[id = "mod_rate"]
    pub mod_rate: FloatParam,
    /// How far the input pushes the echoes down.
    #[id = "duck"]
    pub duck: FloatParam,
    /// How fast the echoes come back up once the input stops (ADR 0022).
    #[id = "duck_release"]
    pub duck_release: FloatParam,
    /// The echoes' stereo width.
    #[id = "width"]
    pub width: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
    /// Whether the echoes ring out when the host bypasses the plugin (ADR 0023).
    #[id = "trails"]
    pub trails: BoolParam,
    /// The host's bypass. The plugin keeps running while bypassed so the echoes can ring out.
    #[id = "bypass"]
    pub bypass: BoolParam,
    /// The user preset last loaded or saved, so the menu still shows it after the editor or
    /// the project is reopened (ADR 0016).
    #[persist = "user-preset"]
    pub user_preset: Arc<RwLock<String>>,
}

pub fn hz_to_string(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.2} kHz", v / 1000.0)
    } else if v >= 100.0 {
        format!("{v:.0} Hz")
    } else {
        format!("{v:.1} Hz")
    }
}

fn string_to_hz(text: &str, off: f32) -> Option<f32> {
    let t = text.trim().to_lowercase();
    if t == "off" {
        return Some(off);
    }
    if let Some(k) = t.strip_suffix("khz").or_else(|| t.strip_suffix('k')) {
        return k.trim().parse::<f32>().ok().map(|v| v * 1000.0);
    }
    t.trim_end_matches("hz").trim().parse().ok()
}

pub fn ms_to_string(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.3} s", v / 1000.0)
    } else if v < 10.0 {
        format!("{v:.2} ms")
    } else {
        format!("{v:.1} ms")
    }
}

fn string_to_ms(text: &str) -> Option<f32> {
    let t = text.trim().to_lowercase();
    if let Some(ms) = t.strip_suffix("ms") {
        return ms.trim().parse().ok();
    }
    if let Some(s) = t.strip_suffix('s') {
        return s.trim().parse::<f32>().ok().map(|v| v * 1000.0);
    }
    t.parse().ok()
}

fn percent(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_smoother(SmoothingStyle::Linear(30.0))
        .with_unit("%")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

fn time(name: &str, default: f32) -> FloatParam {
    time_range(name, default, MIN_TIME_MS, MAX_TIME_MS)
}

fn time_range(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_value_to_string(Arc::new(ms_to_string))
        .with_string_to_value(Arc::new(string_to_ms))
}

impl Default for DelayParams {
    fn default() -> Self {
        Self {
            advanced_view: Arc::new(AtomicBool::new(false)),
            mode: EnumParam::new("Mode", ModeParam::Stereo),
            sync: BoolParam::new("Sync", true),
            time: time("Time", 375.0),
            time_right: time("Time right", 500.0),
            division: EnumParam::new("Note", Division::EighthDotted),
            division_right: EnumParam::new("Note right", Division::Quarter),
            feedback: percent("Feedback", 0.4, 0.0, MAX_FEEDBACK),
            low_cut: FloatParam::new(
                "Low cut",
                120.0,
                FloatRange::Skewed { min: LOW_CUT_OFF_HZ, max: 2_000.0, factor: FloatRange::skew_factor(-1.5) },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            // Off up to 20.06 Hz: 20.05 and up shows as "20.1 Hz", which reads back above it.
            .with_value_to_string(Arc::new(|v| if v < LOW_CUT_OFF_HZ + 0.06 { "Off".to_owned() } else { hz_to_string(v) }))
            .with_string_to_value(Arc::new(|t| string_to_hz(t, LOW_CUT_OFF_HZ))),
            high_cut: FloatParam::new(
                "High cut",
                6_000.0,
                FloatRange::Skewed { min: 1_000.0, max: HIGH_CUT_OFF_HZ, factor: FloatRange::skew_factor(-1.0) },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_value_to_string(Arc::new(|v| if v >= HIGH_CUT_OFF_HZ - 5.0 { "Off".to_owned() } else { hz_to_string(v) }))
            .with_string_to_value(Arc::new(|t| string_to_hz(t, HIGH_CUT_OFF_HZ))),
            wobble: percent("Wow & flutter", 0.0, 0.0, 1.0),
            drive: percent("Tape drive", 0.0, 0.0, 1.0),
            bbd: BoolParam::new("BBD", false),
            mod_depth: FloatParam::new("Mod depth", 0.0, FloatRange::Linear { min: 0.0, max: MAX_MOD_MS })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.01)
                .with_value_to_string(Arc::new(|v| if v <= 0.0 { "Off".to_owned() } else { format!("{v:.2} ms") }))
                .with_string_to_value(Arc::new(|t| if t.trim().eq_ignore_ascii_case("off") { Some(0.0) } else { string_to_ms(t) })),
            mod_rate: FloatParam::new(
                "Mod rate",
                0.5,
                FloatRange::Skewed { min: MIN_MOD_HZ, max: MAX_MOD_HZ, factor: FloatRange::skew_factor(-1.5) },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_value_to_string(Arc::new(|v| format!("{v:.2} Hz")))
            .with_string_to_value(Arc::new(|t| t.trim().to_lowercase().trim_end_matches("hz").trim().parse().ok())),
            duck: percent("Duck", 0.0, 0.0, 1.0),
            duck_release: time_range("Duck release", DUCK_RELEASE_MS, MIN_DUCK_RELEASE_MS, MAX_DUCK_RELEASE_MS),
            width: percent("Width", 1.0, 0.0, 2.0),
            mix: percent("Mix", 0.35, 0.0, 1.0),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            trails: BoolParam::new("Trails", true),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            user_preset: Arc::new(RwLock::new(String::new())),
        }
    }
}

/// A note's length in ms at the host's tempo, held to the delay's range.
pub fn synced_ms(division: Division, tempo: Option<f64>) -> f32 {
    (division.ms(tempo_or_default(tempo)) as f32).clamp(MIN_TIME_MS, MAX_TIME_MS)
}

impl DelayParams {
    /// The names of the controls only the advanced view shows that are away from their
    /// defaults, so the simple view can say that something it hides is shaping the sound.
    pub fn hidden_changes(&self) -> Vec<&'static str> {
        fn changed<P: Param>(param: &P) -> bool {
            param.unmodulated_normalized_value() != param.default_normalized_value()
        }
        let modulated = self.mod_depth.unmodulated_plain_value() > 0.0;
        let ducked = self.duck.unmodulated_plain_value() > 0.0;
        [
            ("Wow & flutter", changed(&self.wobble)),
            ("Tape drive", changed(&self.drive)),
            ("BBD", changed(&self.bbd)),
            ("Mod", changed(&self.mod_depth)),
            // The rate and the release only shape the sound while their control is in use.
            ("Mod rate", modulated && changed(&self.mod_rate)),
            ("Duck", changed(&self.duck)),
            ("Duck release", ducked && changed(&self.duck_release)),
            ("Width", changed(&self.width)),
            ("Trails", changed(&self.trails)),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect()
    }

    /// Each side's delay time in ms at the host's tempo (ADR 0004).
    pub fn times_ms(&self, tempo: Option<f64>) -> [f32; MAX_CHANNELS] {
        if self.sync.value() {
            [synced_ms(self.division.value(), tempo), synced_ms(self.division_right.value(), tempo)]
        } else {
            [self.time.value(), self.time_right.value()]
        }
    }

    pub fn block_settings(&self, tempo: Option<f64>) -> BlockSettings {
        BlockSettings {
            mode: self.mode.value().mode(),
            time_ms: self.times_ms(tempo),
            bbd: self.bbd.value(),
            duck_release_ms: self.duck_release.value(),
            bypass: self.bypass.value(),
            trails: self.trails.value(),
        }
    }

    /// The smoothed settings for the next sample, advancing every smoother by one.
    fn next_sample_settings(&self) -> SampleSettings {
        SampleSettings {
            feedback: self.feedback.smoothed.next(),
            low_cut_hz: self.low_cut.smoothed.next(),
            high_cut_hz: self.high_cut.smoothed.next(),
            wobble: self.wobble.smoothed.next(),
            drive: self.drive.smoothed.next(),
            mod_ms: self.mod_depth.smoothed.next(),
            mod_hz: self.mod_rate.smoothed.next(),
            duck: self.duck.smoothed.next(),
            width: self.width.smoothed.next(),
            mix: self.mix.smoothed.next(),
            output_gain: util::db_to_gain(self.output.smoothed.next()),
        }
    }
}

pub struct OpenDelay {
    params: Arc<DelayParams>,
    editor_state: Arc<EguiEditorState>,
    shared: Arc<Shared>,
    /// Created in `activate()`, once the sample rate is known.
    engine: Option<Echo>,
}

impl Default for OpenDelay {
    fn default() -> Self {
        Self {
            params: Arc::new(DelayParams::default()),
            editor_state: editor::default_state(),
            shared: Arc::new(Shared::default()),
            engine: None,
        }
    }
}

const fn layout(channels: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(channels),
        main_output_channels: NonZeroU32::new(channels),
        names: PortNames { layout: None, main_input: Some("Input"), main_output: Some("Output"), aux_inputs: &[], aux_outputs: &[] },
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for OpenDelay {
    const NAME: &'static str = "Open Delay";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[layout(2), layout(1)];

    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.editor_state.clone(), self.params.clone(), self.shared.clone())
    }

    fn activate(
        &mut self,
        audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        // The dry signal is never delayed, so there's no latency to report (ADR 0008).
        context.set_latency_samples(0);
        // The delay lines are allocated here, never in `process`.
        self.engine = Some(Echo::new(buffer_config.sample_rate));
        self.shared.sample_rate.store(buffer_config.sample_rate, Ordering::Relaxed);
        let channels = audio_io_layout.main_output_channels.map_or(2, |c| c.get() as usize);
        self.shared.channels.store(channels.min(MAX_CHANNELS), Ordering::Relaxed);
        true
    }

    fn reset(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(engine) = self.engine.as_mut() else {
            return ProcessStatus::Normal;
        };
        let params = &*self.params;
        let shared = &*self.shared;

        let transport = context.transport();
        shared.tempo.store(transport.tempo.unwrap_or(0.0) as f32, Ordering::Relaxed);
        shared.playing.store(transport.playing, Ordering::Relaxed);
        engine.set_block(&params.block_settings(transport.tempo));

        let mut input = [0.0; MAX_CHANNELS];
        let mut output = [0.0; MAX_CHANNELS];
        let mut in_peak = [0.0f32; MAX_CHANNELS];
        let mut out_peak = [0.0f32; MAX_CHANNELS];
        let mut duck = 1.0f32;
        for mut samples in buffer.iter_samples() {
            let settings = params.next_sample_settings();
            let channels = samples.len().min(MAX_CHANNELS);
            for c in 0..channels {
                input[c] = samples.get_mut(c).copied().unwrap_or(0.0);
                in_peak[c] = in_peak[c].max(input[c].abs());
            }
            let frame = engine.process(&settings, &input[..channels], &mut output[..channels]);
            duck = duck.min(frame.duck_gain);
            for c in 0..channels {
                if let Some(sample) = samples.get_mut(c) {
                    *sample = output[c];
                }
                out_peak[c] = out_peak[c].max(output[c].abs());
            }
        }

        for c in 0..MAX_CHANNELS {
            store_max(&shared.input_peak[c], gain_to_db(in_peak[c]));
            store_max(&shared.output_peak[c], gain_to_db(out_peak[c]));
        }
        store_min(&shared.duck_gain, duck);
        ProcessStatus::Normal
    }
}

impl ClapPlugin for OpenDelay {
    const CLAP_ID: &'static str = "com.hamelatoire.delay";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("A tempo-synced stereo, ping-pong and dual delay with filtered, tape-style feedback, ducking and width");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Delay,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for OpenDelay {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoireDlay_";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Delay];
}

nice_export_clap!(OpenDelay);
nice_export_vst3!(OpenDelay);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips() {
        assert_eq!(hz_to_string(800.0), "800 Hz");
        assert_eq!(string_to_hz("off", LOW_CUT_OFF_HZ), Some(LOW_CUT_OFF_HZ));
        assert_eq!(string_to_hz("off", HIGH_CUT_OFF_HZ), Some(HIGH_CUT_OFF_HZ));
        assert_eq!(string_to_hz("2k", 0.0), Some(2000.0));
        assert_eq!(ms_to_string(375.0), "375.0 ms");
        assert_eq!(ms_to_string(1500.0), "1.500 s");
        assert_eq!(string_to_ms("375 ms"), Some(375.0));
        assert_eq!(string_to_ms("1.5 s"), Some(1500.0));
        assert_eq!(string_to_ms("80"), Some(80.0));
    }

    /// clap-validator's `param-conversions`: a value's text, read back and written again, must
    /// give the same text. A value that shows as "20.0 Hz" used to read back as Off.
    #[test]
    fn the_cuts_text_round_trips_next_to_off() {
        let params = DelayParams::default();
        for (param, lo, hi) in [(&params.low_cut, LOW_CUT_OFF_HZ, 40.0), (&params.high_cut, 19_900.0, HIGH_CUT_OFF_HZ)] {
            let steps = 2_000;
            for i in 0..=steps {
                let hz = lo + (hi - lo) * i as f32 / steps as f32;
                let text = param.normalized_value_to_string(param.preview_normalized(hz), true);
                let back = param.string_to_normalized_value(&text).unwrap_or_else(|| panic!("{text} doesn't parse"));
                let again = param.normalized_value_to_string(back, true);
                assert_eq!(text, again, "{hz} Hz -> {text} -> {again}");
            }
        }
    }

    #[test]
    fn defaults() {
        let params = DelayParams::default();
        // A dotted eighth at the fallback 120 BPM.
        assert_eq!(params.times_ms(None), [375.0, 500.0]);
        assert_eq!(params.times_ms(Some(100.0)), [450.0, 600.0]);
        assert_eq!(params.block_settings(None).mode, Mode::Stereo);
        assert_eq!(params.output.value(), 0.0);
    }

    /// Sets a parameter the way a host does.
    fn set_plain<P: Param>(param: &P, value: P::Plain) {
        // SAFETY: the parameter outlives the call, and nothing else reads it meanwhile.
        unsafe { param.as_ptr()._internal_set_normalized_value(param.preview_normalized(value)) };
    }

    #[test]
    fn simple_view_flags_hidden_controls_that_shape_the_sound() {
        let params = DelayParams::default();
        assert!(params.hidden_changes().is_empty());
        set_plain(&params.duck, 0.5);
        set_plain(&params.wobble, 0.2);
        assert_eq!(params.hidden_changes(), ["Wow & flutter", "Duck"]);
        // Controls the simple view shows don't count.
        set_plain(&params.feedback, 0.8);
        set_plain(&params.high_cut, 3_000.0);
        set_plain(&params.mode, ModeParam::PingPong);
        assert_eq!(params.hidden_changes().len(), 2);
        // Back at the default, a control stops counting.
        set_plain(&params.duck, 0.0);
        assert_eq!(params.hidden_changes(), ["Wow & flutter"]);
    }

    #[test]
    fn the_view_is_saved_with_the_session() {
        let params = DelayParams::default();
        params.advanced_view.store(true, Ordering::Relaxed);
        let saved = params.serialize_fields();
        let loaded = DelayParams::default();
        assert!(!loaded.advanced_view.load(Ordering::Relaxed));
        loaded.deserialize_fields(&saved);
        assert!(loaded.advanced_view.load(Ordering::Relaxed));
    }

    #[test]
    fn synced_times_are_held_in_range() {
        // A bar at 30 BPM is 8 s, longer than the line.
        assert_eq!(synced_ms(Division::Bar1, Some(30.0)), MAX_TIME_MS);
        assert_eq!(synced_ms(Division::Bar1, Some(120.0)), 2_000.0);
    }

    #[test]
    fn unity_output_gain_is_exact() {
        // Mix 0 is only bit-transparent if 0 dB is exactly 1.
        assert_eq!(util::db_to_gain(0.0), 1.0);
    }

    /// Sets every parameter a preset sets, the way the host does when the editor applies it.
    fn load_preset(params: &DelayParams, preset: &presets::Preset) {
        for (id, ptr, _) in params.param_map() {
            unsafe {
                if let Some(t) = preset.target(&id, ptr) {
                    ptr._internal_set_normalized_value(t);
                }
            }
        }
    }

    #[test]
    fn nan_free_through_every_preset() {
        for preset in &presets::PRESETS {
            let params = DelayParams::default();
            load_preset(&params, preset);
            let mut engine = Echo::new(48_000.0);
            engine.set_block(&params.block_settings(Some(120.0)));
            // The parameters' values, without the smoothers the host would have reset.
            let s = SampleSettings {
                feedback: params.feedback.value(),
                low_cut_hz: params.low_cut.value(),
                high_cut_hz: params.high_cut.value(),
                wobble: params.wobble.value(),
                drive: params.drive.value(),
                mod_ms: params.mod_depth.value(),
                mod_hz: params.mod_rate.value(),
                duck: params.duck.value(),
                width: params.width.value(),
                mix: params.mix.value(),
                output_gain: util::db_to_gain(params.output.value()),
            };
            let mut heard = false;
            for i in 0..48_000 * 6 {
                // Half a second of a loud chord, then the tail.
                let x = if i < 24_000 { 0.8 * ((i as f32 * 0.031).sin() + (i as f32 * 0.047).sin()) * 0.5 } else { 0.0 };
                let mut y = [0.0; 2];
                engine.process(&s, &[x, -x * 0.7], &mut y);
                for v in y {
                    assert!(v.is_finite() && (v == 0.0 || v.abs() >= f32::MIN_POSITIVE), "{}: {v:e} at {i}", preset.name);
                    assert!(v.abs() < 4.0, "{}: {v} at {i}", preset.name);
                    heard |= i > 24_000 && v != 0.0;
                }
            }
            assert!(heard, "{}: no echoes", preset.name);
        }
    }

    #[test]
    fn presets_name_real_parameters_in_range() {
        let params = DelayParams::default();
        let map = params.param_map();
        let names: Vec<_> = presets::PRESETS.iter().map(|p| p.name).collect();
        let unique: std::collections::BTreeSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len(), "{names:?}");
        for preset in &presets::PRESETS {
            for &(id, plain) in preset.values {
                assert!(!presets::KEPT.contains(&id), "{}: sets {id}, which presets keep", preset.name);
                let (_, ptr, _) = map.iter().find(|(i, _, _)| i == id).unwrap_or_else(|| panic!("{}: no parameter {id}", preset.name));
                let back = unsafe { ptr.preview_plain(ptr.preview_normalized(plain)) };
                assert!((back - plain).abs() <= plain.abs() * 1e-3 + 1e-3, "{}: {id} = {plain} comes back as {back}", preset.name);
            }
        }
    }

    #[test]
    fn an_applied_preset_is_recognised_until_a_knob_moves() {
        let params = DelayParams::default();
        assert!(presets::current(&params).is_none());
        for preset in &presets::PRESETS {
            load_preset(&params, preset);
            assert_eq!(presets::current(&params).map(|p| p.name), Some(preset.name));
            // The global controls don't count.
            set_plain(&params.mix, 0.8);
            set_plain(&params.output, -3.0);
            assert_eq!(presets::current(&params).map(|p| p.name), Some(preset.name));
        }
        set_plain(&params.feedback, 0.9);
        assert!(presets::current(&params).is_none());
    }

    #[test]
    fn presets_set_the_enums_they_name() {
        let params = DelayParams::default();
        let by_name = |name: &str| presets::PRESETS.iter().find(|p| p.name == name).unwrap();
        load_preset(&params, by_name("Ambient Wash"));
        assert_eq!(params.mode.value(), ModeParam::Dual);
        assert_eq!(params.division.value(), Division::QuarterDotted);
        assert_eq!(params.division_right.value(), Division::Half);
        load_preset(&params, by_name("Ping-Pong"));
        assert_eq!(params.mode.value(), ModeParam::PingPong);
        assert_eq!(params.division.value(), Division::Quarter);
        // Left out, so back to the default.
        assert_eq!(params.division_right.value(), Division::Quarter);
        load_preset(&params, by_name("Slapback"));
        assert!(!params.sync.value());
        assert_eq!(params.times_ms(None)[0], 110.0);
    }
}
