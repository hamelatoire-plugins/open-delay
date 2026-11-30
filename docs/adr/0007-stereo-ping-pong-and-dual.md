---
status: accepted (built)
---

# Three routings: stereo, ping-pong and dual

The two delay lines can be wired three ways (`Mode` in `src/echo.rs`):

- **Stereo:** each side echoes itself at the same time. The input's stereo image is kept.
- **Ping-pong:** the input is summed to mono and goes into the left line, and each line feeds the other, so the echoes bounce left, right, left at the time. Summing first means every source bounces the same way, starting on the left, wherever it's panned.
- **Dual:** each side echoes itself at its own time (its own note when synced), for polyrhythmic or wide, unequal echoes.

All three share the loop's filters and tape ([ADR 0006](0006-filters-and-tape-in-the-loop.md)) and the ducking, width and mix ([ADR 0008](0008-ducking-and-the-mix.md)). In mono every mode echoes like Stereo, at the left time.

## Considered Options

- **A cross-feedback amount (a blend from stereo to ping-pong):** more flexible but harder to read; the three modes cover what it's mostly used for.
- **A ping-pong that keeps the stereo input:** a stereo source then bounces as two mirrored patterns, which sounds like a muddle more often than a bounce.

## Consequences

- The editor draws the left's echoes above the line and the right's below, from the same `echo_taps` function the tests check against the engine's real impulse response (`impulse_responses_match_the_drawn_taps`).
- The modes' `#[id]`s (`stereo`, `ping_pong`, `dual`) are saved by hosts, so never rename them.
