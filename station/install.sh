#!/bin/sh
# Builds the app and puts it into Applications, replacing the version there.
set -e
cd "$(dirname "$0")"
installed="/Applications/rmx-net-link.app"
if pgrep -qf "^$installed/Contents/MacOS/station"; then echo "rmx-net-link is running. Quit it first."; exit 1; fi
./build.sh
rm -rf "$installed"
ditto target/rmx-net-link.app "$installed"
echo "Installed. Open rmx-net-link from Applications or Spotlight."
