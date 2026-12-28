# Mac and Windows take the audio in different ways

On macOS a Core Audio process tap takes Rekordbox's output to the FLX4 with its channels intact and silences the original only while we read it, so the music should return by itself if the Station stops. We know of no Windows equivalent that also silences the original, so Windows uses a four-channel virtual sound card. We chose two inserts behind one engine over a virtual card on both, which would need a driver on the Mac and stop the music if we crash.

macOS is proven with Rekordbox and the FLX4: see the [Mac audio test](../../mac-audio-test/README.md).

## Not proven yet

- That Rekordbox on Windows can send master and cue to a virtual card while the FLX4 is connected. Someone else must test this; Windows stays experimental until they do.
