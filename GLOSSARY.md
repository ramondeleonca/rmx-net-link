# rmx-net-link

A remix station in the style of the RMX-1000 that sits between the DJ software and the DJ controller's sound card, played from a phone or tablet.

## Signal

**Station**:
The program on the DJ's computer that carries the audio, makes the sounds and keeps the **Panel** state.
_Avoid_: Server, middleman, host

**Insert**:
The place in the signal where the **Station** takes the DJ software's output and passes it on to the controller's sound card.
_Avoid_: Loopback, bridge, interception

**Master**:
The stereo mix the audience hears. The only signal effects and sounds are applied to.
_Avoid_: Main out, program

**Cue**:
The stereo headphone signal. It crosses the **Insert** without effects.
_Avoid_: Headphones, PFL, monitor

**Matched Cue**:
A **Cue** delayed by the same amount as the **Master**, so that beatmatching by ear stays true.

## Playing

**Panel**:
The control surface, on a phone, a tablet or the **Station**'s own window. It makes no sound.
_Avoid_: Web UI, client, remote

**X-PAD**:
The touch strip whose zones choose a **Roll** length: 1/8, 1/4, 1/2, 1/1 or 2/1 beats.

**Hit**:
One immediate playback of a **Source**, from pressing its button.
_Avoid_: One-shot, trigger

**Roll**:
Beat-synced repetition while the **X-PAD** is touched, either of a **Source** or of a slice of the **Master** captured at the touch.
_Avoid_: Loop, stutter

**Source**:
What a button plays: a built-in kick, snare, clap or hi-hat, or a sample from a **Slot**.

**Slot**:
One of 16 places for the DJ's own samples, arranged as 4 **Banks** of 4.

**Bank**:
Four **Slots** that take over the four **Source** buttons together.

**Hold**:
Keeps the last **Roll** going after the finger lifts. On at the start.
_Avoid_: Latch

**Release**:
A lever that replaces the sound with a brake, echo or spin while it is pulled, and leaves the clean track when let go.
_Avoid_: Panic, reset

**Overdub**:
A fixed four-beat loop of **Hits** that can be added to, muted or deleted per **Source** while it plays.

## Time

**Grid**:
The beat positions that **Rolls** follow: tempo from the **Link Session**, position from the **Master**.
_Avoid_: Beatgrid (that belongs to a track in the DJ software)

**Link Session**:
The tempo and beat shared by all Ableton Link programs on the network.

**Quantize**:
Makes **Rolls** start and repeat on the **Grid**. **Hits** follow it only if the DJ turns that on.

**Nudge**:
A manual shift of the **Grid** earlier or later. It does not delay audio.

## Connection

**Pairing**:
Letting a device control the **Station**, by QR code or, without a camera, by PIN.

**Lost Panel**:
A **Panel** that disconnected while the **X-PAD** or the **Release** lever was being held. The sound continues until the DJ decides on the computer.
