# rmx-net-link

A remix station in the style of the RMX-1000, played from your phone. It runs on the DJ's computer, sits between Rekordbox and the controller's sound card, and follows Ableton Link.

Built so far:

- [mac-audio-test](mac-audio-test): proves the way in between Rekordbox and the sound card on macOS.
- [station](station): follows Ableton Link and shares it over [WebSocket](docs/PROTOCOL.md). Run `cargo run --release` in that folder and open the address it prints. Building needs CMake and libclang.

Start with [what we are building](docs/SPEC.md), the [glossary](GLOSSARY.md) and the [decisions](docs/adr).

Licence: GPL-2.0-or-later. Not made or endorsed by Pioneer DJ, AlphaTheta or Ableton.
