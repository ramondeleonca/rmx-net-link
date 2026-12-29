#!/bin/sh
# Builds target/rmx-net-link.app. macOS grants audio capture to an app, not to a bare binary.
set -e
cd "$(dirname "$0")"
(cd ../panel && npm ci --silent && npm run --silent build)
cargo build --release
app="$PWD/target/rmx-net-link.app"
if pgrep -qf "^$app/Contents/MacOS/station"; then echo "The Station is running from $app. Quit it first."; exit 1; fi
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/"
cp icons/icon.icns "$app/Contents/Resources/"
cp target/release/station "$app/Contents/MacOS/"
./sign.sh "$app"
