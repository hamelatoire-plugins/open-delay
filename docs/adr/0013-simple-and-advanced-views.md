---
status: accepted (built)
---

# Simple and advanced views

The window has two views, picked with SIMPLE and ADVANCED at the top, beside the mode buttons:

- **Simple** (the default) shows the mode, the TIME section (Time, the right side's time in Dual, MS or SYNC), the FEEDBACK section (Feedback, Low cut, High cut) and Mix and Output. The sections share the width the hidden ones gave up.
- **Advanced** adds the TAPE section (Wow, Drive) and Duck and Width in the OUTPUT section, and since ADRs 0022 and 0023 the BBD switch, the MOD section, the duck's Release and Trails.

The split follows what most uses of a delay touch: how long, how many repeats, how dark, how loud. The low and high cuts stay in the simple view because they're on by default and are the delay's tone control. Tape, ducking and width are character and placement on top of that, and all four do nothing at their defaults.

The view only changes what's drawn. Every parameter stays the same in both views: hidden ones keep their values, keep shaping the sound, and stay automatable. Switching views never changes the audio.

When a control the simple view hides is away from its default, the simple view says so in orange at the top of the echoes display, where the advanced view lists the tape and ducking that are active ("Also set in Advanced: Wow & flutter, Duck"). Clicking that line opens the advanced view. `DelayParams::hidden_changes` decides what counts.

The view is saved with the session in a `#[persist = "advanced_view"]` field, not a parameter, so hosts don't list it among the automatable parameters. The same design as Open Compressor's simple and advanced views, so the family works alike.

## Considered Options

- **Mode in the advanced view only:** ping-pong is one of the first things people reach for on a delay, and the mode buttons sit in the top bar, not in a section of knobs.
- **Only High cut in the simple view, as a single tone knob:** Low cut is on by default at 120 Hz, so hiding it would flag nothing yet hide a filter that's shaping every repeat.
- **Hide the advanced controls behind a collapsible panel that grows the window:** hosts handle a plugin resizing itself unevenly, and the window size is the user's choice.
- **Reset the hidden controls when switching to simple:** switching views would change the sound, and switching back would lose settings.
- **A parameter for the view:** it would show up in the host's automation list, and automating a view makes no sense.
- **Open sessions saved before this change in the advanced view:** sessions don't record which view they were made in, so they can't be told apart from new instances. The hidden-settings note covers them instead: a session that uses tape, ducking or width opens in the simple view with those named.

## Consequences

- `advanced_view` is a saved identity like the parameter IDs: renaming it resets every saved session to the simple view.
- A new control has to be put in one view or the other. If it goes in the advanced view only, add it to `hidden_changes`.
- `simple_view_flags_hidden_controls_that_shape_the_sound` and `the_view_is_saved_with_the_session` cover the note and the saving. How the views look still needs checking in a host or the standalone.
