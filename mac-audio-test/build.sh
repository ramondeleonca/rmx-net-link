#!/bin/sh
# macOS grants audio capture to an app, not to a bare binary, so wrap it in one.
set -e
cd "$(dirname "$0")"
cargo build --release
app="target/rmx-net-link audio test.app/Contents"
mkdir -p "$app/MacOS"
cp Info.plist "$app/"
cp target/release/mac-audio-test "$app/MacOS/"
codesign --force --sign - "target/rmx-net-link audio test.app"
