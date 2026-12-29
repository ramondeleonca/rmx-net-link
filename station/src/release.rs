//! Release FX: a way out of the music while the lever is pulled. The sound itself disappears, and
//! only the effect is left. Pulling further ends it sooner. Runs on the audio thread.

use crate::scene::{Delay, blend};

type Frame = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Release {
    Brake,
    Echo,
    Spin,
}
pub const RELEASES: [Release; 3] = [Release::Brake, Release::Echo, Release::Spin];

/// How long the record takes to stop, in beats, with the lever barely and fully pulled.
const BRAKE_BEATS: [f64; 2] = [4.0, 0.5];
const SPIN_BEATS: [f64; 2] = [2.0, 0.5];
/// How fast a record spins back at first.
const SPIN_SPEED: f64 = 3.0;
/// A whole beat always has the kick in it. Half of one could catch and repeat silence.
const ECHO_BEATS: f64 = 1.0;
/// What is left of each echo in the next one.
const ECHO_KEPT: [f64; 2] = [0.8, 0.5];
/// The slowest spin looks back 5 beats: 3 beats of music, and the 2 it takes.
const LONGEST_BEATS: f64 = 5.5;

pub struct ReleaseFx {
    kind: Release,
    /// Stays the same effect until the lever is back.
    active: bool,
    wet: f32,
    fade: f32,
    past: Vec<Frame>,
    end: usize,
    /// How many frames ago the record's needle is, and its speed.
    back: f64,
    speed: f64,
    echo: Delay,
}

impl ReleaseFx {
    pub fn new(rate: f64, slowest_tempo: f64) -> Self {
        let beat = 60.0 / slowest_tempo * rate;
        Self {
            kind: Release::Brake, active: false, wet: 0.0, fade: (1.0 / (0.01 * rate)) as f32,
            past: vec![[0.0; 2]; (LONGEST_BEATS * beat) as usize], end: 0, back: 0.0, speed: 0.0,
            echo: Delay::new((ECHO_BEATS * beat) as usize + 2, rate),
        }
    }

    /// Returns what to add to the sound to apply the effect, or nothing while the lever rests.
    pub fn process(&mut self, sound: Frame, kind: Release, depth: f64, beats_per_frame: f64) -> Option<Frame> {
        self.past[self.end] = sound;
        self.end = (self.end + 1) % self.past.len();
        if depth <= 0.0 {
            self.active = false;
        } else if !self.active && self.wet == 0.0 {
            (self.active, self.kind, self.back) = (true, kind, 0.0);
            self.speed = if kind == Release::Spin { -SPIN_SPEED } else { 1.0 };
        }
        self.wet = (self.wet + if self.active { self.fade } else { -self.fade }).clamp(0.0, 1.0);

        let pulled = |[barely, fully]: [f64; 2]| barely + (fully - barely) * depth;
        let kept = if self.wet == 0.0 || self.kind != Release::Echo { 0.0 } else { pulled(ECHO_KEPT) as f32 };
        let wet = if self.kind == Release::Echo { self.wet } else { 0.0 };
        let echo = self.echo.process(ECHO_BEATS / beats_per_frame, |echo| blend(sound, echo.map(|v| v * kept), wet));
        if self.wet == 0.0 { return None }
        let out = match self.kind {
            Release::Echo => echo,
            Release::Brake => {
                self.speed = (self.speed - beats_per_frame / pulled(BRAKE_BEATS)).max(0.0);
                self.record()
            }
            Release::Spin => {
                self.speed = (self.speed + SPIN_SPEED * beats_per_frame / pulled(SPIN_BEATS)).min(0.0);
                self.record()
            }
        };
        Some([0, 1].map(|c| (out[c] - sound[c]) * self.wet))
    }

