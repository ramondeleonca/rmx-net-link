# WebSocket protocol

Connect to `/ws` on the Station. Every message is a JSON object with a `type`. Ignore types and fields you don't know: more will come.

There are no controls yet, and the Station never changes the Link Session. It listens on `127.0.0.1:4730` by default, because Pairing isn't built.

## From the Station

`link`: sent on connecting, and again only when the tempo, the beat position or the number of peers changes.

    {"type":"link","tempo":124.0,"beat":17.25,"time":176003024015,"peers":1}

- `time`: microseconds on the Station's clock. It has no meaning outside the Station.
- `beat`: the beat at `time`. Bars have 4 beats, so `beat` mod 4 is the position in the bar. It can be negative.
- `peers`: other Link programs in the session. With 0, tempo and beat are the Station's own.

The beat at any other moment is `beat + (now - time) * tempo / 60000000`, with `now` on the Station's clock.

`pong`: answers a `ping` with the same `id` and the Station's clock.

    {"type":"pong","id":1,"time":176003024015}

`error`: the Station did not understand the last message. The connection stays open.

    {"type":"error","message":"unknown message"}

## To the Station

`ping`: any `id`. Use it to learn the Station's clock: `offset = pong.time - (sent + received) / 2`, both in your own microseconds. Repeat it and keep the answer with the shortest round trip.

    {"type":"ping","id":1}

Messages over 4096 bytes close the connection.
