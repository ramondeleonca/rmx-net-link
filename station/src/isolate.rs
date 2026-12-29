//! Isolate FX: splits the sound into low, mid and high, and applies one of four effects, each with
//! a knob per band. A knob at its center leaves its band alone, and with all three there the sound
//! passes untouched. Runs on the audio thread.

use crate::engine::Roller;
use std::f64::consts::{PI, SQRT_2};

type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// The level of each band.
    Isolator,
    /// Left: the bass drum's level, a high-pass and a low-pass filter. Right: echoes of each band.
    CutAdd,
    /// Left: chops each band in time. Right: repeats a slice of it.
    TransRoll,
    /// Left: only what is loud in each band. Right: distortion.
    GateDrive,
}
pub const EFFECTS: [Effect; 4] = [Effect::Isolator, Effect::CutAdd, Effect::TransRoll, Effect::GateDrive];

const LOW_TO_MID: f64 = 250.0;
const MID_TO_HIGH: f64 = 3_000.0;
/// Lengths of Trans and Roll in beats, from near the center outwards.
const CYCLES: [f64; 4] = [1.0, 0.5, 0.25, 0.125];
const ECHO_BEATS: f64 = 0.125;

/// Where the DJ and the music are, for one frame.
#[derive(Clone, Copy)]
pub struct Now {
    pub effect: Option<Effect>,
    /// Low, mid and high, -1 to 1.
    pub knobs: [f32; 3],
    pub quantize: bool,
    pub beat: f64,
    pub beats_per_frame: f64,
}

pub struct Isolate {
    rate: f64,
    split: Split,
    bands: [Band; 3],
    kick: Kick,
    filters: [Filter; 2],
    /// Changes only while `wet` is 0, so switching never clicks.
    effect: Option<Effect>,
    wet: f32,
}

struct Band {
    /// The knob, without its jumps.
    knob: f32,
    echo: Vec<Frame>,
    echo_end: usize,
    roller: Roller,
    /// The length of the Trans or Roll going on, and the beat it counts from.
    cycle: Option<f64>,
    origin: f64,
    /// How far Trans or Gate is open.
    open: f32,
    envelope: f32,
    loudest: f32,
}

impl Isolate {
    pub fn new(rate: f64, slowest_tempo: f64) -> Self {
        let beat = 60.0 / slowest_tempo * rate;
        Self {
            rate, split: Split::default(), kick: Kick::default(), filters: Default::default(), effect: None, wet: 0.0,
            bands: std::array::from_fn(|_| Band {
                knob: 0.0, echo: vec![[0.0; 2]; (beat * ECHO_BEATS) as usize + 2], echo_end: 0,
                roller: Roller::new(beat as usize + 2), cycle: None, origin: 0.0, open: 1.0, envelope: 0.0, loudest: 0.0,
            }),
        }
    }

