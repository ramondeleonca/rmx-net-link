//! Scene FX: ten effects for build-ups and break-downs, one at a time. The wheel says how much, and
//! fully to the left the sound passes untouched. Two more knobs shape the effect, and are neutral
//! or moderate at their center. Runs on the audio thread.

use crate::isolate::Filter;
use std::f64::consts::TAU;

type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scene {
    BandEcho,
    Echo,
    Noise,
    SpiralUp,
    ReverbUp,
    HighEcho,
    LowEcho,
    CrushEcho,
    SpiralDown,
    ReverbDown,
}
use Scene::*;
/// Build-ups from left to right, then break-downs from left to right.
pub const SCENES: [Scene; 10] =
    [BandEcho, Echo, Noise, SpiralUp, ReverbUp, HighEcho, LowEcho, CrushEcho, SpiralDown, ReverbDown];

/// What the first knob chooses from, in beats.
const ECHO_BEATS: [f64; 5] = [0.125, 0.25, 0.5, 0.75, 1.0];
/// The pitch shifter cuts the sound into grains this long.
const GRAIN_SECONDS: f64 = 0.06;
/// Mutually prime, so that the echoes of the reverb don't pile up. In frames at 48 kHz.
const REVERB_LINES: [usize; 8] = [1433, 1601, 1867, 2053, 2251, 2399, 2617, 2797];
const DIFFUSERS: [usize; 2] = [241, 557];
const NOISE_LEVEL: f32 = 0.3;

/// Where the DJ and the music are, for one frame.
#[derive(Clone, Copy)]
pub struct Now {
    pub scene: Option<Scene>,
    /// The wheel, 0 to 1.
    pub amount: f32,
    /// The two knobs, -1 to 1.
    pub subs: [f32; 2],
    pub beat: f64,
    pub beats_per_frame: f64,
}

pub struct SceneFx {
    rate: f64,
    /// Changes only while `wet` is 0, so switching never clicks.
    scene: Option<Scene>,
    wet: f32,
    /// The wheel and the knobs, without their jumps.
    amount: f32,
    subs: [f32; 2],
    filter: Filter,
    echo: Delay,
    shifter: Shifter,
    reverb: Reverb,
    crusher: Crusher,
    noise: u32,
}

impl SceneFx {
    pub fn new(rate: f64, slowest_tempo: f64) -> Self {
        Self {
            rate, scene: None, wet: 0.0, amount: 0.0, subs: [0.0; 2], filter: Filter::default(),
            echo: Delay::new((60.0 / slowest_tempo * rate) as usize + 2, rate), shifter: Shifter::new(rate),
            reverb: Reverb::new(rate), crusher: Crusher::default(), noise: 0x2545_f491,
        }
    }

