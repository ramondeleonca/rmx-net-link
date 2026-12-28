# The computer makes the sound; the web page only controls it

Rolls and effects must work on the playing track, and a DDJ-FLX4 has no effects loop. So the Station sits between Rekordbox and the FLX4 sound card, and the web page sends controls only. We rejected Web Audio in the page: it would keep the server lighter, but could not reach the track.

## Consequences

- The master gains some delay (two audio blocks, 5.8 ms on a virtual sound card, not yet measured on the FLX4). The cue is delayed to match by default, with a setting to leave it alone.
- The microphone does not pass through. Rekordbox's Microphone Input must be "Low Latency Mode", which mixes it inside the FLX4.
- Touches cross Wi-Fi before they sound. Rolls hide this by following the grid; hits do not.