    /// Returns what to add to the sound to apply the effect, or nothing when it is off.
    pub fn process(&mut self, sound: Frame, now: Now) -> Option<Frame> {
        // Always running, so that turning a knob finds the filters and slices ready.
        let bands = self.split.process(sound, self.rate);
        let kick = self.kick.follow(bands[0], self.rate);

        let wanted = now.effect == self.effect && now.effect.is_some() && now.knobs != [0.0; 3];
        let fade = (1.0 / (0.01 * self.rate)) as f32;
        self.wet = (self.wet + if wanted { fade } else { -fade }).clamp(0.0, 1.0);
        if self.wet == 0.0 { self.effect = now.effect }

        let glide = self.glide(0.005);
        let (fast, slow) = (self.glide(0.001), self.glide(0.04));
        let forget = self.glide(3.0);
        let effect = self.effect;
        let mut out = [[0.0f32; 2]; 3];
        for (b, (band, dry)) in self.bands.iter_mut().zip(bands).enumerate() {
            band.knob += (now.knobs[b] - band.knob) * glide;
            // A knob that rests in the center must really get there.
            if now.knobs[b] == 0.0 && band.knob.abs() < 1e-4 { band.knob = 0.0 }
            let (left, right) = ((-band.knob).max(0.0), band.knob.max(0.0));

            let echo = if effect == Some(Effect::CutAdd) { right } else { 0.0 };
            let echoed = band.echo(dry, echo, now.beats_per_frame);
            let rolled = band.follow_roll(dry, if effect == Some(Effect::TransRoll) { now.knobs[b] } else { 0.0 }, now);
            let level = dry[0].abs().max(dry[1].abs());
            band.envelope += (level - band.envelope) * if level > band.envelope { fast } else { slow };
            band.loudest = band.envelope.max(band.loudest * (1.0 - forget));

            let open = match effect {
                Some(Effect::TransRoll) if now.knobs[b] < 0.0 && let Some(cycle) = band.cycle =>
                    ((now.beat - band.origin) / cycle).rem_euclid(1.0) < 0.5,
                Some(Effect::GateDrive) if left > 0.0 => band.envelope >= band.loudest * left * 0.95,
                _ => true,
            };
            let speed = if open || effect == Some(Effect::TransRoll) { fast } else { slow };
            band.open += (open as u8 as f32 - band.open) * speed;

            out[b] = match effect {
                Some(Effect::Isolator) => dry.map(|v| v * (1.0 - left) * (1.0 - left) * (1.0 + right)),
                Some(Effect::CutAdd) => [0, 1].map(|c| dry[c] + echoed[c] * right),
                Some(Effect::TransRoll) => rolled.map(|v| v * band.open),
                Some(Effect::GateDrive) => dry.map(|v| drive(v, right) * band.open),
                None => dry,
            };
        }
        let mut sum = [0, 1].map(|c| out[0][c] + out[1][c] + out[2][c]);
        if effect == Some(Effect::CutAdd) {
            // The filters leave the bass drum alone. It has its own knob.
            let [cut, high_pass, low_pass] = [0, 1, 2].map(|b| (-self.bands[b].knob).max(0.0));
            let drum = bands[0].map(|v| v * kick);
            let mut rest = [0, 1].map(|c| sum[c] - drum[c]);
            let [high, low] = &mut self.filters;
            let (_, _, above) = high.process(rest, 20.0 * 250f64.powf(high_pass as f64), 1.0, self.rate);
            // At its center a filter is out of the way completely.
            let used = |knob: f32| (knob * 20.0).min(1.0);
            rest = [0, 1].map(|c| rest[c] + (above[c] - rest[c]) * used(high_pass));
            let (below, _, _) = low.process(rest, 20_000.0 * 0.01f64.powf(low_pass as f64), 1.0, self.rate);
            rest = [0, 1].map(|c| rest[c] + (below[c] - rest[c]) * used(low_pass));
            sum = [0, 1].map(|c| rest[c] + drum[c] * (1.0 - cut));
        }
        (self.wet > 0.0).then(|| [0, 1].map(|c| (sum[c] - sound[c]) * self.wet))
    }

    /// The part of the way to go per frame, to get most of it done in this many seconds.
    fn glide(&self, seconds: f64) -> f32 {
        (1.0 / (seconds * self.rate)) as f32
    }
}

impl Band {
    fn echo(&mut self, dry: Frame, amount: f32, beats_per_frame: f64) -> Frame {
        let length = self.echo.len();
        let delay = ((ECHO_BEATS / beats_per_frame) as usize).clamp(1, length - 1);
        let echoed = self.echo[(self.echo_end + length - delay) % length];
        self.echo[self.echo_end] = [0, 1].map(|c| dry[c] + echoed[c] * amount * 0.6);
        self.echo_end = (self.echo_end + 1) % length;
        echoed
    }

    /// Starts, resizes and ends the band's Trans or Roll, and returns the band with its Roll.
    fn follow_roll(&mut self, dry: Frame, knob: f32, now: Now) -> Frame {
        let cycle = (knob != 0.0).then(|| CYCLES[((knob.abs() * CYCLES.len() as f32) as usize).min(CYCLES.len() - 1)]);
        let rolling = knob > 0.0;
        if cycle.is_some() && self.cycle.is_none() { self.origin = if now.quantize { 0.0 } else { now.beat } }
        if rolling && let Some(cycle) = cycle {
            if !self.roller.rolling { self.roller.start(cycle, now.beat, now.quantize, now.beats_per_frame) }
            else if self.cycle != Some(cycle) { self.roller.resize(cycle, now.beats_per_frame) }
        }
        self.roller.rolling = rolling;
        self.cycle = cycle;
        let replaced = self.roller.process(dry, 1.0, now.beats_per_frame);
        let part = self.roller.replaced as f32;
        replaced.map_or(dry, |rolled| [0, 1].map(|c| dry[c] + (rolled[c] - dry[c]) * part))
    }
}

/// Quiet parts get louder and loud ones are squashed, at about the same loudness.
fn drive(v: f32, amount: f32) -> f32 {
    let push = 1.0 + 30.0 * amount * amount;
    v + ((v * push).tanh() / push.powf(0.6) - v) * (amount * 8.0).min(1.0)
}

/// Tells the bass drum from the bass line: it is much louder than what the low band just did.
#[derive(Default)]
struct Kick {
    peak: f32,
    usual: f32,
    /// Frames until the drum has rung out.
    ringing: f64,
    amount: f32,
}

