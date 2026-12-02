use crate::echo::{echo_taps, mix_gains, BlockSettings, Mode, MAX_TIME_MS};
use crate::presets::{current, KEPT, PRESETS};
use crate::user_presets::{Factory, PresetMenu};
use crate::{ms_to_string, DelayParams, ModeParam, OpenDelay, Shared, FLOOR_DB};
use egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape as Path, Stroke, Vec2};
use nice_plug::{context::gui::GuiContext, editor::dpi::LogicalSize, prelude::*};
use nice_plug_egui::{
    create_egui_editor, resizable_window::ResizableWindow, EguiEditor, EguiEditorState,
    EguiNiceSettings, NiceEguiApp, RepaintNotifier,
};
use std::f32::consts::PI;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

const BACKGROUND: Color32 = Color32::from_rgb(18, 22, 28);
const PANEL: Color32 = Color32::from_rgb(27, 34, 43);
const GRAPH: Color32 = Color32::from_rgb(13, 17, 23);
const GRID: Color32 = Color32::from_rgb(44, 53, 66);
const FAINT: Color32 = Color32::from_rgb(28, 35, 45);
const LABEL: Color32 = Color32::from_rgb(130, 142, 158);
const TEXT: Color32 = Color32::from_gray(220);
const ACCENT: Color32 = Color32::from_rgb(110, 200, 220);
const NEGATIVE: Color32 = Color32::from_rgb(240, 160, 70);
const LEVEL: Color32 = Color32::from_rgb(90, 200, 130);
const HOT: Color32 = Color32::from_rgb(235, 80, 70);
const DIM: Color32 = Color32::from_gray(80);
/// The left channel's echoes, and the right's.
const SIDE: [Color32; 2] = [Color32::from_rgb(110, 200, 220), Color32::from_rgb(240, 170, 90)];
const DRY: Color32 = Color32::from_gray(150);

const WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(1000.0, 620.0);
const MIN_SIZE: LogicalSize<f32> = LogicalSize::new(960.0, 580.0);

const METER_MIN: f32 = -60.0;
const METER_MAX: f32 = 6.0;
const FALL_DB_PER_SECOND: f32 = 30.0;
/// How fast the drawn ducking recovers, in units of gain per second.
const DUCK_RISE_PER_SECOND: f32 = 3.0;
/// Echoes quieter than this aren't drawn (-40 dB).
const TAP_FLOOR: f32 = 0.01;

pub type Editor = EguiEditor<DelayEditor>;

pub fn default_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(WINDOW_SIZE, 1.0)
}

pub fn create(editor_state: Arc<EguiEditorState>, params: Arc<DelayParams>, shared: Arc<Shared>) -> Option<Editor> {
    create_egui_editor(
        editor_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new().with_resize_hint(ResizeHint::resizable().with_min_logical_size(MIN_SIZE)),
        DelayEditor {
            presets: PresetMenu::new(OpenDelay::NAME, OpenDelay::CLAP_ID, &KEPT, params.user_preset.clone()),
            params,
            shared,
            gui: None,
            meters: Meters::default(),
        },
    )
}

/// The meters as drawn: they jump up to a new peak and fall back slowly, and the ducking jumps
/// down and comes back up slowly.
struct Meters {
    input: [f32; 2],
    output: [f32; 2],
    duck: f32,
    last: Option<Instant>,
}

impl Default for Meters {
    fn default() -> Self {
        Self { input: [FLOOR_DB; 2], output: [FLOOR_DB; 2], duck: 1.0, last: None }
    }
}

impl Meters {
    fn update(&mut self, shared: &Shared) {
        let now = Instant::now();
        let seconds = self.last.map_or(0.0, |t| (now - t).as_secs_f32());
        self.last = Some(now);
        let fall = seconds * FALL_DB_PER_SECOND;
        for c in 0..2 {
            self.input[c] = (self.input[c] - fall).max(shared.input_peak[c].swap(FLOOR_DB, Ordering::Relaxed));
            self.output[c] = (self.output[c] - fall).max(shared.output_peak[c].swap(FLOOR_DB, Ordering::Relaxed));
        }
        let duck = shared.duck_gain.swap(1.0, Ordering::Relaxed);
        self.duck = (self.duck + seconds * DUCK_RISE_PER_SECOND).min(duck).min(1.0);
    }
}