    /// Returns what to add to the sound to apply the effect, or nothing when it is off.
    pub fn process(&mut self, sound: Frame, now: Now) -> Option<Frame> {
        let wanted = now.scene == self.scene && now.scene.is_some() && now.amount > 0.0;
        let fade = (1.0 / (0.02 * self.rate)) as f32;
        self.wet = (self.wet + if wanted { fade } else { -fade }).clamp(0.0, 1.0);
        if self.wet == 0.0 {
            self.scene = now.scene;
            // Start from the knobs as they are, not from where the last effect left them.
            (self.amount, self.subs) = (now.amount, now.subs);
        }
        let glide = (1.0 / (0.01 * self.rate)) as f32;
        self.amount += (now.amount - self.amount) * glide;
        for (sub, wanted) in self.subs.iter_mut().zip(now.subs) { *sub += (wanted - *sub) * glide }
        let (x, [first, second]) = (self.amount, self.subs);
        // The effect takes over in the first part of the wheel's way.
        let taken = (x * 8.0).min(1.0);
        let step = ((now.subs[0] + 1.0) / 2.0 * ECHO_BEATS.len() as f32) as usize;
        let delay = ECHO_BEATS[step.min(ECHO_BEATS.len() - 1)] / now.beats_per_frame;

        let off = self.wet == 0.0;
        // Without an effect the echo only listens, so that it has something to repeat at once.
        let Some(scene) = self.scene.filter(|_| !off) else {
            self.echo.process(delay, |_| sound);
            self.reverb.process(sound, 0.0);
            return None;
        };
        // What the echo records changes as smoothly as what is heard, or it would repeat a click.
        let wet = self.wet;
        let out = match scene {
            BandEcho | HighEcho | LowEcho | CrushEcho => {
                let changed = match scene {
                    BandEcho => self.filter.process(sound, sweep(80.0, 7_000.0, x), 0.7, self.rate).1.map(|v| v * 1.3),
                    HighEcho => self.filter.process(sound, sweep(20.0, 8_000.0, x), 0.9, self.rate).2,
                    LowEcho => self.filter.process(sound, sweep(20_000.0, 70.0, x), 0.9, self.rate).0,
                    _ => self.crusher.process(sound, x, self.rate),
                };
                let changed = blend(sound, changed, taken);
                let repeat = 0.6 * x;
                let echo = self.echo.process(delay, |echo| blend(sound, add(changed, echo, repeat), wet));
                // The repeats pile up, so the whole gets a little quieter to make room.
                add(changed, echo, 0.6 * x).map(|v| v * tremolo(second, now.beat) / (1.0 + 0.4 * x))
            }
            Echo => {
                let filter = &mut self.filter;
                let rate = self.rate;
                let echo = self.echo.process(delay, |echo| {
                    let (below, _, above) = filter.process(echo, if second < 0.0 { sweep(18_000.0, 200.0, -second) } else { sweep(20.0, 4_000.0, second) }, 1.4, rate);
                    let kept = blend(echo, if second < 0.0 { below } else { above }, (second.abs() * 10.0).min(1.0));
                    add(sound, kept, (0.4 + 0.4 * x) * wet)
                });
                cross(sound, echo.map(|v| v * (0.8 - 0.3 * x)), x)
            }
            Noise => {
                let white = [0, 1].map(|_| {
                    self.noise ^= self.noise << 13;
                    self.noise ^= self.noise >> 17;
                    self.noise ^= self.noise << 5;
                    (self.noise as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32
                });
                let frequency = sweep(150.0, 10_000.0, x);
                let (_, band, _) = self.filter.process(white, frequency, 0.5, self.rate);
                // A higher band of the same shape is wider, and would get much louder.
                let level = NOISE_LEVEL * taken * (1.0 + first) * (2_000.0 / frequency).powf(0.35) as f32 * tremolo(second, now.beat);
                self.echo.process(delay, |_| sound);
                add(sound, band, level)
            }
            SpiralUp | SpiralDown => {
                let semitones = spiral(now.subs[1]) * if scene == SpiralUp { 1.0 } else { -1.0 };
                let (shifter, repeat) = (&mut self.shifter, 0.45 + 0.4 * x);
                let echo = self.echo.process((delay - shifter.delay()).max(1.0), |echo| {
                    let shifted = shifter.process(echo, (semitones / 12.0).exp2());
                    add(sound, shifted, repeat * wet)
                });
                cross(sound, echo.map(|v| v * (1.0 - 0.3 * x)), x)
            }
            ReverbUp | ReverbDown => {
                let tail = self.reverb.process(sound, first);
                let place = (second + 1.0) / 2.0;
                let tail = if scene == ReverbUp { self.filter.process(tail, sweep(20.0, 5_000.0, place), 1.4, self.rate).2.map(|v| v * 1.6) }
                    else { self.filter.process(tail, sweep(20_000.0, 200.0, place), 1.4, self.rate).0.map(|v| v * 0.75) };
                self.echo.process(delay, |_| sound);
                cross(sound, tail, x)
            }
        };
        if !matches!(scene, ReverbUp | ReverbDown) { self.reverb.process(sound, 0.0); }
        Some([0, 1].map(|c| (out[c] - sound[c]) * self.wet))
    }
}

/// A frequency that moves evenly to the ear.
fn sweep(from: f64, to: f64, way: f32) -> f64 {
    from * (to / from).powf(way as f64)
}

fn add(a: Frame, b: Frame, gain: f32) -> Frame {
    [0, 1].map(|c| a[c] + b[c] * gain)
}

pub fn blend(a: Frame, b: Frame, part: f32) -> Frame {
    [0, 1].map(|c| a[c] + (b[c] - a[c]) * part)
}

/// Brings the effect in up to the middle, then takes the original out.
fn cross(original: Frame, effect: Frame, way: f32) -> Frame {
    [0, 1].map(|c| original[c] * (2.0 - 2.0 * way).min(1.0) + effect[c] * (2.0 * way).min(1.0))
}

/// Left of the center a slow pulse, right of it a fast one. Loudest on the beat.
fn tremolo(knob: f32, beat: f64) -> f32 {
    let beats = if knob < 0.0 { 0.5 } else { 0.125 };
    1.0 - knob.abs() * (0.5 - 0.5 * (beat / beats * TAU).cos()) as f32
}

/// Whole semitones per repeat: 1 to 12, and a fifth in the center.
fn spiral(knob: f32) -> f64 {
    (7.0 + knob * if knob < 0.0 { 6.0 } else { 5.0 }).round() as f64
}

/// One long delay. A new length fades in, instead of jumping.
pub struct Delay {
    line: Vec<Frame>,
    end: usize,
    delay: usize,
    next: usize,
    /// How far the change to `next` is.
    faded: f32,
    fade: f32,
}

impl Delay {
    pub fn new(longest: usize, rate: f64) -> Self {
        Self { line: vec![[0.0; 2]; longest], end: 0, delay: 1, next: 1, faded: 1.0, fade: (1.0 / (0.02 * rate)) as f32 }
    }