impl Kick {
    fn follow(&mut self, low: Frame, rate: f64) -> f32 {
        let per = |seconds: f64| (1.0 / (seconds * rate)) as f32;
        self.peak = (self.peak * (1.0 - per(0.05))).max(low[0].abs()).max(low[1].abs());
        self.usual += (self.peak - self.usual) * per(0.3);
        if self.peak > self.usual * 1.3 && self.peak > 0.01 { self.ringing = 0.16 * rate }
        self.ringing -= 1.0;
        self.amount += if self.ringing > 0.0 { (1.0 - self.amount) * per(0.001) } else { -self.amount * per(0.02) };
        self.amount
    }
}

/// A second-order filter whose frequency may move while it runs.
#[derive(Clone, Copy, Default)]
pub struct Filter([[f64; 2]; 2]);

impl Filter {
    /// Returns what is below, around and above the frequency. `damping` is 1.41 for a flat filter.
    pub fn process(&mut self, sound: Frame, frequency: f64, damping: f64, rate: f64) -> (Frame, Frame, Frame) {
        self.run(sound, (PI * (frequency / rate).min(0.45)).tan(), damping)
    }

    fn run(&mut self, sound: Frame, g: f64, damping: f64) -> (Frame, Frame, Frame) {
        let mut out = ([0.0; 2], [0.0; 2], [0.0; 2]);
        for c in 0..2 {
            let [one, two] = &mut self.0[c];
            let input = sound[c] as f64;
            let above = (input - (damping + g) * *one - *two) / (1.0 + g * (g + damping));
            let around = g * above + *one;
            let below = g * around + *two;
            (*one, *two) = (g * above + around, g * around + below);
            (out.0[c], out.1[c], out.2[c]) = (below as f32, around as f32, above as f32);
        }
        out
    }
}

/// Fourth-order crossovers. The bands add up to the original with only its phase changed.
#[derive(Default)]
struct Split {
    first: Filter,
    low: Filter,
    align: Filter,
    upper: Filter,
    second: Filter,
    mid: Filter,
    high: Filter,
    /// The filters' settings, worked out once.
    tuned: Option<[f64; 2]>,
}