pub struct DelayEditor {
    params: Arc<DelayParams>,
    shared: Arc<Shared>,
    /// Only set while the window is open.
    gui: Option<GuiContext>,
    meters: Meters,
    /// The preset menu, with the user presets (ADR 0016).
    presets: PresetMenu,
}

impl NiceEguiApp for DelayEditor {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        ctx.set_global_style(style);
        self.gui = Some(gui);
        self.presets.refresh();
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.as_ref() else {
            return;
        };
        let setter = &gui.param_setter();
        let (params, shared) = (&*self.params, &*self.shared);
        self.meters.update(shared);
        let meters = &self.meters;
        let advanced = params.advanced_view.load(Ordering::Relaxed);
        ui.ctx().request_repaint();

        ResizableWindow::new("resize")
            .min_size(Vec2::new(MIN_SIZE.width, MIN_SIZE.height))
            .show(ui, |ui| {
                egui::Frame::default().inner_margin(10.0).show(ui, |ui| {
                    top_bar(ui, gui, setter, params, shared, &mut self.presets);
                    ui.add_space(6.0);

                    let full = ui.available_rect_before_wrap();
                    ui.allocate_rect(full, Sense::hover());
                    let gap = 10.0;
                    let bottom = Rect::from_min_max(Pos2::new(full.left(), full.bottom() - 150.0), full.max);
                    let top = Rect::from_min_max(full.min, Pos2::new(full.right(), bottom.top() - gap));
                    let meters_rect = Rect::from_min_max(Pos2::new(top.right() - 150.0, top.top()), top.max);
                    let taps_rect = Rect::from_min_max(top.min, Pos2::new(meters_rect.left() - gap, top.bottom()));

                    taps_view(ui, taps_rect, params, shared, meters.duck, advanced);
                    level_meters(ui, meters_rect, meters, shared, params);
                    controls(ui, setter, bottom, params, shared, advanced);
                });
            });
    }
}

fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

/// The host's tempo, if it gives one.
fn host_tempo(shared: &Shared) -> Option<f64> {
    let tempo = shared.tempo.load(Ordering::Relaxed);
    (tempo > 0.0).then_some(tempo as f64)
}

fn top_bar(ui: &mut egui::Ui, gui: &GuiContext, setter: &ParamSetter, params: &DelayParams, shared: &Shared, presets: &mut PresetMenu) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("OPEN DELAY").size(17.0).strong().color(Color32::from_gray(225)));
        ui.add_space(20.0);
        let mode = params.mode.value();
        for (m, text, hover) in [
            (ModeParam::Stereo, "STEREO", "Each side echoes itself, both at the same time"),
            (ModeParam::PingPong, "PING-PONG", "The input, summed to mono, echoes left, then right, then left..."),
            (ModeParam::Dual, "DUAL", "Each side echoes itself at its own time"),
        ] {
            if ui
                .add_sized([92.0, 22.0], egui::Button::selectable(mode == m, text).wrap_mode(egui::TextWrapMode::Extend))
                .on_hover_text(hover)
                .clicked()
                && mode != m
            {
                set(setter, &params.mode, m);
            }
        }
        ui.add_space(20.0);
        let advanced = params.advanced_view.load(Ordering::Relaxed);
        for (text, value, hover) in [
            ("SIMPLE", false, "The main controls only. The hidden ones keep working as set"),
            ("ADVANCED", true, "Every control: adds wow, drive, duck and width"),
        ] {
            if ui.add_sized([84.0, 22.0], egui::Button::selectable(advanced == value, text)).on_hover_text(hover).clicked() {
                params.advanced_view.store(value, Ordering::Relaxed);
            }
        }
        ui.add_space(20.0);
        ui.label(RichText::new("PRESET").color(LABEL));
        let factory: Vec<Factory> = PRESETS.iter().map(|p| Factory { name: p.name, description: p.description }).collect();
        let selected = current(params).and_then(|c| PRESETS.iter().position(|p| p.name == c.name));
        if let Some(preset) = presets.ui(ui, params, gui, &factory, selected).and_then(|i| PRESETS.get(i)) {
            preset.apply(params, gui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let playing = shared.playing.load(Ordering::Relaxed);
            let text = match host_tempo(shared) {
                Some(tempo) => format!("{tempo:.1} BPM"),
                None => "no host tempo (120 BPM)".to_owned(),
            };
            ui.label(RichText::new(text).color(if playing { ACCENT } else { LABEL }));
        });
    });
}