    /// Returns what was recorded `delay` frames ago, and records what `record` makes of it.
    pub fn process(&mut self, delay: f64, record: impl FnOnce(Frame) -> Frame) -> Frame {
        let length = self.line.len();
        let wanted = (delay.round() as usize).clamp(1, length - 1);
        if self.faded >= 1.0 {
            self.delay = self.next;
            if wanted != self.delay { (self.next, self.faded) = (wanted, 0.0) }
        }
        self.faded = (self.faded + self.fade).min(1.0);
        let ago = |delay: usize| self.line[(self.end + length - delay) % length];
        let echo = blend(ago(self.delay), ago(self.next), self.faded);
        self.line[self.end] = record(echo);
        self.end = (self.end + 1) % length;
        echo
    }
}

/// Repeats what it is given, higher or lower, by reading short grains faster or slower.
struct Shifter {
    line: Vec<Frame>,
    end: usize,
    grain: f64,
    phase: f64,
}

impl Shifter {
    fn new(rate: f64) -> Self {
        let grain = GRAIN_SECONDS * rate;
        Self { line: vec![[0.0; 2]; grain as usize + 4], end: 0, grain, phase: 0.0 }
    }

    /// How late the sound comes out, on average.
    fn delay(&self) -> f64 {
        self.grain / 2.0
    }

    fn process(&mut self, sound: Frame, speed: f64) -> Frame {
        let length = self.line.len();
        self.line[self.end] = sound;
        self.phase = (self.phase + (1.0 - speed) / self.grain).rem_euclid(1.0);
        let mut out = [0.0; 2];
        for phase in [self.phase, (self.phase + 0.5) % 1.0] {
            let back = phase * self.grain;
            let (whole, part) = (back as usize, back.fract() as f32);
            let newer = self.line[(self.end + length - whole) % length];
            let older = self.line[(self.end + length - whole - 1) % length];
            // Two grains overlap, and their gains always add up to 1.
            let gain = (0.5 - 0.5 * (phase * TAU).cos()) as f32;
            out = add(out, blend(newer, older, part), gain);
        }
        self.end = (self.end + 1) % length;
        out
    }
}

/// Fewer samples and fewer bits.
#[derive(Default)]
struct Crusher {
    kept: Frame,
    due: f64,
}

impl Crusher {
    fn process(&mut self, sound: Frame, amount: f32, rate: f64) -> Frame {
        self.due += sweep(24_000.0, 1_500.0, amount) / rate;
        if self.due >= 1.0 {
            self.due %= 1.0;
            let steps = (15.0 - 11.0 * amount).exp2();
            self.kept = sound.map(|v| (v * steps).round() / steps);
        }
        self.kept
    }
}

/// Eight delays that feed each other.
struct Reverb {
    diffusers: [Vec<Frame>; 2],
    lines: [Vec<f32>; 8],
    dull: [f32; 8],
    gains: [f32; 8],
    volume: f32,
    time: usize,
    rate: f64,
}

impl Reverb {
    fn new(rate: f64) -> Self {
        let frames = |at_48k: usize| (at_48k as f64 * rate / 48_000.0) as usize;
        Self {
            diffusers: DIFFUSERS.map(|n| vec![[0.0; 2]; frames(n)]), lines: REVERB_LINES.map(|n| vec![0.0; frames(n)]),
            dull: [0.0; 8], gains: [0.0; 8], volume: 0.0, time: 0, rate,
        }
    }

