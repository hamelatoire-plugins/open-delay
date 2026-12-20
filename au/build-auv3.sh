#!/usr/bin/env bash
# Builds target/bundled/<name> AUv3.app, the host app that carries the AUv3 extension
# (ADR 0020), from the universal CLAP. Run `cargo xtask bundle-universal delay --release`
# first. macOS only, and it needs Xcode itself, not just the Command Line Tools: clap-wrapper
# links the appex with the Xcode generator.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)

name=$(sed -nE 's/^name = "(.*)"/\1/p' "$root/bundler.toml" | head -n 1)
version=$(sed -nE '/^\[package\]/,/^\[/ s/^version = "(.*)"/\1/p' "$root/Cargo.toml" | head -n 1)
clap="$root/target/bundled/$name.clap"
if [[ ! -d "$clap" ]]; then
  echo "$clap is missing. Run: cargo xtask bundle-universal delay --release" >&2
  exit 1
fi
if ! xcodebuild -version >/dev/null 2>&1; then
  echo "The AUv3 needs Xcode. Install it, then: sudo xcode-select -s /Applications/Xcode.app" >&2
  exit 1
fi

build="$root/target/auv3"
cmake -S "$root/au" -B "$build" -G Xcode \
  -DCMAKE_OSX_ARCHITECTURES="arm64;x86_64" \
  -DCMAKE_OSX_DEPLOYMENT_TARGET="${AUV3_DEPLOYMENT_TARGET:-12.0}" \
  -DPLUGIN_CLAP="$clap" -DPLUGIN_NAME="$name" -DPLUGIN_VERSION="$version"
cmake --build "$build" --config Release --target delay_auv3_app -- -quiet

app=$(find "$build" -name "$name AUv3.app" -type d -prune | head -n 1)
[[ -n $app ]] || { echo "The build made no $name AUv3.app" >&2; exit 1; }
[[ -d "$app/Contents/PlugIns/$name.appex" ]] || { echo "$app holds no $name.appex" >&2; exit 1; }
# Embed the CLAP in the appex, where the wrapper loads it from. clap-wrapper v0.18.0 copies it
# next to the build folder's root instead, because an Xcode build puts the appex in Release/.
# Done in the build's own app too, since macOS may register the extension from there.
appex="$app/Contents/PlugIns/$name.appex"
rm -rf "$appex/Contents/PlugIns/$name.clap"
mkdir -p "$appex/Contents/PlugIns"
ditto "$clap" "$appex/Contents/PlugIns/$name.clap"

# Sign inside out: the CLAP, the appex with its entitlements (without the sandbox macOS won't
# register it), then the app around it without --deep, which would strip those entitlements.
codesign --force --sign - "$appex/Contents/PlugIns/$name.clap"
codesign --force --sign - --entitlements "$root/au/auv3.entitlements" "$appex"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

out="$root/target/bundled/$name AUv3.app"
rm -rf "$out"
ditto "$app" "$out"
echo "Built target/bundled/$name AUv3.app ($version)"
