# WebSocket protocol

Connect to `/ws` on the Station. Every message is a JSON object with a `type`. Ignore types and fields you don't know: more will come.

The Station listens on port 4730. It never sets the tempo of a Link Session it joins. If it is the first program there, it starts one at 120 BPM.

## Pairing

A program on the Station's own computer, connecting to `127.0.0.1` or `localhost`, needs no Pairing. Any other gets `{"type":"unpaired"}` and must answer with one of these:

    {"type":"pair","pin":"123456"}
    {"type":"pair","secret":"..."}

The answer is `{"type":"paired","secret":"..."}`. Keep the secret: it works next time, also after a restart. The PIN changes at every start. A wrong answer gets `{"type":"unpaired","wrong":true}` after a second. Browsers may only connect from the Station's own page.

## From the Station

`page`: always the first message, before Pairing. Its `version` changes when the Station serves a different Panel page. Only the Panel needs it.

    {"type":"page","version":"9f3c5a1be27d4408"}

`link`: sent on connecting, and again only when the tempo, the beat position or the number of peers changes.

    {"type":"link","tempo":124.0,"beat":17.25,"time":176003024015,"peers":1}

- `time`: microseconds on the Station's clock. It has no meaning outside the Station.
- `beat`: the beat at `time`. Bars have 4 beats, so `beat` mod 4 is the position in the bar. It can be negative.
- `peers`: other Link programs in the session. With 0, tempo and beat are the Station's own.

The beat at any other moment is `beat + (now - time) * tempo / 60000000`, with `now` on the Station's clock.

`insert`: sent on connecting and on each change. It says whether the DJ software's sound passes through the Station.

    {"type":"insert","running":false,"waiting":"DDJ-FLX4 is not connected."}

- `waiting`: what is missing, as text for a person. `null` while `running`.

`meters`: the loudest sample of the Master since the last message, before and after the Station's sounds, 0 to 1 or above. Sent about 16 times a second while it changes.

    {"type":"meters","input":0.52,"output":0.61}

`controls`: the whole state of the Panel, sent on connecting and on each change by anyone.

    {"type":"controls","level":0.5,"pitch":0,"quantize":true,"quantize_hits":false,"hold":true,"bank":0,
     "rolled":null,"zone":null,"nudge":0,"tapped":null,"aligned":null,"listen":true,"heard":null,"isolate":null,"low":0,"mid":0,"high":0,
     "scene":null,"amount":0,"sub1":0,"sub2":0,"release_fx":0,"release":0,"overdub":false,"fx_input":true,"fx_xpad":true,"lost":false,"names":["Kick","Snare","Clap","Hi-hat"],
     "loop":[null,null,null,null]}

- `rolled`: the button whose sound the X-PAD rolls, 0 to 3, or `null` for the track.
- `zone`: the zone that is rolling, 0 to 4 for 1/8, 1/4, 1/2, 1 and 2 beats, or `null`.
- `tapped`: `{"tempo","time"}` of a tapped Grid that replaces Link's, with the time of one beat, or `null`.
- `aligned`: how many beats, from -2 to 2, `bar` has moved the Grid away from Link's, or `null`. Add it to Link's beat. The tempo stays Link's.
- `listen`: whether the Grid follows the beat heard in the Master. `heard`: how many beats that has moved it, or `null` while no beat has been found. Add it to Link's beat as well. It can pass half a beat while the music is faster than Link. Both count only while `tapped` is `null`.
- `isolate`: the Isolate effect that is on: 0 isolator, 1 cut/add, 2 trans/roll, 3 gate/drive, or `null`.
- `low`, `mid`, `high`: its knobs, -1 to 1. At 0 a band is left alone. Negative values are the first half of the name, such as cut, and positive ones the second.
- `scene`: the Scene effect that is on, or `null`. Build-ups: 0 BPF echo, 1 echo, 2 noise, 3 spiral up, 4 reverb up. Break-downs: 5 HPF echo, 6 LPF echo, 7 crush echo, 8 spiral down, 9 reverb down.
- `amount`: how much of it, 0 to 1. At 0 the sound is left alone.
- `sub1`, `sub2`: the two knobs that shape it, -1 to 1. `sub1` is the echo's length (1/8, 1/4, 1/2, 3/4 or 1 beat, in five equal steps), the noise's volume, or the reverb's length. `sub2` is a pulse (slow below 0, fast above) for the filter and crush echoes and noise, a filter for echo (low-pass below 0, high-pass above), the pitch step for the spirals, or the reverb's filter.
- `release_fx`: what the Release lever does: 0 vinyl brake, 1 echo, 2 back spin.
- `release`: how far the lever is pulled, 0 to 1. At 0 it rests.
- `overdub`: whether Hits are recorded into the four-beat loop.
- `loop`: for each button of the current Bank, `"playing"` or `"muted"` if its sound is in the loop, or `null`.
- `fx_input`, `fx_xpad`: whether effects apply to the track, and to what the X-PAD section plays, rolls of the track included.
- `lost`: a device disconnected while touching the X-PAD or pulling the lever, and the sound goes on until someone sends `stop` or `keep`.
- `names`: the four buttons of the current Bank. An empty name is an empty Slot.