    /// `size` from -1 to 1 makes the tail last 1 to 12 seconds.
    fn process(&mut self, sound: Frame, size: f32) -> Frame {
        // Moving the knob needs no new gains on every frame.
        if self.time % 64 == 0 {
            let seconds = sweep(1.0, 12.0, (size + 1.0) / 2.0);
            self.gains = std::array::from_fn(|i| 10f64.powf(-3.0 * self.lines[i].len() as f64 / (seconds * self.rate)) as f32);
            // A longer tail piles up more sound. This keeps its loudness near the original's.
            self.volume = (1.0 - self.gains[4] * self.gains[4]).sqrt();
        }
        let mut sound = sound;
        for line in &mut self.diffusers {
            let at = self.time % line.len();
            let old = line[at];
            line[at] = add(sound, old, 0.6);
            sound = add(old, line[at], -0.6);
        }
        let old: [f32; 8] = std::array::from_fn(|i| {
            let heard = self.lines[i][self.time % self.lines[i].len()];
            // High tones die first, as in a room.
            self.dull[i] += (heard - self.dull[i]) * 0.65;
            self.dull[i] * self.gains[i]
        });
        let shared = old.iter().sum::<f32>() / 4.0;
        let mut out = [0.0; 2];
        for (i, line) in self.lines.iter_mut().enumerate() {
            let at = self.time % line.len();
            line[at] = sound[i % 2] + old[i] - shared;
            out[i % 2] += old[i] * if i < 4 { 1.0 } else { -1.0 };
        }
        self.time = self.time.wrapping_add(1);
        out.map(|v| v * self.volume)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    /// 120 BPM.
    const BEAT: usize = 24_000;

    fn tone(frequency: f64) -> impl Fn(usize) -> f32 {
        move |i| (i as f64 / RATE * frequency * TAU).sin() as f32 * 0.3
    }

    /// Runs five beats with the wheel off during the first.
    fn run(scene: Scene, amount: f32, subs: [f32; 2], sound: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut fx = SceneFx::new(RATE, 20.0);
        (0..5 * BEAT).map(|i| {
            let now = Now {
                scene: Some(scene), amount: if i < BEAT { 0.0 } else { amount }, subs,
                beat: i as f64 / BEAT as f64, beats_per_frame: 1.0 / BEAT as f64,
            };
            let changed = fx.process([sound(i); 2], now);
            assert!(i >= BEAT || changed.is_none(), "changed the sound with the wheel off");
            sound(i) + changed.map_or(0.0, |c| c[0])
        }).collect()
    }

    /// Compared with a tone of level 0.3.
    fn level(audio: &[f32]) -> f32 {
        (audio.iter().map(|v| v * v).sum::<f32>() / audio.len() as f32).sqrt() / 0.3 * std::f32::consts::SQRT_2
    }

    /// How much of one frequency there is.
    fn part(audio: &[f32], frequency: f64) -> f64 {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in audio.iter().enumerate() {
            let angle = i as f64 / RATE * frequency * TAU;
            (a, b) = (a + *v as f64 * angle.cos(), b + *v as f64 * angle.sin());
        }
        (a * a + b * b).sqrt() * 2.0 / audio.len() as f64
    }

    #[test]
    fn the_filters_move_with_the_wheel() {
        let left = |scene, amount, frequency| level(&run(scene, amount, [0.0; 2], tone(frequency))[3 * BEAT..]);
        assert!(left(HighEcho, 0.8, 100.0) < 0.05 && left(HighEcho, 0.3, 6000.0) > 0.7);
        assert!(left(LowEcho, 0.8, 5000.0) < 0.05 && left(LowEcho, 0.3, 80.0) > 0.7);
        assert!(left(BandEcho, 0.9, 100.0) < 0.1 && left(BandEcho, 0.05, 5000.0) < left(BandEcho, 0.9, 5000.0));
    }

    #[test]
    fn echoes_come_on_the_beat() {
        let click = |i: usize| if i == 2 * BEAT { 0.8 } else { 0.0 };
        for (knob, beats) in [(-1.0, 0.125), (0.0, 0.5), (1.0, 1.0)] {
            let out = run(Echo, 0.5, [knob, 0.0], click);
            let echoes: Vec<usize> = (2 * BEAT + 1..5 * BEAT).filter(|i| out[*i].abs() > 0.15).map(|i| i - 2 * BEAT).collect();
            let apart = (beats * BEAT as f64) as usize;
            assert!(echoes.len() >= 2 && echoes[0] == apart && echoes[1] == 2 * apart, "{knob}: {echoes:?}");
        }
    }

    #[test]
    fn at_the_end_only_the_effect_is_left() {
        let click = |i: usize| if i == 3 * BEAT { 0.8 } else { 0.0 };
        for scene in [Echo, SpiralUp, SpiralDown, ReverbUp, ReverbDown] {
            assert!(run(scene, 1.0, [0.0; 2], click)[3 * BEAT].abs() < 0.01, "{scene:?}");
        }
    }

    #[test]
    fn noise_needs_no_music_and_follows_its_knobs() {
        let noise = |amount, subs| level(&run(Noise, amount, subs, |_| 0.0)[3 * BEAT..]);
        let normal = noise(0.6, [0.0; 2]);
        assert!(normal > 0.05 && normal < 1.0, "{normal}");
        assert!(noise(0.6, [-1.0, 0.0]) < 0.001 && noise(0.6, [1.0, 0.0]) > normal * 1.8);
        assert!(noise(0.6, [0.0, 1.0]) < normal * 0.8);
        for amount in [0.2, 1.0] { assert!((0.4..2.5).contains(&(noise(amount, [0.0; 2]) / normal)), "{amount}") }
    }

    #[test]
    fn spirals_climb_and_fall_by_the_chosen_step() {
        // One short tone, so that each repeat stands alone.
        let burst = |i: usize| if (2 * BEAT..2 * BEAT + 9000).contains(&i) { tone(800.0)(i) } else { 0.0 };
        for (scene, direction) in [(SpiralUp, 1.0), (SpiralDown, -1.0)] {
            let out = run(scene, 0.8, [0.0; 2], burst);
            // The first echo is as it was, and the second a fifth away.
            let second = &out[3 * BEAT + 2000..3 * BEAT + 9000];
            let moved = 800.0 * (direction * 7.0f64 / 12.0).exp2();
            let near = (-10..=10).map(|n| part(second, moved + n as f64 * 3.0)).fold(0.0, f64::max);
            assert!(near > 0.05 && near > part(second, 800.0) * 3.0, "{scene:?}: {near} {}", part(second, 800.0));
        }
    }

    #[test]
    fn the_reverb_fades_out_later_when_it_is_larger() {
        let burst = |i: usize| if (BEAT..2 * BEAT).contains(&i) { tone(700.0)(i) + tone(1130.0)(i) } else { 0.0 };
        let tail = |size| { let out = run(ReverbDown, 0.5, [size, -1.0], burst); [2, 4].map(|b| level(&out[b * BEAT..(b + 1) * BEAT])) };
        let (small, large) = (tail(-1.0), tail(1.0));
        assert!(small[0] > 0.05 && small[1] < small[0] * 0.1, "{small:?}");
        assert!(large[1] > large[0] * 0.35, "{large:?}");
    }

    #[test]
    fn nothing_runs_away_or_clicks() {
        let song = |i: usize| tone(60.0)(i) + tone(440.0)(i);
        for scene in SCENES {
            for amount in [0.1, 0.5, 1.0] {
                for subs in [[-1.0, -1.0], [0.0, 0.0], [1.0, 1.0]] {
                    let out = run(scene, amount, subs, song);
                    let loudest = out.iter().fold(0.0f32, |a, v| a.max(v.abs()));
                    assert!(loudest < 4.0 && out.iter().all(|v| v.is_finite()), "{scene:?} {amount} {subs:?}: {loudest}");
                    if matches!(scene, Noise | CrushEcho) { continue }
                    let step = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                    assert!(step < 0.15, "{scene:?} {amount} {subs:?} jumps by {step}");
                }
            }
        }
    }

    #[test]
    fn switching_from_one_effect_to_another_does_not_click() {
        let mut fx = SceneFx::new(RATE, 20.0);
        let song = tone(100.0);
        let mut last = 0.0;
        for i in 0..5 * BEAT {
            let scene = Some([LowEcho, ReverbUp, HighEcho, SpiralDown, Echo][i / BEAT]);
            let now = Now { scene, amount: 0.7, subs: [0.0; 2], beat: i as f64 / BEAT as f64, beats_per_frame: 1.0 / BEAT as f64 };
            let out = song(i) + fx.process([song(i); 2], now).map_or(0.0, |c| c[0]);
            assert!((out - last).abs() < 0.08, "frame {i} jumps by {}", out - last);
            last = out;
        }
    }

    #[test]
    #[ignore = "measures speed, run with --release --nocapture"]
    fn leaves_most_of_the_time_to_others() {
        for scene in SCENES {
            let start = std::time::Instant::now();
            run(scene, 0.7, [0.3, 0.3], tone(900.0));
            println!("{scene:?}: {:.2}% of the time", start.elapsed().as_secs_f64() / 2.5 * 100.0);
        }
    }
}
