---
status: accepted (built)
---

# Synced times follow the host's tempo, block by block, and the dry path is never delayed

A delay is most often set to a note length: an eighth, a dotted eighth, a quarter triplet. With Sync on, each side's time is a note from 1 bar down to 1/32 (straight, dotted or triplet) measured at the host's tempo, read at the start of every block (`DelayParams::times_ms`). Without a tempo from the host (the standalone, some hosts while stopped) it's measured at 120 BPM, and the editor says so. A synced time longer than the line's 4 s (a bar below 60 BPM) is held at 4 s.

Free times go from 1 ms to 4 s on a skewed knob, and can be typed as `375 ms` or `1.2 s`.

Unlike a chorus's LFO, a delay doesn't need to lock to the song position: an echo is a fixed time after what made it, wherever the playhead is. Only the tempo matters.

The dry signal goes straight to the mix, untouched, and the echoes come only from the delay lines, so the plugin adds no latency and reports none. At mix 0 the output is the input bit for bit.

## Considered Options

- **Following tempo changes sample by sample:** hosts only give the tempo per block, and a tempo ramp changes the time in steps small enough for the crossfade ([ADR 0005](0005-time-changes-crossfade.md)) to handle block by block.
- **Longer lines for multi-bar delays at slow tempos:** delays longer than 4 s are rare, and the memory grows with them; a synced bar at 60 BPM fits.

## Consequences

- A tempo change re-times the echoes through a crossfade, not instantly.
- The note lengths' `#[id]`s (`src/sync.rs`) are saved by hosts, so never rename them.
