//! The factory presets (ADR 0014).
//!
//! A preset is a list of parameter values by ID, in plain units (switches 0 or 1, choices by
//! their index). Any parameter a preset leaves out goes back to its default, so applying a
//! preset always lands on the same sound. The editor applies them through the host like any
//! other knob move, so they're undoable and automatable, and it shows a preset's name for as
//! long as every parameter still matches it.

use crate::sync::Division;
use crate::ModeParam;
use nice_plug::context::gui::GuiContext;
use nice_plug::prelude::*;

pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    pub values: &'static [(&'static str, f32)],
}

/// A mode as a preset value: its index.
const fn mode(m: ModeParam) -> f32 {
    m as i32 as f32
}

/// A note length as a preset value: its index.
const fn note(d: Division) -> f32 {
    d as i32 as f32
}

const OFF: f32 = 0.0;
const ON: f32 = 1.0;

pub const PRESETS: [Preset; 7] = [
    Preset {
        name: "Slapback",
        description: "One quick, slightly driven repeat right behind the note, for vocals and guitar",
        values: &[
            ("mode", mode(ModeParam::Stereo)), ("sync", OFF), ("time", 110.0),
            ("feedback", 0.12), ("low_cut", 150.0), ("high_cut", 5_000.0),
            ("drive", 0.25),
        ],
    },
    Preset {
        name: "Dotted Eighth",
        description: "Dotted eighth repeats that fill the gaps between straight notes, ducked while you play",
        values: &[
            ("mode", mode(ModeParam::Stereo)), ("sync", ON), ("division", note(Division::EighthDotted)),
            ("feedback", 0.45), ("low_cut", 200.0), ("high_cut", 7_000.0),
            ("duck", 0.4),
        ],
    },
    Preset {
        name: "Ping-Pong",
        description: "Quarter-note echoes that bounce left, right, left across a wide stereo field",
        values: &[
            ("mode", mode(ModeParam::PingPong)), ("sync", ON), ("division", note(Division::Quarter)),
            ("feedback", 0.5), ("low_cut", 150.0), ("high_cut", 8_000.0),
            ("width", 1.2),
        ],
    },
    Preset {
        name: "Tape Echo",
        description: "Warm, wobbly quarter-note repeats that darken and saturate a little more each pass",
        values: &[
            ("mode", mode(ModeParam::Stereo)), ("sync", ON), ("division", note(Division::Quarter)),
            ("feedback", 0.55), ("low_cut", 100.0), ("high_cut", 3_500.0),
            ("wobble", 0.35), ("drive", 0.5),
        ],
    },
    Preset {
        name: "Dub Feedback",
        description: "Dotted quarter echoes on the edge of running away: thin, dark and driven",
        values: &[
            ("mode", mode(ModeParam::Stereo)), ("sync", ON), ("division", note(Division::QuarterDotted)),
            ("feedback", 0.82), ("low_cut", 300.0), ("high_cut", 2_500.0),
            ("wobble", 0.2), ("drive", 0.6), ("width", 1.3),
        ],
    },
    Preset {
        name: "Ambient Wash",
        description: "Long, overlapping echoes at different lengths on each side, kept out of the way while you play",
        values: &[
            ("mode", mode(ModeParam::Dual)), ("sync", ON),
            ("division", note(Division::QuarterDotted)), ("division_r", note(Division::Half)),
            ("feedback", 0.75), ("low_cut", 250.0), ("high_cut", 4_500.0),
            ("wobble", 0.25), ("duck", 0.5), ("width", 1.5),
        ],
    },
    Preset {
        name: "Short Doubler",
        description: "A single short echo at a different time on each side, with a little wobble, to thicken and widen",
        values: &[
            ("mode", mode(ModeParam::Dual)), ("sync", OFF), ("time", 18.0), ("time_r", 27.0),
            ("feedback", 0.0), ("low_cut", 150.0), ("high_cut", 20_000.0),
            ("wobble", 0.2), ("width", 1.6),
        ],
    },
];

/// The parameters a preset doesn't set itself: the global ones, which stay where the user
/// put them, since a delay on an insert and one on a send need very different mixes, and the
/// host's bypass with its trails choice (ADR 0023), which are about the session, not the sound.
pub const KEPT: [&str; 4] = ["mix", "output", "trails", "bypass"];

impl Preset {
    /// The normalized value this preset gives the parameter, or `None` for one it keeps.
    ///
    /// # Safety
    ///
    /// `param` must point into parameters that are still alive.
    pub unsafe fn target(&self, id: &str, param: ParamPtr) -> Option<f32> {
        if KEPT.contains(&id) {
            return None;
        }
        unsafe {
            Some(match self.values.iter().find(|(i, _)| *i == id) {
                Some(&(_, plain)) => param.preview_normalized(plain),
                None => param.default_normalized_value(),
            })
        }
    }

    /// Whether every parameter matches this preset.
    pub fn matches(&self, params: &dyn Params) -> bool {
        params.param_map().into_iter().all(|(id, ptr, _)| unsafe {
            self.target(&id, ptr).is_none_or(|t| (ptr.unmodulated_normalized_value() - t).abs() < 1e-4)
        })
    }

    /// Sets every parameter through the host, as one gesture per parameter.
    pub fn apply(&self, params: &dyn Params, gui: &GuiContext) {
        for (id, ptr, _) in params.param_map() {
            unsafe {
                if let Some(t) = self.target(&id, ptr) {
                    gui.raw_begin_set_parameter(ptr);
                    gui.raw_set_parameter_normalized(ptr, t);
                    gui.raw_end_set_parameter(ptr);
                }
            }
        }
    }
}

/// The preset the parameters match, if any.
pub fn current(params: &dyn Params) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.matches(params))
}