/// A grid step in ms that gives about `lines` lines across `span` ms.
fn nice_step(span: f32, lines: f32) -> f32 {
    let raw = span / lines;
    let power = 10f32.powf(raw.log10().floor());
    let m = raw / power;
    power * if m < 1.5 { 1.0 } else if m < 3.5 { 2.0 } else if m < 7.5 { 5.0 } else { 10.0 }
}

/// The echoes of one hit: the dry hit at 0, then each echo, left above the line and right
/// below, as tall as it is loud. Ghosts show how loud the echoes would be without ducking.
/// In the simple view, a note naming the hidden controls that are changed takes the place of
/// the tags.
fn taps_view(ui: &mut egui::Ui, rect: Rect, params: &DelayParams, shared: &Shared, duck: f32, advanced: bool) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, GRAPH);
    let plot = Rect::from_min_max(rect.min + Vec2::new(16.0, 34.0), rect.max - Vec2::new(16.0, 26.0));
    let stereo = shared.channels.load(Ordering::Relaxed) > 1;
    let tempo = host_tempo(shared);
    let block = BlockSettings { mode: params.mode.value().mode(), time_ms: params.times_ms(tempo) };
    let times = block.line_times_ms();
    let feedback = params.feedback.value();
    let longest = if block.mode == Mode::Dual && stereo { times[0].max(times[1]) } else { times[0] };

    // Show up to where the echoes fade out, but at least two and a half echoes.
    let mut last = 0.0f32;
    echo_taps(&block, feedback, if stereo { 2 } else { 1 }, longest * 24.0, TAP_FLOOR, |t| last = last.max(t.time_ms));
    let span = (last * 1.08).max(longest * 2.5).min(MAX_TIME_MS * 24.0);
    let x_of = |ms: f32| plot.left() + ms / span * plot.width();
    let mid = plot.center().y;
    let half = plot.height() * 0.5 - 4.0;

    // The grid: beats when synced, round ms otherwise.
    if params.sync.value() {
        let beat = 60_000.0 / crate::sync::tempo_or_default(tempo) as f32;
        let every = if span / beat > 48.0 { 4 } else { 1 };
        let mut i = 0;
        while i as f32 * beat <= span {
            let x = x_of(i as f32 * beat);
            let bar = i % 4 == 0;
            painter.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.0, if bar { GRID } else { FAINT }));
            if bar && i > 0 {
                painter.text(Pos2::new(x + 3.0, plot.bottom() + 4.0), Align2::LEFT_TOP, format!("bar {}", i / 4 + 1), FontId::proportional(10.0), DIM);
            }
            i += every;
        }
    } else {
        let step = nice_step(span, 8.0);
        let mut ms = 0.0;
        while ms <= span {
            let x = x_of(ms);
            painter.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.0, FAINT));
            if ms > 0.0 {
                let text = if step >= 1000.0 { format!("{} s", ms / 1000.0) } else { format!("{ms:.0}") };
                painter.text(Pos2::new(x + 3.0, plot.bottom() + 4.0), Align2::LEFT_TOP, text, FontId::proportional(10.0), DIM);
            }
            ms += step;
        }
        painter.text(Pos2::new(plot.left() + 3.0, plot.bottom() + 4.0), Align2::LEFT_TOP, "ms", FontId::proportional(10.0), DIM);
    }
    painter.line_segment([Pos2::new(plot.left(), mid), Pos2::new(plot.right(), mid)], Stroke::new(1.0, GRID));
    if stereo {
        painter.text(Pos2::new(plot.right(), plot.top()), Align2::RIGHT_TOP, "L", FontId::proportional(11.0), SIDE[0]);
        painter.text(Pos2::new(plot.right(), plot.bottom()), Align2::RIGHT_BOTTOM, "R", FontId::proportional(11.0), SIDE[1]);
    }

    // The dry hit, then the echoes, scaled by the mix.
    let (dry_gain, wet_gain) = mix_gains(params.mix.value());
    let width = (plot.width() / span * longest * 0.25).clamp(2.0, 6.0);
    let stem = |x: f32, gain: f32, channel: usize, color: Color32, filled: bool| {
        let h = gain.clamp(0.0, 1.0) * half;
        let r = if channel == 0 {
            Rect::from_min_max(Pos2::new(x - width * 0.5, mid - h), Pos2::new(x + width * 0.5, mid))
        } else {
            Rect::from_min_max(Pos2::new(x - width * 0.5, mid), Pos2::new(x + width * 0.5, mid + h))
        };
        if filled {
            painter.rect_filled(r, 1.0, color);
        } else {
            painter.rect_stroke(r, 1.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }
    };
    for c in 0..if stereo { 2 } else { 1 } {
        if dry_gain > 0.0 {
            stem(x_of(0.0), dry_gain, c, DRY, true);
        }
    }
    echo_taps(&block, feedback, if stereo { 2 } else { 1 }, span, TAP_FLOOR, |t| {
        let x = x_of(t.time_ms);
        let color = SIDE[t.channel];
        if duck < 0.999 {
            stem(x, t.gain * wet_gain, t.channel, color.gamma_multiply(0.5), false);
        }
        stem(x, t.gain * wet_gain * duck, t.channel, color, true);
    });

    painter.text(rect.left_top() + Vec2::new(12.0, 8.0), Align2::LEFT_TOP, "ECHOES", FontId::proportional(12.0), LABEL);
    let describe = |c: usize| {
        let ms = ms_to_string(times[c]);
        if params.sync.value() {
            let note = if c == 0 { params.division.to_string() } else { params.division_right.to_string() };
            format!("{note}  ({ms})")
        } else {
            ms
        }
    };
    let summary = if block.mode == Mode::Dual && stereo { format!("L {}    R {}", describe(0), describe(1)) } else { describe(0) };
    painter.text(rect.right_top() + Vec2::new(-12.0, 8.0), Align2::RIGHT_TOP, summary, FontId::proportional(12.0), TEXT);
    let mut tags = Vec::new();
    if params.wobble.value() > 0.0 {
        tags.push("wow & flutter");
    }
    if params.drive.value() > 0.0 {
        tags.push("tape drive");
    }
    if duck < 0.999 {
        tags.push("ducking");
    }
    let hidden = if advanced { Vec::new() } else { params.hidden_changes() };
    if !hidden.is_empty() {
        let text = format!("Also set in Advanced: {}", hidden.join(", "));
        let area = Rect::from_min_size(rect.left_top() + Vec2::new(80.0, 6.0), Vec2::new(rect.width() * 0.55, 18.0));
        let label = egui::Label::new(RichText::new(text).size(12.0).color(NEGATIVE)).truncate().sense(Sense::click());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if child.add(label).on_hover_text("These controls are hidden here but still shape the sound. Click to show them").clicked() {
            params.advanced_view.store(true, Ordering::Relaxed);
        }
    } else if !tags.is_empty() {
        painter.text(rect.left_top() + Vec2::new(80.0, 8.0), Align2::LEFT_TOP, tags.join("  ·  "), FontId::proportional(12.0), DIM);
    }
}

