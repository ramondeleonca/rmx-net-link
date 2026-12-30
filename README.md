# rmx-net-link

A remix station in the style of the RMX-1000, played from your phone. It runs on the DJ's computer, sits between Rekordbox and the controller's sound card, and follows Ableton Link.

It plays the X-PAD section: drum hits, your own samples, and rolls of a sound or of the playing track, on the beat. The Isolate section works too: isolator, cut/add, trans/roll and gate/drive, with a knob each for low, mid and high. So does the Scene section, with ten effects for build-ups and break-downs, and the Release lever: vinyl brake, echo and back spin.

## Play

1. In Rekordbox, choose the DDJ-FLX4 as the audio device and turn Link on. Do this first: a Station that is alone starts a Link session at 120 BPM, and Rekordbox would join that.
2. Run `station/install.sh` once, then open rmx-net-link from Applications. The first run makes a signing certificate for this Mac only, so macOS asks for permission once and remembers it across rebuilds. If you refuse, Rekordbox may go silent while the Station runs.
3. In its window, choose "Pair a phone", and scan the code with a phone on the same Wi-Fi.
4. Turn on LINK for the decks. LISTEN also hears the beat in the music and slides the grid onto it: it is dim until it is sure, and never changes the tempo. If the count is off, press SET BEAT 1 on the first beat of a bar: it moves the beat and keeps the tempo. NUDGE does the fine tuning. TAP, four times or more, gives the Station a tempo of its own, which drifts away from Rekordbox's unless both are equal. LINK goes back to Rekordbox's tempo and beat.

Tap a sound to play it and to choose what the X-PAD rolls. "Roll" makes it roll the music instead. Hold is on at the start: a roll goes on after you lift, until you touch the same zone again or switch Hold off. On the computer, Q W E R play the sounds and 1 to 5 the X-PAD.

Light one of the four Isolate buttons, then turn a knob left or right of its center. Input and X-PAD choose what the effects apply to: the track, and what the X-PAD section plays. Every knob but the wheel snaps into its center, and a double tap returns it there. Level's center is the normal level.

For a Scene effect, light a button on the wheel, then turn the knob in the middle: fully left is off, fully right is the most. The two knobs below the wheel shape the effect, and their names say what they do for the one that is lit.

To get out of it all, pull the Release lever down and let go. While it is pulled, only the brake, echo or spin is heard, and pulling further ends it sooner. Letting go brings the clean track back, with every effect, Roll and Overdub loop off.

The gear opens a settings bar below the unit: the Nudge step, how far a finger moves for a full turn of a knob, whether knobs snap into their center, and on phones and tablets the haptics. Each device keeps its own. "Advanced" chooses the program and the sound card, for the whole Station. Any program works, not only Rekordbox: start it, let it play something, choose it, and choose the card it plays on. The effects go on outputs 1-2. Without Ableton Link in that program, set the tempo with TAP. "None (standalone)" plays only the X-PAD's own sounds, on any card. Hold a Nudge button to keep moving.

Overdub loops four beats of your drum hits. Press it, then play: each hit comes back every four beats, and a dot marks the sounds in the loop. While holding Overdub, press a sound to delete it from the loop. While holding Hold, press one to mute it or bring it back. Press Overdub again to end the loop and delete it.

Your own drums go in `~/Music/rmx-net-link/drums`: WAV files with kick, snare, clap or hat in their names replace the built-in ones. More samples go in `~/Music/rmx-net-link/bank 1` to `bank 4`: the first four WAV files of each, by name. Restart the Station after changing them.

Closing the window leaves the sound on; a click on the Dock icon brings it back. Quit with Cmd-Q. After an update of the code, quit and run `station/install.sh` again.

The Wi-Fi connection isn't encrypted, so use a network you trust. The phone's screen may dim; raise its screen timeout. On an iPhone, "Full screen" explains how to open the panel from the Home Screen, the only way there without Safari's bars.

Building needs macOS 14.2 or later, Rust, Node, CMake and libclang.

## Inside

- [station](station): the program. Sound, Link, [WebSocket](docs/PROTOCOL.md) and the window. `station/run.sh` builds and starts it with its messages in the terminal, and `--no-window` leaves the window out.
- [panel](panel): the control surface, in React. The Station carries the built page, so build it before running cargo by hand: `npm ci && npm run build`.
- [mac-audio-test](mac-audio-test): measures the delay the Station adds.

Start with [what we are building](docs/SPEC.md), the [glossary](GLOSSARY.md) and the [decisions](docs/adr).

Licence: GPL-2.0-or-later. Not made or endorsed by Pioneer DJ, AlphaTheta or Ableton.
