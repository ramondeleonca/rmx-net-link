# rmx-net-link

A remix station in the style of the RMX-1000, played from your phone. It runs on the DJ's computer, sits between Rekordbox and the controller's sound card, and follows Ableton Link.

Built so far:

- [station](station): sits between Rekordbox and the DDJ-FLX4 on macOS, follows Ableton Link and shares it over [WebSocket](docs/PROTOCOL.md). It adds no sounds yet.
- [mac-audio-test](mac-audio-test): measures the delay the Station adds.

Turn Link on in Rekordbox first: if the Station is alone, it starts a Link session at 120 BPM and Rekordbox would join that. Then run `station/run.sh` and open the address it prints. It waits for Rekordbox and the FLX4, and Ctrl-C stops it. macOS asks for permission the first time. If you refuse, Rekordbox may go silent while the Station runs. It needs macOS 14.2 or later, and Rust, CMake and libclang to build.

Start with [what we are building](docs/SPEC.md), the [glossary](GLOSSARY.md) and the [decisions](docs/adr).

Licence: GPL-2.0-or-later. Not made or endorsed by Pioneer DJ, AlphaTheta or Ableton.