    /// The sound under the needle. A record that has stopped is silent.
    fn record(&mut self) -> Frame {
        if self.speed == 0.0 { return [0.0; 2] }
        self.back += 1.0 - self.speed;
        let length = self.past.len();
        let ago = |frames: usize| self.past[(self.end + 2 * length - 1 - frames.min(length - 1)) % length];
        let frame = blend(ago(self.back as usize), ago(self.back as usize + 1), self.back.fract() as f32);
        let gain = (self.speed.abs() * 20.0).min(1.0) as f32;
        frame.map(|v| v * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    /// 120 BPM.
    const BEAT: usize = 24_000;

    /// Pulls the lever from beat 4 to beat 8 of ten.
    fn run(kind: Release, depth: f64, sound: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut fx = ReleaseFx::new(RATE, 20.0);
        (0..10 * BEAT).map(|i| {
            let depth = if (4 * BEAT..8 * BEAT).contains(&i) { depth } else { 0.0 };
            let changed = fx.process([sound(i); 2], kind, depth, 1.0 / BEAT as f64);
            assert!((4 * BEAT..8 * BEAT + 480).contains(&i) || changed.is_none(), "changed frame {i} with the lever at rest");
            sound(i) + changed.map_or(0.0, |c| c[0])
        }).collect()
    }

    fn tone(i: usize) -> f32 {
        (i as f64 / RATE * 200.0 * std::f64::consts::TAU).sin() as f32 * 0.3
    }

    fn loudest(audio: &[f32]) -> f32 {
        audio.iter().fold(0.0, |a, v| a.max(v.abs()))
    }

    #[test]
    fn a_brake_slows_down_to_silence_sooner_when_pulled_further() {
        let crossings = |audio: &[f32]| audio.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        let out = run(Release::Brake, 1.0, tone);
        assert!(loudest(&out[4 * BEAT + BEAT / 2 + 10..8 * BEAT]) < 1e-6);
        // Half the speed on average, so half of the 50 waves of half a beat.
        assert!((23..=27).contains(&crossings(&out[4 * BEAT..4 * BEAT + BEAT / 2])));
        assert!(loudest(&run(Release::Brake, 0.01, tone)[7 * BEAT..7 * BEAT + 5000]) > 0.2);
    }

    #[test]
    fn echoes_fade_out_on_the_beat_without_the_music() {
        let clicks = |i: usize| if i % BEAT == BEAT / 4 { 0.8 } else { 0.0 };
        let out = run(Release::Echo, 0.0001, clicks);
        let heard: Vec<(usize, f32)> = out.iter().copied().enumerate().skip(4 * BEAT).take(4 * BEAT).filter(|(_, v)| *v > 0.1).collect();
        assert!(heard.len() == 4 && heard.iter().all(|(i, _)| i % BEAT == BEAT / 4), "{heard:?}");
        assert!(heard.windows(2).all(|w| w[1].1 < w[0].1), "{heard:?}");
    }

    #[test]
    fn a_spin_plays_backwards_and_stops() {
        // A soft sound and then a loud one come back the other way round.
        let bumps = |i: usize| if i == 4 * BEAT - 6000 { 0.4 } else if i.abs_diff(4 * BEAT - 3000) < 3 { 0.8 } else if i.abs_diff(4 * BEAT - 6000) < 3 { 0.4 } else { 0.0 };
        let out = run(Release::Spin, 0.0001, bumps);
        let first = |level: f32| out[4 * BEAT..].iter().position(|v| *v > level).unwrap();
        let loud = first(0.6);
        assert!((950..1100).contains(&loud), "{loud}");
        assert!(out[4 * BEAT + loud + 100..].iter().any(|v| *v > 0.2));
        assert!(loudest(&run(Release::Spin, 1.0, tone)[4 * BEAT + BEAT / 2 + 10..8 * BEAT]) < 1e-6);
    }

    #[test]
    fn nothing_clicks_or_gets_louder() {
        for kind in RELEASES {
            for depth in [0.01, 0.5, 1.0] {
                let out = run(kind, depth, tone);
                let step = out.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                assert!(step < 0.05 && loudest(&out) < 0.35, "{kind:?} {depth}: {step} {}", loudest(&out));
            }
        }
    }
}
