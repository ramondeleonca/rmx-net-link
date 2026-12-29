#!/bin/sh
# macOS grants audio capture to an app, not to a bare binary, so wrap it in one.
# Arguments, all optional: address, part of the DJ software's bundle id, sound card.
set -e
cd "$(dirname "$0")"
(cd ../panel && npm ci --silent && npm run --silent build)
cargo build --release
app="$PWD/target/rmx-net-link.app"
if pgrep -qf "^$app/Contents/MacOS/station"; then echo "The Station is already running."; exit 1; fi
mkdir -p "$app/Contents/MacOS"
cp Info.plist "$app/Contents/"
cp target/release/station "$app/Contents/MacOS/"
./sign.sh "$app"
trap 'pkill -f "^$app/Contents/MacOS/station"' EXIT
trap 'exit' INT TERM
output=$(tty) || output=/dev/null
# In the background, so that Ctrl-C reaches the traps at once instead of after `open` ends.
open -n -g -W --stdout "$output" --stderr "$output" "$app" --args "$@" &
wait
