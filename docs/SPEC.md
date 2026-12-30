# What we are building

Capitalised words are defined in [GLOSSARY.md](../GLOSSARY.md). Reasons are in [adr](adr).

    Rekordbox -- master + cue --> Station --> DDJ-FLX4 sound card
                                   ^   ^
                       Ableton Link    WebSocket + HTTP <-- phone / tablet

## Version 1

Playable now on macOS: everything below except the Windows Insert and an undelayed Cue. Samples are WAV only.

- **Insert** on macOS and Windows. With nothing playing from us, the Master passes through unchanged. A limiter acts only while we add sound.
- **Cue**: Matched by default; a setting leaves it undelayed.
- **X-PAD section**: kick, snare, clap, hi-hat, samples, Rolls of Sources and of the track, HOLD, OVERDUB, PITCH, LEVEL, QUANTIZE, NUDGE, TAP.
- **Hits** are immediate. A setting makes them follow QUANTIZE.
- **Samples** come from Bank folders on the computer. A `drums` folder replaces the built-in drums. No upload.
- **Panel**: the whole RMX-1000 arrangement, landscape, on phone and tablet. It looks like the hardware, drawn by us, without Pioneer's name or logo.
- **Isolate FX**: isolator, cut/add, trans/roll and gate/drive, per band, on the track, the X-PAD section or both. Trans/roll follows QUANTIZE.
- **Scene FX**: ten effects, one at a time, after Isolate FX and on the same sources. The wheel sets the amount, and at its left end the sound passes unchanged. Echoes follow the Grid's tempo.
- **Release FX**: vinyl brake, echo and back spin on a lever that springs back. While pulled, only the effect is heard, whatever the FX sources are, and pulling further ends it sooner. Letting go leaves the clean track: every other effect, the Roll and Overdub are off.
- **Overdub**: Hits repeat every four beats on the Grid, as they were played. Overdub or Hold, held while a sound button is pressed, deletes or mutes that sound. A sound card that reconnects starts without the loop or a Roll.
- **TAP** gives the Station its own tempo and beat, until LINK is pressed. It never changes the Link Session's. A pause of over a second starts a new count.
- **SET BEAT 1** makes the moment it is pressed the first beat of the bar and keeps the tempo. Within an eighth of a beat of the Grid, only the count changes.
- **LISTEN**, on by default, slides the Grid onto the beat heard in the Master. A small difference is followed at once. A bigger one has to last 16 beats and waits until no Roll or loop is running. Beyond about a third of a beat it does nothing, because sound alone cannot tell the beat from the off-beat; SET BEAT 1 settles that, and LISTEN then only fine-tunes.
- **Knobs**: drag up or down, or right or left, from anywhere on the knob, relative to the current value. All but the Scene wheel rest at their center and snap into it. The wheel rests at its left end. A double tap returns a knob to where it rests. Only the knob itself grows while in use.
- **Settings**: a gear slides a bar out from behind the unit. On the computer the window grows for it and the unit stays still. On phones and tablets the unit fills the screen, and moves up and shrinks only as far as the bar needs. It holds how the controls feel, kept by each device. "Advanced" holds what concerns the Station, so far the program whose sound it takes and the sound card that program plays on. With no program the Station is standalone: only its own sounds play.
- **Haptics**: a tick for each button and X-PAD zone, when a knob snaps into place, and when the lever starts to act. A softer one for every 5% a knob turns. Android browsers except Firefox can do all of it. iPhones let no page vibrate, so there only taps on a button or zone tick, on lifting. A switch in the settings bar turns it off.
- **Several Panels** control at once and stay in sync.
- **Pairing**: QR code; PIN for devices without a camera.
- **Lost Panel**: a small warning on the computer asks whether to stop the sound. It continues until the DJ confirms.
- **Window** on the computer: the same Panel, with meters and the pairing code. Closing it leaves the sound on.

## Later, as GitHub issues

- MIDI input, in the web Panel and in the Station

## Setup the DJ must do

- Rekordbox in Performance mode with Link on
- Microphone Input set to "Low Latency Mode"
- Windows: a four-channel virtual sound card

## Known risks

- Both Inserts have unproven parts: see [ADR 0002](adr/0002-each-system-has-its-own-insert.md).
- Browsers restrict some features, such as keeping the screen awake, on pages without HTTPS. The phone may dim unless we find a way around it.
- Wi-Fi delay on Hits has not been measured. On the computer itself, a Hit sounds 3.5 to 6 ms after its message.

## Order of work

1. Done. Mac audio test: pass Master and Cue through to the FLX4, measure the delay, check what happens when the program is killed.
2. Done, on macOS. The rest of version 1, with the Grid from Link, NUDGE and TAP.
3. Done. Listening to the Master for the beat, as the last piece of version 1.

The Windows Insert starts once someone has tested the virtual sound card with Rekordbox and the FLX4.
