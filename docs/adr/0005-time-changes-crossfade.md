---
status: accepted (built)
---

# Time changes crossfade between the old and new taps

When the delay time changes (a knob, automation, a new synced note, a tempo change), reading at the new time straight away jumps to a different point in the buffer and clicks. There are two ways round it:

- **Pitch-glide:** slide the read point from the old delay to the new one. The echoes already in the line speed up or slow down on the way, so they bend in pitch: the sound of a tape delay's time knob being turned. It's expressive, but a jump of a beat (say from a quarter to a dotted eighth) means sliding hundreds of ms, which either takes long and smears the rhythm or is quick and sweeps the echoes through a big pitch swoop, on every automation move and tempo change.
- **Crossfade:** keep reading at the old time while fading in a second read at the new one, then drop the old. The echoes keep their pitch, and the new time is right after one short fade.

Open Delay crossfades (`CrossfadeTap` in `src/echo.rs`): a 60 ms raised-cosine fade, whose two gains add up to 1 and whose ends are flat, so there's no step at either end. A change that arrives during a fade waits for it to finish, and the next block starts the next fade from wherever it ended; turning a knob steadily is a chain of short fades, each landing on a real time. This suits a delay that's mostly synced to the tempo, where a change should land on the new note cleanly. The pitch bend of tape is still there as wow and flutter ([ADR 0006](0006-filters-and-tape-in-the-loop.md)), which is what most players want from it.

## Consequences

- No zipper noise or pitch bend on time changes (`time_changes_crossfade_without_clicks`, `a_crossfade_ends_on_the_new_time`).
- Midway through a fade both echoes are heard at reduced level. Over 60 ms this reads as a quick blend; a slower fade would turn it into a flam.
- A pitch-glide option can be added beside it later (a new parameter with crossfade as its default) without changing how saved sessions sound.
