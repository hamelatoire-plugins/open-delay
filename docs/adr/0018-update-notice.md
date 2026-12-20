---
status: accepted (built)
---

# An opt-in update notice

Nothing told a user that a newer release existed. The design is Open Bass Pedalboard's (its ADR 0051), with the same reasoning, pointed at this repository.

- **Off by default.** The **Updates** button at the right of the header holds a **Check for updates** checkbox and a line saying what is sent: the IP address and the plugin's version (the User-Agent is `OpenDelay/<version>`). No identifiers and no telemetry.
- **At most once a day**, on a background thread started when the editor opens. Never in `activate` or `process`. Every error is silent.
- It reads `releases/latest/download/latest.json`, which `build.yml` now attaches to each release, and falls back to the GitHub releases API only when that file is missing.
- A newer release lights the button (**Update**), with **Open release page**, **Skip this version** and **Dismiss**. A URL outside this repository is refused. Nothing is downloaded or installed.
- The choices are kept in `update.json` in the per-user data folder, not in the session.

The HTTP crate is `ureq` 3 (MIT OR Apache-2.0, GPL-compatible).

## Consequences

- The binary grows by the HTTP and TLS code.
- The `latest.json` redirect can only be confirmed against the first release that carries it.
- In a sandboxed host that blocks the network, no notice appears.
- To make room, the host tempo moved from the header to the top of the echoes display, beside the delay time.
