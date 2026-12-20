---
status: accepted (built)
---

# A bucket-brigade voicing, time modulation and the ducking's release

From Open Bass Pedalboard's delay research (its ADR 0042), taken as general-purpose controls with its bass voicing left out. Each new control is off, or at the old fixed value, by default, so saved sessions sound the same.

- **BBD** (`bbd`, off): each line is wrapped in a brigade (`src/analogue.rs`): an anti-alias low-pass, a sample-and-hold at the clock `4096 / delay`, and a reconstruction low-pass. The band limit is 0.45 of the clock, at most 6.5 kHz, so long delays are darker. This plugin's line runs to four seconds, far past what such a chip does, so the band limit is also held at 800 Hz or above. The compander's noise and clock feedthrough aren't modelled.
- **Modulation** (`mod_depth` 0 to 2 ms, off; `mod_rate` 0.1 to 5 Hz): a sine on the read point, peaking at about `1731 × depth(s) × 2π × rate` cents. It only lengthens the delay, from the set time to twice the depth past it, like the wow, so the read never runs ahead of the line.
- **Duck release** (`duck_release`, 50 ms to 2 s, 250 ms): the ducker's release, which was fixed.

The editor's advanced view has a BBD switch in the FEEDBACK section, a MOD section and a RELEASE knob. The drawn echoes are unchanged, since they show the level from the feedback alone (ADR 0006); the BBD's filters and hold add under a millisecond.

## Already here

The same research recommended a low cut in the loop, tape sync, ducking and a wobble control, which the plugin has (ADRs 0004, 0006, 0008). The pedalboard's tape wow, flutter and loop saturation helpers (its ADR 0025) were themselves written after this plugin's `tape.rs`, so nothing was taken. Its anti-aliased clippers are for drive pedals.
