#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "This script must be run on macOS." >&2
    exit 1
fi

repo_root="$(cd -- "$(dirname -- "$0")/.." && pwd)"
echo "Building macOS app as $repo_root in release mode for macOS..."
cd "$repo_root"
rm -rf "$repo_root/target/release/pk-computer-utility.app"

cargo build --release

app_bundle="$repo_root/target/release/pk-computer-utility.app"
app_contents="$app_bundle/Contents"
mkdir -p "$app_contents/MacOS" "$app_contents/Resources"
cp "$repo_root/target/release/pk-computer-utility" "$app_contents/MacOS/pk-computer-utility"
cp "$repo_root/assets/AppIcon.icns" "$app_contents/Resources/AppIcon.icns"
cp "$repo_root/packaging/macos/Info.plist" "$app_contents/Info.plist"

echo "Build complete: $app_bundle"
echo "Open the app from Finder, or run: open \"$app_bundle\""
