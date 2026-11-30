---
status: accepted (built)
---

# Delay lines are read with 4-point Hermite interpolation

Most reads land on a whole sample: a time in whole ms at 44.1 or 48 kHz, or a synced note at most tempos, is close to one. But wow and flutter ([ADR 0006](0006-filters-and-tape-in-the-loop.md)) move the read point continuously, and a synced time at an odd tempo falls between samples. Rounding to the nearest sample makes a moving delay step and crackle (zipper noise), and linear interpolation dulls the highs by an amount that changes as the delay moves, which builds up over many repeats. `src/line.rs` reads with 4-point, 3rd-order Hermite (Catmull-Rom) interpolation, as Open Chorus does: smooth, flat enough across the audio band, cheap and stateless, so the crossfade ([ADR 0005](0005-time-changes-crossfade.md)) can read one line at two delays at once. It returns the stored sample exactly at a whole delay, so a delay without wow is an exact copy and repeats don't dull from interpolation.

## Considered Options

- **Linear interpolation:** cheapest, but each repeat goes through it again, so its high-frequency loss compounds over the feedback tail.
- **First-order allpass interpolation:** flat magnitude, but recursive: reading at two delays during a crossfade needs two states, and a delay that jumps leaves a transient in it.
- **Windowed-sinc or oversampling:** cleanest, but much more expensive for something the ear can't tell apart at these modulation depths.

## Consequences

- The line is read one sample nearer than the delay, before the new sample goes in, so a delay of D samples is exactly D and the feedback adds no extra sample to each repeat. Hermite needs one sample newer than the one it starts from, so the shortest delay is 2 samples; the shortest time is 1 ms anyway.
- The buffer is a power of two, sized in `Echo::new` for the longest time plus the most wow can add (about 4 s, 2 MB per channel at 96 kHz), so nothing allocates while processing.