`cards`: sent on connecting and when someone chooses another sound card. `card` is the one the DJ software plays on, and `connected` lists those that can play.

    {"type":"cards","card":"DDJ-FLX4","connected":["DDJ-FLX4","MacBook Air Speakers"]}

`programs`: the same for the program whose sound the Station takes. `connected` lists those that use audio, after `None (standalone)`, with which the Station plays only its own sounds.

    {"type":"programs","program":"rekordbox","connected":["None (standalone)","rekordbox","Spotify"]}

`pairing`: only to programs on the Station's own computer. Holds `address`, `pin`, and `code`, an SVG image of the QR code.

`pong`: answers a `ping` with the same `id` and the Station's clock.

    {"type":"pong","id":1,"time":176003024015}

`error`: the Station did not understand the last message. The connection stays open.

    {"type":"error","message":"unknown message"}

## To the Station

- `{"type":"hit","button":0}` plays a button and makes it the one the X-PAD rolls.
- `{"type":"pad","zone":1}` touches the X-PAD, or moves to another zone. `"zone":null` lifts. Touching the zone that Hold keeps going stops it.
- `{"type":"set", ...}` sets one or more of `level` (0 to 1, normally 0.5), `pitch` (-12 to 12 semitones), `quantize`, `quantize_hits`, `hold`, `bank` (0 for the drums, 1 to 4), `rolled`, `isolate`, `low`, `mid`, `high`, `scene`, `amount`, `sub1`, `sub2`, `release_fx`, `overdub` (turning it off deletes the loop), `fx_input`, `fx_xpad`, `listen`, `nudge` (-100 to 100 ms, later is positive), and `tapped` (only `null`, to return to Link's Grid, which also clears `aligned` and `heard`).
- `{"type":"release","depth":0.6}` pulls the lever, and a depth of 0 lets go. Letting go also ends the Roll, Overdub, and the Isolate and Scene effects.
- `{"type":"mute","button":0}` mutes a button's sound in the loop, or brings it back. `{"type":"delete","button":0}` deletes it from the loop.
- `{"type":"tap"}` taps the tempo. The fourth tap in a row takes over from Link, whose own tempo stays as it is. A pause of over a second starts a new count.
- `{"type":"bar"}` makes this moment the first beat of a bar, and keeps the tempo. Within an eighth of a beat of the Grid, only the count changes.
- `{"type":"stop"}` ends the Roll and lets go of the lever. `{"type":"keep"}` keeps it and clears `lost`.
- `{"type":"cards"}` asks for a fresh `cards` message. With `"card":"DDJ-FLX4"` it also chooses that sound card, which must be in `connected`, and keeps the choice for the next start.
- `{"type":"programs"}` does the same for the program, with `"program":"rekordbox"`.

While touching the X-PAD or pulling the lever, send something at least every 3 seconds, such as a `ping`. After 4 seconds of silence the Station counts the device as lost.

`ping`: any `id`. Use it to learn the Station's clock: `offset = pong.time - (sent + received) / 2`, both in your own microseconds. Repeat it and keep the answer with the shortest round trip.

    {"type":"ping","id":1}

Messages over 4096 bytes close the connection.
