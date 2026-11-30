---
status: accepted (built)
---

# Low cut, high cut and tape sit in the feedback loop

A delay's character is what happens to each repeat. Each line's echo goes, in this order, through:

1. **Low cut:** a 12 dB/octave Butterworth high-pass, 20 Hz (off) to 2 kHz.
2. **High cut:** a 12 dB/octave Butterworth low-pass, 1 kHz to 20 kHz (off).
3. **Tape saturation** (Drive): `tanh(g·x)/g` with g up to 4 (+12 dB). Quiet repeats pass at unity and loud ones are rounded off. It never adds gain, so the loop stays stable however hard it's driven. At 0 it's bypassed.

That result is both what's heard and what's fed back, so the first echo is already filtered and each repeat goes through the filters and the tape once more: the tail gets thinner, darker and softer as it fades, like a tape or analogue delay. Filtering only the feedback would leave the first echo full-range and change the colour only from the second on, which is less useful for keeping echoes out of the way of the dry sound.

**Wow and flutter** wobble the read point: a slow wow (0.55 Hz) with a slower drift under it (0.13 Hz) so the wobble doesn't repeat bar after bar, and a fast flutter (6.3 Hz), all moving the delay up from its time, never below it. At 100% the pitch moves by up to about 20 cents. Both channels share one wobble, like the tracks of one tape, so the stereo image doesn't drift. Because the wobble is in the read point, each repeat is wobbled again, so the tail detunes more as it fades.

Feedback goes up to 95%. With the filters off and no drive, 95% falls by about 0.45 dB a repeat: a long tail that still dies away.

## Considered Options

- **Self-oscillation above 100%:** fun, but the output then grows until the saturation holds it, which needs a limiter at the output to be safe in a mix. Left out.
- **A tape mode switch:** two knobs that are off at 0 do the same, with a choice of how much.

## Consequences

- Every filter state and the loop are flushed, so nothing decays into denormals (`no_nans_or_denormals_at_extreme_settings`, `stable_at_max_feedback`, `filters_in_the_loop_darken_each_repeat`).
- The editor draws each echo's level from the feedback alone; the filters and drive aren't drawn.
