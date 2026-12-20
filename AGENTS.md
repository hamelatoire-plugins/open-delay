# Open Delay

A delay plugin (VST3 and CLAP, plus Audio Units, AUv2 and AUv3, on macOS) in Rust, built with nice-plug and egui: free or tempo-synced times, stereo, ping-pong and dual modes, low cut, high cut, tape wow, flutter and saturation and a bucket-brigade voicing in the feedback loop, time modulation, ducking, width, a dry/wet mix, a bypass with trails and factory presets. `README.md` covers the features, how to build it and the release process. `docs/adr/` records why things are the way they are: read the ADR before changing what it covers. An ADR marked `proposed` isn't built on `main`.

## Commands

```sh
cargo test --lib                              # delay line, filters, tape, note lengths, engine and host tests
cargo xtask bundle delay --release            # target/bundled/OpenDelay.vst3 and .clap
cargo run --release --bin delay-standalone -- --input-device ""
```

Check changes to the editor in a host or the standalone, since the tests only cover the processing. Listen to changes to the loop, the tape or the crossfade on real material too (guitar, vocals, drums, synths): the tests check timing, levels and stability, not how it sounds.

## Where things are

- `src/line.rs`: the delay line with Hermite interpolation (ADR 0003), and the loop's low-cut and high-cut filters.
- `src/sync.rs`: the note lengths and the tempo fallback (ADR 0004).
- `src/tape.rs`: wow and flutter, and the saturation (ADR 0006).
- `src/echo.rs`: the engine: the crossfading taps (ADR 0005), the loop (ADR 0006), the three modes (ADR 0007), ducking, width and mix (ADR 0008), and `echo_taps`, the echoes the editor draws.
- `src/analogue.rs`: the bucket brigade (ADR 0022).
- `src/host_tests.rs`: block-size, latency and saved-id checks (ADR 0019).
- `src/update_check.rs`: the opt-in update notice (ADR 0018). `src/accessibility.rs`: keyboard steps and contrast checks (ADR 0021).
- `au/`: the AUv2 and AUv3 (ADRs 0012 and 0020).
- `src/presets.rs`: the factory presets (ADR 0014). A new parameter goes back to its default in every preset that doesn't name it; Mix, Output, Trails and Bypass are never set by a preset.
- `src/user_presets.rs`: user presets as JSON files in the Documents folder (ADR 0016). It's copied unchanged from Open Lo-fi into every plugin, so a fix goes into each copy, not only this one. Don't change it here alone.
- `installer/linux/build.sh`: the Linux packages (.deb, .rpm and Arch, system-wide, ADR 0017).
- `src/lib.rs`: parameters, the host tempo and what the editor reads. `src/editor.rs`: the window, with its simple and advanced views (ADR 0013). A new control goes in one view or the other; an advanced-only one also goes in `DelayParams::hidden_changes`.

## Rules the code depends on

- **Real-time safe `process`:** allocate nothing in `process` and never lock on the audio thread. The delay lines are allocated in `activate`. `assert_process_allocs` fails debug builds that allocate in `process`, and `processing_never_allocates` makes the same check in the tests; keep it passing.
- **Mix 0 is bit-transparent and there's no latency:** the dry path is never delayed or filtered (`mix_zero_is_bit_transparent`, `the_dry_signal_is_not_delayed`, ADR 0004).
- **The display matches the sound:** `echo_taps` and the engine must agree (`impulse_responses_match_the_drawn_taps`). Change both together.
- **No NaNs or denormals out:** non-finite input is treated as silence, states and the loop are flushed, feedback is capped at 95% and the saturation never adds gain (`no_nans_or_denormals_at_extreme_settings`, `stable_at_max_feedback`).
- **Saved identities are permanent:** hosts save the parameter `#[id]`s, the enum variant `#[id]`s (modes in `src/lib.rs`, note lengths in `src/sync.rs`), the `advanced_view` persist key (ADR 0013), the `user-preset` persist key (ADR 0016), the user preset file's `format` and `plugin` fields (ADR 0016), `CLAP_ID`, `VST3_CLASS_ID`, the AUs' manufacturer and subtype codes and bundle identifiers in `au/CMakeLists.txt` (ADRs 0012 and 0020), the installer's `AppId` (ADR 0011) and the macOS package identifiers (ADR 0015). Renaming one breaks every saved session or install, so add new ones beside the old ones.
- **GPL-3.0-or-later:** the project's licence (ADR 0002). A new dependency needs a GPL-compatible licence.

## Pull requests

- `main` only accepts pull requests, and a ruleset requires the checks `Build windows`, `Build linux` and `Build macos-universal` by name. Renaming the build job in `.github/workflows/build.yml` means updating the ruleset. Auto-merge is on, so a pull request can be set to merge once those checks pass.
- A merged pull request publishes a release only when it has a `release:patch`, `release:minor` or `release:major` label (ADR 0010). Leave the label to the user unless they name one.
- Commit with the GitHub noreply address. The repository is public, so personal email addresses, local paths and credentials stay out of commits.
- Stage files by exact path.
- Show visible changes with screenshots in the pull request description. For changes with nothing visible, say so instead.
- After a release, `/update-website` brings `site/` up to date with it.
