---
status: accepted (built)
---

# A macOS AUv3, wrapped by clap-wrapper like the AUv2

Some hosts load only AUv3 extensions, which run out of process in a sandbox. Following Open Bass Pedalboard (its ADR 0073), the AUv3 is the same universal CLAP wrapped a second time, with no Rust changes.

- `au/CMakeLists.txt` adds the appex and a host app that carries it, only with the Xcode generator. `au/build-auv3.sh` builds `target/bundled/OpenDelay AUv3.app`; it needs Xcode, and targets macOS 12 or later.
- `au/clap-wrapper-main-thread.patch` makes clap-wrapper's thread check answer for AppKit's main thread only; without it nice-plug touches its window from the wrong thread and the extension aborts. Drop it once clap-wrapper or nice-plug handles this.
- `au/auv3.entitlements` allows the sandbox and network access (the update check).
- CI builds it on macOS, registers it and runs `auval -v aufx Dly3 Hmlt`.
- The macOS installer has an Audio Unit v3 choice that installs the app to `/Applications`; the user opens it once to register the extension.

## Identity

An effect (`aufx`) from manufacturer `Hmlt` with subtype **`Dly3`**, not the AUv2's `Dlay`: with the same codes the system would choose between them for every saved project. Bundle identifiers `com.hamelatoire.delay-auv3` (app) and `com.hamelatoire.delay-auv3.extension` (appex); installer package `com.hamelatoire.open-delay.auv3`. Hosts and macOS save these, so they never change.

## Consequences

- The sandbox gives the AUv3 its own container, so its user presets and update setting are separate from the other formats', and presets can't be shared through the usual folder. Fixing that needs a change to `user_presets.rs` in every plugin.
- Builds are ad-hoc signed, like the other formats.
- A clap-wrapper bump now affects two wrappers and has to carry the patch.