fn level_meters(ui: &mut egui::Ui, rect: Rect, meters: &Meters, shared: &Shared, params: &DelayParams) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, PANEL);
    let channels = shared.channels.load(Ordering::Relaxed).clamp(1, 2);
    // The mix as a dry/wet bar along the bottom.
    let mix_bar = Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.bottom() - 18.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 12.0));
    let bars = Rect::from_min_max(rect.min + Vec2::new(8.0, 30.0), Pos2::new(rect.right() - 8.0, mix_bar.top() - 44.0));
    let column = bars.width() / 3.0;
    let y_of = |db: f32| bars.bottom() - ((db - METER_MIN) / (METER_MAX - METER_MIN)).clamp(0.0, 1.0) * bars.height();
    for (index, (title, values)) in [("IN", &meters.input), ("OUT", &meters.output)].into_iter().enumerate() {
        let area = Rect::from_min_size(Pos2::new(bars.left() + column * index as f32, bars.top()), Vec2::new(column, bars.height()));
        let width = (column - 14.0) / channels as f32;
        for (c, &db) in values[..channels].iter().enumerate() {
            let left = area.left() + 5.0 + c as f32 * (width + 3.0);
            let bar = Rect::from_min_max(Pos2::new(left, area.top()), Pos2::new(left + width, area.bottom()));
            painter.rect_filled(bar, 2.0, GRAPH);
            let color = if db > 0.0 { HOT } else if db > -6.0 { Color32::from_rgb(230, 200, 80) } else { LEVEL };
            painter.rect_filled(Rect::from_min_max(Pos2::new(bar.left(), y_of(db)), bar.max), 2.0, color);
        }
        let y0 = y_of(0.0);
        painter.line_segment([Pos2::new(area.left() + 3.0, y0), Pos2::new(area.right() - 3.0, y0)], Stroke::new(1.0, LABEL));
        painter.text(Pos2::new(area.center().x, rect.top() + 10.0), Align2::CENTER_TOP, title, FontId::proportional(12.0), LABEL);
        let peak = values[..channels].iter().copied().fold(FLOOR_DB, f32::max);
        let text = if peak <= METER_MIN { "-∞".to_owned() } else { format!("{peak:.1}") };
        painter.text(Pos2::new(area.center().x, bars.bottom() + 6.0), Align2::CENTER_TOP, text, FontId::proportional(12.0), TEXT);
    }
    // The ducking, hanging down from the top: how far the echoes are pushed down.
    {
        let area = Rect::from_min_size(Pos2::new(bars.left() + column * 2.0, bars.top()), Vec2::new(column, bars.height()));
        let bar = Rect::from_min_max(Pos2::new(area.left() + 8.0, area.top()), Pos2::new(area.right() - 8.0, area.bottom()));
        painter.rect_filled(bar, 2.0, GRAPH);
        let reduction = 1.0 - meters.duck;
        painter.rect_filled(Rect::from_min_max(bar.min, Pos2::new(bar.right(), bar.top() + reduction * bar.height())), 2.0, NEGATIVE);
        painter.text(Pos2::new(area.center().x, rect.top() + 10.0), Align2::CENTER_TOP, "DUCK", FontId::proportional(12.0), LABEL);
        let text = if reduction < 0.005 { "0".to_owned() } else { format!("-{:.0}%", reduction * 100.0) };
        painter.text(Pos2::new(area.center().x, bars.bottom() + 6.0), Align2::CENTER_TOP, text, FontId::proportional(12.0), TEXT);
    }
    let mix = params.mix.value();
    painter.text(Pos2::new(mix_bar.left(), mix_bar.top() - 4.0), Align2::LEFT_BOTTOM, "DRY", FontId::proportional(10.0), LABEL);
    painter.text(Pos2::new(mix_bar.right(), mix_bar.top() - 4.0), Align2::RIGHT_BOTTOM, "WET", FontId::proportional(10.0), LABEL);
    painter.rect_filled(mix_bar, 2.0, GRAPH);
    painter.rect_filled(Rect::from_min_max(mix_bar.min, Pos2::new(mix_bar.left() + mix * mix_bar.width(), mix_bar.bottom())), 2.0, ACCENT);
}

