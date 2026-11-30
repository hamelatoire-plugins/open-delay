---
status: accepted (built)
---

# Ducking against the input, width, and a mix that keeps the dry at full level

**Ducking** pushes the echoes down while the input plays and lets them back up in the gaps, so a long delay doesn't blur a busy part. An envelope follower on the input's peak (10 ms attack, 250 ms release) sets the echoes' gain to `1 - duck × min(1, level / 0.25)`: at -12 dBFS or louder the echoes are pushed down by the full Duck amount, and quieter input ducks them proportionally less. Only what's heard is ducked; the delay lines keep running underneath, so the echoes come back where they would have been rather than starting over. One amount knob covers the usual use; threshold and release knobs were left out to keep the panel small.

**Width** sets the echoes' stereo width with mid/side: 0% is mono, 100% as is, 200% twice as wide. The dry signal isn't touched.

**Mix** keeps the dry at full level up to 50% while the echoes fade in, then fades the dry out towards 100% (`mix_gains`). At 50% both are at full level, which is where an insert delay usually sits, and 100% is wet only, for a send. A linear crossfade would make the dry quieter as soon as any echo is added.

## Consequences

- At 0% mix the dry passes untouched, bit for bit, and there's never latency ([ADR 0004](0004-synced-times-follow-the-host-tempo.md)).
- Between 25% and 75% the output can be louder than the input by up to the echoes' level. The Output knob (-24 to +12 dB) trims it.
