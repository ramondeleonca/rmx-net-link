#!/bin/sh
# Builds and starts the Station, and shows its messages here. Ctrl-C ends it.
# Arguments, all optional: address, part of the DJ software's bundle id, sound card, --no-window.
set -e
cd "$(dirname "$0")"
./build.sh
app="$PWD/target/rmx-net-link.app"
trap 'pkill -f "^$app/Contents/MacOS/station"' EXIT
trap 'exit' INT TERM
output=$(tty) || output=/dev/null
# In the background, so that Ctrl-C reaches the traps at once instead of after `open` ends.
open -n -W --stdout "$output" --stderr "$output" "$app" --args "$@" &
wait
