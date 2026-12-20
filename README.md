# Open Delay

A delay in VST3 and CLAP formats (plus Audio Units, AUv2 and AUv3, on macOS), written in Rust with
[nice-plug](https://codeberg.org/RustAudio/nice-plug) and egui: echoes in ms or locked to your
song's tempo, in stereo, ping-pong or with separate left and right times, with filters and tape
character in the feedback loop, ducking, and a display that draws every echo.

<img src="docs/screenshots/plugin.png" alt="Open Delay's simple view in Ping-pong mode synced to a dotted eighth: the echoes drawn as bars alternating above (left) and below (right) a centre line, fading with each repeat; input, output and duck meters with a dry/wet bar; and the time, feedback, low cut, high cut, mix and output knobs" width="760">

- **Simple and advanced views.** The simple view shows the mode, the time, feedback, low and
  high cut, mix and output. The advanced view adds the tape (wow and drive), the BBD switch, modulation,
  duck and release, width and trails.
  Hidden controls keep working, and the simple view names any that are changed, so nothing
  shapes the sound out of sight; click the note to show them. The view is saved with the
  session.

<img src="docs/screenshots/advanced.png" alt="Open Delay's advanced view: the same echoes, with a BBD switch beside feedback, the tape section (wow, drive), the modulation section (depth, rate), duck, release, width and a trails switch added to the row of knobs" width="760">

<img src="docs/screenshots/simple-with-hidden-settings.png" alt="Open Delay's simple view with wow, drive and duck set: an orange note at the top of the echoes display reads Also set in Advanced: Wow & flutter, Tape drive, Duck" width="760">

- **Factory presets** in the top bar: Slapback, Dotted Eighth, Ping-Pong, Tape Echo, Dub
  Feedback, Ambient Wash and Short Doubler. A preset sets everything but Mix, Output, Trails and Bypass, goes
  through the host so it can be undone, and the menu shows "Custom" once you move a knob.
- **User presets** in the same PRESET menu: save the current settings under a name, load them
  later and delete them. Each one is a JSON file in `Documents\Hamelatoire\Open Delay\Presets`
  (on macOS, `~/Library/Audio/Presets/Hamelatoire/Open Delay/Presets`), so you can copy or share
  it. Loading leaves Mix and Output where they are, and the Folder button opens the folder. See
  [ADR 0016](docs/adr/0016-user-presets.md).
- **Time** from 1 ms to 4 s, or **synced** to the host's tempo from 1 bar to 1/32 (straight,
  dotted or triplet).
- **Three modes**: **Stereo** (each side echoes itself), **Ping-pong** (echoes bounce left,
  right, left) and **Dual** (separate left and right times or notes).
- **Feedback** up to 95%, through a **low cut** and a **high cut** in the loop, so each repeat
  gets thinner and darker than the last.
