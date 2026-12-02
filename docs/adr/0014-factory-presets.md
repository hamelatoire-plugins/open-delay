---
status: accepted (built)
---

# Factory presets

A PRESET menu in the top bar, in both the simple and the advanced view, offers seven starting points: Slapback, Dotted Eighth, Ping-Pong, Tape Echo, Dub Feedback, Ambient Wash and Short Doubler. They live in `src/presets.rs` as lists of parameter values by ID, in plain units (switches 0 or 1, the mode and note lengths by their index).

- **A preset sets every parameter but the kept ones.** A parameter a preset leaves out goes back to its default, so a preset always lands on the same sound whatever was set before. Mix and Output are kept (`KEPT`): the same delay sits on an insert at 25% or on a send at 100%, and a preset that moved the mix would undo that every time.
- **Presets go through the host.** Picking one sets each parameter with a begin, set and end gesture, like a knob move, so the host records it, can undo it and can automate it.
- **The menu shows "Custom" once a knob moves.** It shows a preset's name for as long as every non-kept parameter still matches it (within 1e-4 normalized), and "Custom" otherwise. Nothing records which preset was picked, so a session reopens showing the preset its values match.
- **Synced times where the preset is about rhythm.** Dotted Eighth, Ping-Pong, Tape Echo, Dub Feedback and Ambient Wash use note lengths, so they follow the song's tempo (ADR 0004). Slapback and Short Doubler use ms, since they're about a fixed short gap, not the beat.
- Presets use generic names, never hardware or brand names.

The same design as Open Lo-fi's presets, so the family works alike.

## Considered Options

- **Presets that also set Mix:** it would make each preset sound complete on an insert, but break every send, where the mix must stay at 100%.
- **Leaving out parameters a preset doesn't care about, keeping their current values:** the same preset would sound different depending on what came before, and the menu couldn't tell whether a preset is still in place.
- **Setting the parameters directly, around the host:** the host wouldn't see the change, so it couldn't undo or automate it, and would save stale values.
- **User presets saved to disk:** hosts already save and recall plugin states. They came later as [ADR 0016](0016-user-presets.md).

## Consequences

- A new parameter needs a thought for each preset: by default every preset sets it to its default.
- `presets_name_real_parameters_in_range` checks that every value names a real parameter, survives the round trip through its range and that names are unique; `an_applied_preset_is_recognised_until_a_knob_moves` checks the menu's matching; `nan_free_through_every_preset` runs audio through each one.