impl Split {
    fn process(&mut self, sound: Frame, rate: f64) -> [Frame; 3] {
        let [a, b] = *self.tuned.get_or_insert_with(|| [LOW_TO_MID, MID_TO_HIGH].map(|f| (PI * f / rate).tan()));
        let (below, _, above) = self.first.run(sound, a, SQRT_2);
        let (low, _, _) = self.low.run(below, a, SQRT_2);
        let (_, _, upper) = self.upper.run(above, a, SQRT_2);
        let (under, around, over) = self.align.run(low, b, SQRT_2);
        let low = [0, 1].map(|c| under[c] - SQRT_2 as f32 * around[c] + over[c]);
        let (below, _, above) = self.second.run(upper, b, SQRT_2);
        [low, self.mid.run(below, b, SQRT_2).0, self.high.run(above, b, SQRT_2).2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    /// 120 BPM.
    const BEAT: usize = 24_000;

    fn tone(frequency: f64) -> impl Fn(usize) -> f32 {
        move |i| (i as f64 / RATE * frequency * 2.0 * PI).sin() as f32 * 0.3
    }

    /// Runs two seconds with an effect from the second beat on.
    fn run(effect: Effect, knobs: [f32; 3], sound: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut isolate = Isolate::new(RATE, 20.0);
        (0..4 * BEAT).map(|i| {
            let now = Now {
                effect: Some(effect), knobs: if i < BEAT { [0.0; 3] } else { knobs }, quantize: true,
                beat: i as f64 / BEAT as f64, beats_per_frame: 1.0 / BEAT as f64,
            };
            let changed = isolate.process([sound(i); 2], now);
            assert!(i >= BEAT || changed.is_none(), "knobs in the center changed the sound");
            sound(i) + changed.map_or(0.0, |c| c[0])
        }).collect()
    }

    fn level(audio: &[f32]) -> f32 {
        (audio.iter().map(|v| v * v).sum::<f32>() / audio.len() as f32).sqrt() / 0.3 * std::f32::consts::SQRT_2
    }

    #[test]
    fn the_isolator_changes_one_band_and_leaves_the_others() {
        for (band, frequency) in [60.0, 900.0, 9000.0].into_iter().enumerate() {
            for (knob, expected) in [(-1.0, 0.0), (1.0, 2.0)] {
                let mut knobs = [0.0; 3];
                knobs[band] = knob;
                let own = level(&run(Effect::Isolator, knobs, tone(frequency))[2 * BEAT..]);
                assert!((own - expected).abs() < 0.05, "{frequency} Hz at {knob}: {own}");
                let other = level(&run(Effect::Isolator, knobs, tone([9000.0, 60.0, 900.0][band]))[2 * BEAT..]);
                assert!((other - 1.0).abs() < 0.05, "band {band} at {knob} changed another: {other}");
            }
        }
    }

    #[test]
    fn no_effect_clicks_when_a_knob_jumps() {
        for effect in EFFECTS {
            for knob in [-1.0, -0.3, 0.3] {
                let out = run(effect, [knob, 0.0, 0.0], tone(60.0));
                let step = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                assert!(step < 0.02, "{effect:?} at {knob}: {step}");
            }
        }
    }

    #[test]
    #[ignore = "measures speed, run with --release --nocapture"]
    fn leaves_most_of_the_time_to_others() {
        for effect in EFFECTS {
            let start = std::time::Instant::now();
            run(effect, [-0.7, 0.7, -0.7], tone(900.0));
            println!("{effect:?}: {:.2}% of the time", start.elapsed().as_secs_f64() / 2.0 * 100.0);
        }
    }

    #[test]
    fn trans_opens_on_the_grid_and_closes_halfway() {
        // -0.3 is the half-beat cycle.
        let out = run(Effect::TransRoll, [0.0, -0.3, 0.0], tone(900.0));
        for quarter in 8..15 {
            let part = &out[quarter * BEAT / 4 + 500..(quarter + 1) * BEAT / 4 - 100];
            assert!((level(part) - if quarter % 2 == 0 { 1.0 } else { 0.0 }).abs() < 0.05, "quarter {quarter}: {}", level(part));
        }
    }

    #[test]
    fn roll_repeats_its_band_in_time() {
        // A rising tone never repeats by itself.
        let sweep = |i: usize| ((i as f64 / RATE) * (500.0 + i as f64 / 100.0) * 2.0 * PI).sin() as f32 * 0.3;
        let out = run(Effect::TransRoll, [0.6, 0.6, 0.6], sweep);
        let quarter = BEAT / 4;
        let apart = |by: usize| level(&(2 * BEAT + 500..3 * BEAT).filter(|i| i % quarter > 500).map(|i| out[i] - out[i + by]).collect::<Vec<_>>());
        assert!(apart(quarter) < 0.05 && apart(quarter / 2) > 0.5, "{} {}", apart(quarter), apart(quarter / 2));
    }

    #[test]
    fn add_echoes_an_eighth_of_a_beat_later() {
        let click = |i: usize| if i == 2 * BEAT { 0.8 } else { 0.0 };
        let out = run(Effect::CutAdd, [0.0, 0.0, 1.0], click);
        let echo = 2 * BEAT + BEAT / 8;
        assert!(out[echo - 100..echo + 100].iter().any(|v| v.abs() > 0.2));
        assert!(out[echo - 1500..echo - 500].iter().all(|v| v.abs() < 0.02));
    }

    #[test]
    fn cut_takes_out_the_drum_and_keeps_the_bass() {
        // A drum on each beat, and a steady bass line.
        let drum = |i: usize| ((i % BEAT) as f64 / RATE * 55.0 * 2.0 * PI).sin() * (-((i % BEAT) as f64) / RATE / 0.08).exp() * 0.8;
        let bass = |i: usize| (i as f64 / RATE * 82.0 * 2.0 * PI).sin() * 0.15;
        let both = |i: usize| (drum(i) + bass(i)) as f32;
        let out = run(Effect::CutAdd, [-1.0, 0.0, 0.0], both);
        let beat = 3 * BEAT;
        let loudest = |from: usize, to: usize| out[from..to].iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(loudest(beat, beat + 6000) < 0.3, "drum left at {}", loudest(beat, beat + 6000));
        assert!(loudest(beat + 14_000, beat + 22_000) > 0.12, "bass gone");
    }

    #[test]
    fn cut_filters_and_drive_and_gate_do_their_job() {
        assert!(level(&run(Effect::CutAdd, [0.0, -0.8, 0.0], tone(150.0))[2 * BEAT..]) < 0.05);
        assert!(level(&run(Effect::CutAdd, [0.0, 0.0, -0.8], tone(5000.0))[2 * BEAT..]) < 0.05);
        let quiet = |i: usize| tone(900.0)(i) * if i % BEAT < 4000 { 1.0 } else { 0.2 };
        let gated = run(Effect::GateDrive, [0.0, -0.6, 0.0], quiet);
        assert!(level(&gated[3 * BEAT + 500..3 * BEAT + 3500]) > 0.8);
        assert!(level(&gated[3 * BEAT + 16_000..4 * BEAT - 500]) < 0.03);
        let driven = run(Effect::GateDrive, [0.0, 1.0, 0.0], quiet);
        let (loud, soft) = (level(&driven[3 * BEAT + 500..3 * BEAT + 3500]), level(&driven[3 * BEAT + 16_000..4 * BEAT - 500]));
        assert!(loud < 1.0 && soft > 0.3 && soft > loud * 0.4, "{loud} {soft}");
    }
}