/// The sections of knobs along the bottom: time, feedback, tape and output in the advanced
/// view, and time, feedback and a smaller output in the simple one (ADR 0013).
fn controls(ui: &mut egui::Ui, setter: &ParamSetter, rect: Rect, params: &DelayParams, shared: &Shared, advanced: bool) {
    let gap = 10.0;
    let (cells, gaps) = if advanced { (12.0, 3.0) } else { (8.0, 2.0) };
    let cell = (rect.width() - gaps * gap) / cells;
    let mut left = rect.left();
    let mut section = |cells: f32| {
        let r = Rect::from_min_max(Pos2::new(left, rect.top()), Pos2::new(left + cells * cell, rect.bottom()));
        left = r.right() + gap;
        r
    };
    let time_rect = section(3.0);
    let loop_rect = section(3.0);
    let tape_rect = if advanced { section(2.0) } else { Rect::NOTHING };
    let out_rect = section(if advanced { 4.0 } else { 2.0 });
    let knob_area = |r: Rect, i: usize| Rect::from_min_size(Pos2::new(r.left() + cell * i as f32, r.top() + 30.0), Vec2::new(cell, 84.0));

    let mut sections = vec![(time_rect, "TIME"), (loop_rect, "FEEDBACK"), (out_rect, "OUTPUT")];
    if advanced {
        sections.insert(2, (tape_rect, "TAPE"));
    }
    for (r, title) in sections {
        ui.painter().rect_filled(r, 6.0, PANEL);
        ui.painter().text(r.left_top() + Vec2::new(12.0, 8.0), Align2::LEFT_TOP, title, FontId::proportional(12.0), LABEL);
    }
    let stereo = shared.channels.load(Ordering::Relaxed) > 1;
    let dual = params.mode.value() == ModeParam::Dual && stereo;

    let sync = params.sync.value();
    let (left_label, right_label) = if dual { ("LEFT", "RIGHT") } else { ("TIME", "RIGHT") };
    if sync {
        knob(ui, setter, &params.division, left_label, "The delay as a note length at the host's tempo. A bar is four beats", true, 0.0, knob_area(time_rect, 0));
        knob(ui, setter, &params.division_right, right_label, "The right side's note length, in Dual mode", dual, 0.0, knob_area(time_rect, 1));
    } else {
        knob(ui, setter, &params.time, left_label, "The delay time. Type a value like 375 ms or 1.2 s", true, 0.0, knob_area(time_rect, 0));
        knob(ui, setter, &params.time_right, right_label, "The right side's delay time, in Dual mode", dual, 0.0, knob_area(time_rect, 1));
    }
    {
        let area = Rect::from_min_max(Pos2::new(time_rect.left() + cell * 2.0 + 4.0, time_rect.top() + 34.0), Pos2::new(time_rect.right() - 12.0, time_rect.top() + 100.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.spacing_mut().item_spacing = Vec2::new(4.0, 8.0);
        let w = area.width();
        if child.add_sized([w, 24.0], egui::Button::selectable(!sync, "MS")).on_hover_text("A free time in ms").clicked() && sync {
            set(setter, &params.sync, false);
        }
        if child
            .add_sized([w, 24.0], egui::Button::selectable(sync, "SYNC"))
            .on_hover_text("A note length at the host's tempo: straight, dotted or triplet")
            .clicked()
            && !sync
        {
            set(setter, &params.sync, true);
        }
    }

    knob(ui, setter, &params.feedback, "FEEDBACK", "How much of each echo comes back as the next one", true, 0.0, knob_area(loop_rect, 0));
    knob(ui, setter, &params.low_cut, "LOW CUT", "A high-pass in the loop: each repeat gets thinner", true, 0.0, knob_area(loop_rect, 1));
    knob(ui, setter, &params.high_cut, "HIGH CUT", "A low-pass in the loop: each repeat gets darker", true, 0.0, knob_area(loop_rect, 2));

    if advanced {
        knob(ui, setter, &params.wobble, "WOW", "Wow and flutter: the tape's speed wobbles, bending the echoes' pitch", true, 0.0, knob_area(tape_rect, 0));
        knob(ui, setter, &params.drive, "DRIVE", "Tape saturation in the loop: rounds off loud repeats, more with each pass", true, 0.0, knob_area(tape_rect, 1));

        knob(ui, setter, &params.duck, "DUCK", "Pushes the echoes down while you play, and lets them back up in the gaps", true, 0.0, knob_area(out_rect, 0));
        let unity = params.width.preview_normalized(1.0);
        knob(ui, setter, &params.width, "WIDTH", "The echoes' stereo width. 0% is mono, 200% twice as wide", stereo, unity, knob_area(out_rect, 1));
    }
    // Mix and Output follow Duck and Width, or start the section in the simple view.
    let first = if advanced { 2 } else { 0 };
    knob(ui, setter, &params.mix, "MIX", "Dry against wet: the dry stays full up to 50%, the wet is full from 50%. 0% is the dry signal untouched", true, 0.0, knob_area(out_rect, first));
    let zero = params.output.preview_normalized(0.0);
    knob(ui, setter, &params.output, "OUTPUT", "The level after the mix", true, zero, knob_area(out_rect, first + 1));
}

/// steps), double-click to reset it. The arc fills from `origin`, a normalized value.
#[allow(clippy::too_many_arguments)]
fn knob<P: Param>(ui: &mut egui::Ui, setter: &ParamSetter, param: &P, label: &str, hover: &str, enabled: bool, origin: f32, area: Rect) {
    let size = 44.0;
    let knob_rect = Rect::from_center_size(Pos2::new(area.center().x, area.top() + size / 2.0), Vec2::splat(size));
    let id = ui.scope_id().with(label);
    let response = ui.interact(knob_rect, id, Sense::click_and_drag()).on_hover_text(hover);

    if response.double_clicked() {
        set(setter, param, param.default_plain_value());
    } else if response.drag_started() {
        setter.begin_set_parameter(param);
        let start = param.unmodulated_normalized_value();
        ui.data_mut(|d| d.insert_temp(id, start));
    } else if response.dragged() {
        // Accumulate the drag separately, since the parameter rounds to its step size.
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = -response.drag_delta().y / if fine { 1000.0 } else { 200.0 };
        let normalized = ui.data_mut(|d| {
            let value = d.get_temp_mut_or(id, param.unmodulated_normalized_value());
            *value = (*value + delta).clamp(0.0, 1.0);
            *value
        });
        setter.set_parameter_normalized(param, normalized);
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }

    let painter = ui.painter();
    let centre = knob_rect.center();
    let radius = size / 2.0 - 3.0;
    let (start, sweep) = (0.75 * PI, 1.5 * PI);
    let arc = |from: f32, to: f32| -> Vec<Pos2> {
        (0..=32)
            .map(|i| centre + Vec2::angled(start + sweep * (from + (to - from) * i as f32 / 32.0)) * radius)
            .collect()
    };
    let value = param.unmodulated_normalized_value();
    let accent = if !enabled {
        DIM
    } else if value < origin {
        NEGATIVE
    } else {
        ACCENT
    };
    painter.add(Path::line(arc(0.0, 1.0), Stroke::new(4.0, GRID)));
    painter.add(Path::line(arc(origin.min(value), origin.max(value)), Stroke::new(4.0, accent)));
    let hovered = response.hovered() || response.dragged();
    painter.circle_filled(centre, radius - 6.0, Color32::from_gray(if hovered { 70 } else { 55 }));
    let angle = start + sweep * value;
    painter.line_segment(
        [centre + Vec2::angled(angle) * (radius - 14.0), centre + Vec2::angled(angle) * (radius - 7.0)],
        Stroke::new(3.0, if enabled { Color32::WHITE } else { DIM }),
    );
    painter.text(
        Pos2::new(area.center().x, knob_rect.bottom() + 5.0),
        Align2::CENTER_TOP,
        label,
        FontId::proportional(12.0),
        if enabled { Color32::from_gray(225) } else { DIM },
    );
    painter.text(
        Pos2::new(area.center().x, knob_rect.bottom() + 21.0),
        Align2::CENTER_TOP,
        param.to_string(),
        FontId::proportional(12.0),
        if enabled { LABEL } else { DIM },
    );
}