- **Tape**: **Wow** (wow and flutter that bend the echoes' pitch, more with each repeat) and
  **Drive** (soft saturation in the loop that rounds off loud repeats). Both are off at 0.
- **BBD**: voices the loop as a bucket-brigade chip, so long delays get darker.
- **Modulation**: a depth and a rate that bend the echoes' pitch like a chorus.
- **Duck**: pushes the echoes down while you play and lets them back up in the gaps, as fast as
  **Release** says.
- **Trails**: when your host bypasses the plugin, the echoes ring out, then the plugin passes
  the input bit for bit.
- **Updates**: an opt-in, once-a-day check for a newer release. It's off until you turn it on,
  sends only your IP address and the plugin's version, and downloads nothing.
- **Keyboard**: Tab to a knob, then use the arrow keys, Page Up and Down, with Shift for fine
  steps.
- **Width** of the echoes from mono to twice as wide, **Mix** (the dry stays at full level up
  to 50%, the echoes are at full level from 50%; at 0% the dry signal comes through bit for
  bit) and **Output** gain.
- Changing the time **crossfades** to the new one in 60 ms: no zipper noise, no pitch swoop.
- The **echoes of one hit** drawn as they'll sound, left above and right below, with how far
  ducking pushes them down, plus **input, output and ducking meters**.
- Mono or stereo, with no latency. Drag the corner to resize the window. Drag a knob up or down
  to turn it, hold Shift for fine steps, and double-click to reset it. Values can be typed in
  the host, such as `375 ms` or `1.2 s`.

## How it works

Each channel has its own delay line, read with 4-point Hermite interpolation. Each echo goes
through the low cut, the high cut and the tape saturation, and that result is both what you
hear and what's fed back: in Stereo and Dual each line feeds itself, in Ping-pong the mono input
goes into the left line and each line feeds the other. Wow and flutter move the read point.
When the time changes, a second read fades in at the new time while the old fades out. The
echoes are then ducked by an envelope follower on the input, widened or narrowed, and mixed
with the untouched dry signal. [`src/line.rs`](src/line.rs), [`src/tape.rs`](src/tape.rs) and
[`src/sync.rs`](src/sync.rs) are the building blocks, each with its own tests;
[`src/echo.rs`](src/echo.rs) wires them together. Nothing is allocated on the audio thread.

Decisions behind the design, and the alternatives that were turned down, are recorded in
[`docs/adr/`](docs/adr). Check there before changing how something works. An ADR marked
`proposed` isn't built on `main` yet.

## Building

```sh
cargo xtask bundle delay --release
```

This writes `target/bundled/OpenDelay.vst3` and `OpenDelay.clap`. On Windows, copy them to
`C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP`, or use the
installer below.

Every push to `main` and every pull request is built for Windows, Linux and macOS (universal:
Apple Silicon and Intel) by `.github/workflows/build.yml`. The bundles are attached to each run
as artifacts. A pull request that only changes the website or documentation (`site/`, `docs/`,
`.claude/`, `.github/workflows/pages.yml` or any `.md` file) skips the build steps, so its
required checks pass at once.

The macOS build also has `OpenDelay AUv3.app`, the AUv3 (build it with `./au/build-auv3.sh`,
which needs Xcode; open the app once so macOS lists the extension), and `OpenDelay.component`, an Audio Unit for Logic, GarageBand and other
hosts that only load Audio Units. It's the CLAP wrapped with
[clap-wrapper](https://github.com/free-audio/clap-wrapper), with the CLAP inside it, so it works
on its own. To build it on a Mac, run `./au/build.sh` after
`cargo xtask bundle-universal delay --release`. CI checks it with Apple's `auval`.

The macOS builds aren't signed, so macOS blocks them at first. After copying them to
`~/Library/Audio/Plug-Ins/VST3`, `~/Library/Audio/Plug-Ins/CLAP` and
`~/Library/Audio/Plug-Ins/Components`, clear the quarantine flag with
`xattr -dr com.apple.quarantine` on each bundle.

There's also a standalone app:

```sh
cargo run --release --bin delay-standalone -- --input-device ""
```

An empty `--input-device` lists the available inputs. Pass one of the names to process it. If
WASAPI complains about the buffer size, pass `--sample-rate` and `--period-size` to match the
interface, such as `--sample-rate 44100 --period-size 1024`. The standalone has no transport,
so synced times are measured at 120 BPM.

### Installing on Windows with the wizard

Download `open-delay-<version>-windows-setup.exe` from the
[latest release](https://github.com/hamelatoire-plugins/open-delay/releases/latest) and run
it. It asks for administrator rights, then has a checkbox for each format: VST3 goes to
`C:\Program Files\Common Files\VST3` and CLAP to `C:\Program Files\Common Files\CLAP`. Run it
again to update. The installer isn't signed, so SmartScreen may warn about it. Choose
"More info", then "Run anyway".

To build the installer yourself, install [Inno Setup](https://jrsoftware.org/isinfo.php) 6,
bundle the plugin, then run `installer/windows/build.ps1`:

```powershell
cargo xtask bundle delay --release
./installer/windows/build.ps1
```

It writes the installer to `target/installer/`.

### Installing on macOS with the installer

Download `open-delay-<version>-macos.pkg` from the
[latest release](https://github.com/hamelatoire-plugins/open-delay/releases/latest) and open it.
Choose **Customize** to untick formats. The plugin (universal: Apple Silicon and Intel) goes to
`/Library/Audio/Plug-Ins/VST3`, `.../CLAP` and `.../Components` (the Audio Unit), and the
AUv3 app to `/Applications`,
so the installer asks for an administrator password. Open a newer one to update.

The package isn't signed or notarized yet, so macOS refuses to open it at first:

- **macOS 15 Sequoia and later:** click **Done**, open **System Settings → Privacy & Security**,
  scroll down to the message about the package and click **Open Anyway**, then confirm with your
  password.
- **macOS 14 and earlier:** Control-click (or right-click) the package in Finder, choose
  **Open**, then **Open** again in the dialog.

Plugins installed by the package aren't quarantined, so they load without the `xattr` step the
zip needs. If you copied the plugin to `~/Library/Audio/Plug-Ins` before, delete that copy so
your host doesn't list it twice. macOS has no uninstaller for packages: to remove the plugin,
delete its bundles from the folders above, then forget its receipts:

```sh
pkgutil --pkgs | grep com.hamelatoire.open-delay
sudo pkgutil --forget com.hamelatoire.open-delay.vst3   # and .clap, .au, .auv3
```

To build the package yourself on a Mac, bundle the plugin and the Audio Unit as above, then run
`./installer/macos/build.sh`. It writes the package to `target/installer/`. See
[ADR 0015](docs/adr/0015-macos-installer-with-pkgbuild.md).

### Installing on Linux with a package

Each release has a package for each distribution family, from the
[latest release](https://github.com/hamelatoire-plugins/open-delay/releases/latest):

- Debian and Ubuntu: `open-delay-<version>-linux-amd64.deb`, with `sudo apt install ./<file>`
- Fedora: `open-delay-<version>-linux-x86_64.rpm`, with `sudo dnf install ./<file>`
- Arch: `open-delay-<version>-linux-x86_64.pkg.tar.zst`, with `sudo pacman -U ./<file>`

The plugins go to `/usr/lib/vst3/OpenDelay.vst3` and `/usr/lib/clap/OpenDelay.clap`, where hosts
look by default. Installing needs root. Remove the plugin with the same package manager:
`sudo apt remove open-delay`, `sudo dnf remove open-delay` or `sudo pacman -R open-delay`.

Without root, copy the bundles into `~/.vst3` and `~/.clap` from the zip instead. Then your host
may list the plugin twice if the package is installed too.

To build the packages yourself, bundle the plugin, then run `./installer/linux/build.sh`. It
builds whichever of `dpkg-deb`, `rpmbuild` and `makepkg` is installed, and writes to
`target/installer/`. Run `makepkg` as a normal user. See
[ADR 0017](docs/adr/0017-linux-packages.md).

## Tests

```sh
cargo test --lib
```

The tests check that mix 0 passes the input through bit for bit (negative zero, denormals, NaN
and loud peaks included) in every mode, that the dry signal is never delayed, the mix law, that
each mode's impulse response lands exactly where and as loud as the editor draws it, that
ping-pong alternates sides, that a synced time lands on the sample, that time changes crossfade
without clicks and end on the new time, Dual's separate times and mono, that the loop's filters
darken each repeat, that ducking pushes the echoes down and lets them back up, that width 0
makes the echoes mono, that nothing produces NaNs or denormals at extreme settings, that it
stays bounded and decays at maximum feedback with full drive and wow, the wow's range and pitch
bend, the saturation's unity gain when off and that it never adds gain, the note lengths, the
Hermite interpolation and filters, and that processing never allocates.

## Releases

To publish a [release](https://github.com/hamelatoire-plugins/open-delay/releases), add a
label to the pull request before merging it:

| Label           | Example         |
| --------------- | --------------- |
| `release:patch` | 0.1.4 → 0.1.5   |
| `release:minor` | 0.1.4 → 0.2.0   |
| `release:major` | 0.1.4 → 1.0.0   |

A merge without one of these labels publishes nothing. The release has the VST3 and CLAP
bundles for Windows, Linux and macOS attached, the Audio Unit in the macOS zip, and the Windows and macOS
installers. To publish a specific version, push a tag such as `v0.2.0`. See
[ADR 0010](docs/adr/0010-release-label-on-the-pull-request.md).

After a release, run `/update-website` in Claude Code. The skill in
`.claude/skills/update-website/` compares the site in `site/` with what the release contains,
then opens a pull request for whatever is out of date.

## Licence

GPL-3.0-or-later; see `COPYING`.
