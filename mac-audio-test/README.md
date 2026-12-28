# Mac audio test

Measures the Station's Insert with short pulses on a loopback card such as BlackHole.

Build with `./build.sh`. It makes an app because macOS ties the audio permissions to one. A rebuild can make macOS ask again.

- `pulse <sound card>`: plays a 1 ms pulse every second.
- `listen <sound card>`: logs when pulses arrive on the card's input.

All times are nanoseconds on the same clock, so they can be subtracted. A pulse is only logged after 50 ms of quiet and above a level of 0.1.

## Measure the Station

    ../station/run.sh 127.0.0.1:4730 rmx-net-link.audio-test "BlackHole 2ch"
    "target/rmx-net-link audio test.app/Contents/MacOS/mac-audio-test" pulse "BlackHole 2ch"
    open -n -g --stdout /tmp/listen.txt "target/rmx-net-link audio test.app" --args listen "BlackHole 2ch"

## Results

The first two tables come from the prototype that became the Station's Insert.

2026-12-28, macOS 27.0, BlackHole 2ch at 44100 Hz, 128-frame blocks, about 10 s per run:

| Question | Result |
| --- | --- |
| Is the original silenced? | Yes. Only the delayed pulse is heard while the Insert runs. |
| Added delay | 5.8 ms (256 samples, two blocks), the same for every pulse |
| Does the original return after `kill -9`? | Yes, the next pulse was back on time |
| Dropped blocks | None |
| Is the level unchanged? | Yes, with drift compensation off. With it on, peaks rose about 5% and the delay was 6.9 ms. |

2026-12-28, Rekordbox 7 and the DDJ-FLX4 at 44100 Hz, 128-frame blocks, runs of 21 s and 10 s:

| Question | Result |
| --- | --- |
| Do all four channels come through? | Yes, with different levels on 1-2 and 3-4 |
| How does it sound? | Normal, by ear |
| Does the music continue after `kill -9`? | Yes, with no gap heard |
| Dropped blocks | None |

Rekordbox plays to the FLX4 and the Mac's speakers at once. The tap takes only the FLX4's part.

The Station's Insert gave the same 5.8 ms on BlackHole. It also picked up a restarted program within about 1 s, and the original returned after `kill -9`.

Not tested yet: the delay on the FLX4 itself, the microphone, long runs, and a busy computer.
