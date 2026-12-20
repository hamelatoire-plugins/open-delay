---
status: accepted (built)
---

# Block-size independence, latency only from `activate`, and validators in CI

Ported from Open Bass Pedalboard (its ADRs 0069 and 0078).

- **Output doesn't depend on the host's block size.** `src/host_tests.rs` drives the engine as `process` does, at blocks of 1 to 4096 frames, in every mode, with every part on, mono, and across a bypass and its trail, and requires bit-identical output. The pedalboard had a block-size fault from applying a board change at the end of a chunk; the delay has no such step (the trail and the bypass fade count samples), so no engine fix was needed.
- **Latency is reported only from `activate()`.** CLAP 1.2 allows `clap_host_latency::changed()` only there. The plugin has no latency and no parameter can change it; a test holds `set_latency_samples` to `activate`.
- **Validators.** A `validate` job runs `clap-validator` 0.4.1 on the CLAP (Windows and Linux) and `pluginval` v1.0.4 at strictness 5 on the VST3 (Windows). It is `continue-on-error` and not in the ruleset, so it reports without blocking.

## Consequences

- The three required jobs keep their names.
- Hosts still need trying by hand (Logic, Reaper, Bitwig, Live): the tests don't load a host.
