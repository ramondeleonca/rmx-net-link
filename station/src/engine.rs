//! Makes the sounds: Hits, Rolls and the limiter, mixed into the Master. No system calls, so it
//! can be tested without a sound card. `Engine::process` runs on the audio thread: it must not
//! wait, allocate or print.

use crate::{isolate::{Effect, Isolate, Now}, listen::{Heard, Listener}, release::{Release, ReleaseFx}, scene::{self, Scene, SceneFx}, sounds::{SOUNDS, Sound}};
use std::{
    sync::{Arc, Mutex, atomic::{AtomicU32, Ordering::Relaxed}},
};

/// Roll lengths of the X-PAD's zones, in beats.
pub const ZONES: [f64; 5] = [0.125, 0.25, 0.5, 1.0, 2.0];
/// Ableton Link goes no slower, so this bounds how much Master a Roll has to keep.
const SLOWEST_TEMPO: f64 = 20.0;
const VOICES: usize = 16;
/// Long enough to hide the click of a cut, short enough not to be heard as a fade.
const FADE_FRAMES: f64 = 96.0;
/// Per frame. A jump in a rolled track is gone after about 3 ms.
const STEP_DECAY: f32 = 0.97;
const CEILING: f32 = 0.98;
/// A slice quieter than this, 60 dB below full scale, holds nothing worth repeating.
const SILENCE: f32 = 0.001;
/// Hits that follow Quantize wait for the next quarter of a beat.
const HIT_STEPS_PER_BEAT: f64 = 4.0;
/// The length of the Overdub loop, and how many Hits it holds.
const LOOP_BEATS: f64 = 4.0;
const LOOP_HITS: usize = 256;

/// What the Overdub loop does with one sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Looped {
    No,
    Playing,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rolled {
    Track,
    Sound(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roll {
    pub beats: f64,
    pub of: Rolled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub level: f32,
    /// Semitones.
    pub pitch: f64,
    pub quantize: bool,
    pub quantize_hits: bool,
    /// Moves the Grid later, in microseconds.
    pub nudge: f64,
    /// A tapped Grid that replaces Link's: its tempo and the time of one of its beats.
    pub tapped: Option<(f64, i64)>,
    /// Moves the beat of Link's Grid, in beats: what the DJ set and what the Station heard.
    pub aligned: f64,
    pub roll: Option<Roll>,
    /// The Overdub loop, or none while Overdub is off.
    pub looped: Option<[Looped; SOUNDS]>,
    pub isolate: Option<Effect>,
    /// The Isolate knobs for low, mid and high, -1 to 1.
    pub knobs: [f32; 3],
    pub scene: Option<Scene>,
    /// The Scene wheel, 0 to 1.
    pub amount: f32,
    /// The Scene section's two knobs, -1 to 1.
    pub subs: [f32; 2],
    pub release: Release,
    /// How far the Release lever is pulled, 0 to 1.
    pub pulled: f64,
    /// Whether effects apply to the track, and to what the X-PAD section plays.
    pub sources: [bool; 2],
}

/// What the controls hand to the audio thread.
pub struct Shared {
    pub settings: Mutex<Settings>,
    pub hits: [AtomicU32; SOUNDS],
    /// The loudest sample of the Master since the last look, before and after our sounds, as bits.
    pub peaks: [AtomicU32; 2],
    /// A new answer about where the beat is, until somebody takes it.
    pub heard: Mutex<Option<Option<Heard>>>,
}

impl Shared {
    pub fn new(settings: Settings) -> Self {
        Self { settings: Mutex::new(settings), hits: [const { AtomicU32::new(0) }; SOUNDS], peaks: [const { AtomicU32::new(0) }; 2], heard: Mutex::new(None) }
    }
}

/// When the first frame of a block belongs to the music, and where Link is at that moment.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub time: i64,
    pub beat: f64,
    pub tempo: f64,
}

#[derive(Clone, Copy)]
struct Voice {
    sound: usize,
    position: f64,
    /// Frames left before a cut-off voice is silent. Infinite while it plays on.
    ending: f64,
}

/// Repeats a slice of a sound. The first pass is the live sound itself.
pub struct Roller {
    pub rolling: bool,
    /// How much of the sound is replaced by the slice, from 0 to 1.
    pub replaced: f64,
    past: Vec<[f32; 2]>,
    past_end: usize,
    audio: Vec<[f32; 2]>,
    recorded: usize,
    /// The loudest sample of the slice. Repeating silence would only mute the music.
    loudest: f32,
    beats: f64,
    /// Beats since the start of the slice, so that repeats stay on the Grid when the tempo or the
    /// length changes.
    elapsed: f64,
    /// The next frame to play, once the first pass is over.
    position: f64,
    /// The next frame does not follow on from the last one, and `step` has to hide the click.
    jumped: bool,
    last: [f32; 2],
    step: [f32; 2],
}

impl Roller {
    pub fn new(longest: usize) -> Self {
        Self {
            rolling: false, replaced: 0.0, past: vec![[0.0; 2]; longest], past_end: 0, audio: vec![[0.0; 2]; longest],
            recorded: 0, loudest: 0.0, beats: 1.0, elapsed: 0.0, position: 0.0, jumped: false, last: [0.0; 2], step: [0.0; 2],
        }
    }

    /// Starts from the last Grid line, so that the repeats fall on the Grid, or from right now.
    pub fn start(&mut self, beats: f64, beat: f64, on_grid: bool, beats_per_frame: f64) {
        let since = if on_grid { beat.rem_euclid(beats) / beats_per_frame } else { 0.0 };
        let known = (since.round() as usize).min(self.past.len());
        for i in 0..known {
            self.audio[i] = self.past[(self.past_end + self.past.len() - known + i) % self.past.len()];
        }
        self.recorded = known;
        self.beats = beats;
        self.elapsed = known as f64 * beats_per_frame;
        self.position = self.elapsed % beats / beats_per_frame;
        (self.jumped, self.step) = (false, [0.0; 2]);
        self.loudest = peak(&self.audio[..known]);
    }

    pub fn resize(&mut self, beats: f64, beats_per_frame: f64) {
        self.beats = beats;
        self.position = self.elapsed % beats / beats_per_frame;
        self.jumped = true;
        self.loudest = peak(&self.audio[..self.recorded.min((beats / beats_per_frame) as usize)]);
    }

    /// Keeps the recent sound, and returns the slice while it is heard.
    pub fn process(&mut self, live: [f32; 2], speed: f64, beats_per_frame: f64) -> Option<[f32; 2]> {
        self.past[self.past_end] = live;
        self.past_end = (self.past_end + 1) % self.past.len();
        self.replaced = (self.replaced + if self.rolling { 1.0 } else { -1.0 } / FADE_FRAMES).clamp(0.0, 1.0);
        if self.replaced == 0.0 { return None }

        if self.recorded < self.audio.len() {
            self.audio[self.recorded] = live;
            self.recorded += 1;
        }
        let mut audio = live;
        if self.elapsed < self.beats {
            self.loudest = self.loudest.max(peak(&[live]));
        } else if self.loudest > SILENCE {
            // A raised pitch reaches the end early, and starts over.
            if self.position >= self.beats / beats_per_frame { (self.position, self.jumped) = (0.0, true) }
            audio = between(&self.audio[..self.recorded], self.position);
            self.position += speed;
        }
        if std::mem::take(&mut self.jumped) { self.step = [0, 1].map(|c| self.last[c] - audio[c]) }
        let audio = [0, 1].map(|c| audio[c] + self.step[c]);
        self.step = self.step.map(|v| v * STEP_DECAY);
        self.last = audio;

        let before = (self.elapsed / self.beats).floor();
        self.elapsed += beats_per_frame;
        if (self.elapsed / self.beats).floor() != before {
            self.position = self.elapsed % self.beats / beats_per_frame;
            self.jumped = true;
        }
        Some(audio)
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    sounds: Arc<Vec<Sound>>,
    settings: Settings,
    rate: f64,
    voices: [Option<Voice>; VOICES],
    waiting_hits: [bool; SOUNDS],
    hit_step: f64,
    /// The beat of the next repeat, while a Sound is rolled.
    next_repeat: f64,
    /// The Overdub loop: each sound with the beat of its next Hit.
    loop_hits: Vec<(usize, f64)>,
    roller: Roller,
    isolate: Isolate,
    scene: SceneFx,
    release: ReleaseFx,
    listener: Listener,
    /// The FX sources, without the jumps of their switches.
    sources: [f32; 2],
    loudest: f32,
}

impl Engine {
    pub fn new(shared: Arc<Shared>, sounds: Arc<Vec<Sound>>, rate: f64) -> Self {
        for hits in &shared.hits { hits.store(0, Relaxed) }
        let settings = Settings { roll: None, ..*shared.settings.lock().unwrap() };
        let longest = (ZONES[4] * 60.0 / SLOWEST_TEMPO * rate) as usize + 2;
        Self {
            shared, sounds, settings, rate,
            voices: [None; VOICES], waiting_hits: [false; SOUNDS], hit_step: 0.0, next_repeat: 0.0, loop_hits: Vec::with_capacity(LOOP_HITS),
            roller: Roller::new(longest), isolate: Isolate::new(rate, SLOWEST_TEMPO), scene: SceneFx::new(rate, SLOWEST_TEMPO),
            release: ReleaseFx::new(rate, SLOWEST_TEMPO), listener: Listener::new(rate), sources: [0.0; 2], loudest: 0.0,
        }
    }

    /// Mixes into the first two channels, the Master, and leaves the others, the Cue, alone.
    pub fn process(&mut self, audio: &mut [f32], channels: usize, clock: Clock) {
        if channels < 2 { return }
        // If the controls are being changed right now, their new values arrive one block later.
        let settings = self.shared.settings.try_lock().map_or(self.settings, |s| *s);
        let (tempo, beat) = match settings.tapped {
            Some((tempo, time)) => (tempo, (clock.time - time) as f64 * tempo / 60e6),
            None => (clock.tempo, clock.beat + settings.aligned),
        };
        let tempo = tempo.max(SLOWEST_TEMPO);
        let beat = beat - settings.nudge * tempo / 60e6;
        let beats_per_frame = tempo / 60.0 / self.rate;

        if self.settings.pulled > 0.0 && settings.pulled == 0.0 {
            // Letting go of the lever leaves nothing but the clean track.
            for voice in self.voices.iter_mut().flatten() { voice.ending = voice.ending.min(FADE_FRAMES) }
            self.waiting_hits = [false; SOUNDS];
        }
        self.change_loop(settings, beat);
        self.change_roll(settings, beat, beats_per_frame);
        for sound in 0..SOUNDS {
            if self.shared.hits[sound].swap(0, Relaxed) > 0 {
                if settings.quantize && settings.quantize_hits { self.waiting_hits[sound] = true } else { self.hit(sound, beat) }
            }
        }

        let mut peaks = [0.0f32; 2];
        let speed = (settings.pitch / 12.0).exp2();
        for (i, frame) in audio.chunks_exact_mut(channels).enumerate() {
            let beat = beat + i as f64 * beats_per_frame;
            let live = [frame[0], frame[1]];
            // If the last answer is being taken right now, the next one comes a beat later.
            if let Some(heard) = self.listener.hear(live, clock.beat + i as f64 * clock.tempo / 60.0 / self.rate)
                && let Ok(mut shared) = self.shared.heard.try_lock()
            {
                *shared = Some(heard);
            }
            self.start_what_is_due(beat);
            let track = self.roller.process(live, speed, beats_per_frame);
            let added = self.voices(speed);
            if let Some([left, right]) = self.mix(live, track, added, beat, beats_per_frame) {
                (frame[0], frame[1]) = (left, right);
            }
            peaks[0] = peaks[0].max(live[0].abs()).max(live[1].abs());
            peaks[1] = peaks[1].max(frame[0].abs()).max(frame[1].abs());
        }
        // The bits of positive floats sort like the floats.
        for (shared, peak) in self.shared.peaks.iter().zip(peaks) { shared.fetch_max(peak.to_bits(), Relaxed); }
    }

    fn change_loop(&mut self, settings: Settings, beat: f64) {
        let Some(looped) = settings.looped else { return self.loop_hits.clear() };
        if let Some(before) = self.settings.looped {
            for sound in (0..SOUNDS).filter(|s| before[*s] != Looped::No && looped[*s] == Looped::No) {
                self.loop_hits.retain(|(s, _)| *s != sound);
                self.waiting_hits[sound] = false;
            }
        }
        for (_, next) in &mut self.loop_hits {
            // The Grid jumped. A Nudge moves it less than this.
            if *next < beat - 0.5 || *next > beat + LOOP_BEATS + 0.5 { *next = beat + (*next - beat).rem_euclid(LOOP_BEATS) }
        }
    }

    fn change_roll(&mut self, settings: Settings, beat: f64, beats_per_frame: f64) {
        let before = std::mem::replace(&mut self.settings, settings);
        self.roller.rolling = settings.roll.is_some_and(|r| r.of == Rolled::Track);
        let Some(roll) = settings.roll else { return };
        let grid = |beats: f64| if settings.quantize { beats } else { 0.0 };
        match roll.of {
            Rolled::Track if before.roll.is_none_or(|b| b.of != Rolled::Track) =>
                self.roller.start(roll.beats, beat, settings.quantize, beats_per_frame),
            Rolled::Track if before.roll != settings.roll => self.roller.resize(roll.beats, beats_per_frame),
            Rolled::Track => {}
            Rolled::Sound(_) => {
                // Also catches jumps of the Grid, such as another Link program taking over.
                let lost = self.next_repeat < beat - 0.05 || self.next_repeat > beat + roll.beats + 0.001;
                if before.roll != settings.roll || lost {
                    self.next_repeat = if grid(roll.beats) > 0.0 { (beat / roll.beats).ceil() * roll.beats } else { beat };
                }
            }
        }
    }

    fn start_what_is_due(&mut self, beat: f64) {
        if let Some(Roll { beats, of: Rolled::Sound(sound) }) = self.settings.roll
            && beat >= self.next_repeat
        {
            self.play(sound);
            self.next_repeat += beats;
        }
        for i in 0..self.loop_hits.len() {
            let (sound, next) = self.loop_hits[i];
            if beat < next { continue }
            self.loop_hits[i].1 += LOOP_BEATS;
            if self.settings.looped.is_some_and(|looped| looped[sound] != Looped::Muted) { self.play(sound) }
        }
        let step = (beat * HIT_STEPS_PER_BEAT).floor();
        if step != self.hit_step {
            self.hit_step = step;
            for sound in 0..SOUNDS {
                if std::mem::take(&mut self.waiting_hits[sound]) { self.hit(sound, beat) }
            }
        }
    }

    /// Plays a sound for the DJ, and again in every round of the Overdub loop.
    fn hit(&mut self, sound: usize, beat: f64) {
        self.play(sound);
        if self.settings.looped.is_some() && self.loop_hits.len() < LOOP_HITS { self.loop_hits.push((sound, beat + LOOP_BEATS)) }
    }

    /// A Source cuts itself off, like one drum struck again.
    fn play(&mut self, sound: usize) {
        for voice in self.voices.iter_mut().flatten().filter(|v| v.sound == sound) {
            voice.ending = voice.ending.min(FADE_FRAMES);
        }
        let furthest = |v: &Option<Voice>| v.map_or(f64::INFINITY, |v| v.position);
        if let Some(voice) = self.voices.iter_mut().max_by(|a, b| furthest(a).total_cmp(&furthest(b))) {
            *voice = Some(Voice { sound, position: 0.0, ending: f64::INFINITY });
        }
    }

    fn voices(&mut self, speed: f64) -> Option<[f32; 2]> {
        let mut sum = None;
        for slot in &mut self.voices {
            let Some(voice) = slot else { continue };
            let sound = &self.sounds[voice.sound];
            if voice.ending <= 0.0 || voice.position >= sound.audio.len() as f64 {
                *slot = None;
                continue;
            }
            let gain = self.settings.level * (voice.ending / FADE_FRAMES).min(1.0) as f32;
            let [left, right] = between(&sound.audio, voice.position);
            let sum = sum.get_or_insert([0.0; 2]);
            sum[0] += left * gain;
            sum[1] += right * gain;
            voice.position += speed * sound.rate / self.rate;
            voice.ending -= 1.0;
        }
        sum
    }

    /// Returns nothing when we add nothing, so the Master stays exactly as it came.
    fn mix(&mut self, live: [f32; 2], track: Option<[f32; 2]>, added: Option<[f32; 2]>, beat: f64, beats_per_frame: f64) -> Option<[f32; 2]> {
        let replaced = self.roller.replaced as f32;
        let (rolled, sounds) = (track.unwrap_or(live), added.unwrap_or([0.0; 2]));
        let Settings { isolate: effect, knobs, sources, quantize, scene, amount, subs, release, pulled, .. } = self.settings;
        for (now, wanted) in self.sources.iter_mut().zip(sources) {
            *now = (*now + if wanted { 1.0 } else { -1.0 } / FADE_FRAMES as f32).clamp(0.0, 1.0);
        }
        let [input, xpad] = self.sources;
        let source = [0, 1].map(|c| live[c] * (1.0 - replaced) * input + (rolled[c] * replaced + sounds[c]) * xpad);
        // One section after the other, as on the hardware.
        let isolated = self.isolate.process(source, Now { effect, knobs, quantize, beat, beats_per_frame });
        let isolate = isolated.unwrap_or([0.0; 2]);
        let source = [0, 1].map(|c| source[c] + isolate[c]);
        let changed = self.scene.process(source, scene::Now { scene, amount, subs, beat, beats_per_frame });
        let scene = changed.unwrap_or([0.0; 2]);
        let mixed = [0, 1].map(|c| live[c] + (rolled[c] - live[c]) * replaced + sounds[c] + isolate[c] + scene[c]);
        // The lever is the way out, so it takes everything, whatever the FX sources are.
        let released = self.release.process(mixed, release, pulled, beats_per_frame);
        let effects = isolated.is_some() || changed.is_some() || released.is_some();

        self.loudest *= 1.0 - (5.0 / self.rate) as f32;
        if track.is_none() && added.is_none() && !effects && self.loudest <= CEILING { return None }
        let release = released.unwrap_or([0.0; 2]);
        let mixed = [0, 1].map(|c| mixed[c] + release[c]);
        if track.is_some() || added.is_some() || effects { self.loudest = self.loudest.max(mixed[0].abs()).max(mixed[1].abs()) }
        let gain = (CEILING / self.loudest.max(CEILING)).min(1.0);
        Some(mixed.map(|v| v * gain))
    }
}

fn peak(audio: &[[f32; 2]]) -> f32 {
    audio.iter().flatten().fold(0.0, |a, v| a.max(v.abs()))
}

/// The audio at a position between two frames.
fn between(audio: &[[f32; 2]], position: f64) -> [f32; 2] {
    let Some(&here) = audio.get(position as usize) else { return [0.0; 2] };
    let next = audio.get(position as usize + 1).copied().unwrap_or(here);
    let part = position.fract() as f32;
    [0, 1].map(|c| here[c] + (next[c] - here[c]) * part)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    /// 120 BPM: 24 000 frames per beat.
    const BEAT: usize = 24_000;

    fn settings() -> Settings {
        Settings { level: 1.0, pitch: 0.0, quantize: true, quantize_hits: false, nudge: 0.0, tapped: None, aligned: 0.0, roll: None, looped: None, isolate: None, knobs: [0.0; 3], scene: None, amount: 0.0, subs: [0.0; 2], release: Release::Brake, pulled: 0.0, sources: [true; 2] }
    }

    /// Sound 0 is one loud frame; the rest are silent.
    fn engine() -> Engine {
        let click = |level: f32| Sound { name: String::new(), rate: RATE, audio: vec![[level; 2], [0.0; 2]] };
        let sounds = (0..SOUNDS).map(|i| click(if i == 0 { 0.5 } else { 0.0 })).collect();
        Engine::new(Arc::new(Shared::new(settings())), Arc::new(sounds), RATE)
    }

    fn set(engine: &Engine, change: impl FnOnce(&mut Settings)) {
        change(&mut engine.shared.settings.lock().unwrap());
    }

    /// Runs from a frame of the song in 128-frame blocks with four channels, and returns the output.
    fn run(engine: &mut Engine, from: usize, frames: usize, song: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut out = vec![];
        for start in (from..from + frames).step_by(128) {
            let mut block: Vec<f32> = (start..start + 128).flat_map(|i| [song(i), song(i), 0.25, -0.25]).collect();
            let time = (start as f64 / RATE * 1e6) as i64;
            engine.process(&mut block, 4, Clock { time, beat: start as f64 / BEAT as f64, tempo: 120.0 });
            assert!(block.chunks(4).all(|f| f[2] == 0.25 && f[3] == -0.25), "the Cue changed");
            out.extend(block.chunks(4).map(|f| f[0]));
        }
        out
    }

    fn loud(out: &[f32]) -> Vec<usize> {
        out.iter().enumerate().filter(|(_, v)| **v > 0.1).map(|(i, _)| i).collect()
    }

    #[test]
    fn leaves_the_master_alone_when_idle_even_if_it_clips() {
        let song = |i: usize| (i as f32 * 0.01).sin() * 1.2;
        let out = run(&mut engine(), 0, 12_800, song);
        assert!(out.iter().enumerate().all(|(i, v)| *v == song(i)));
    }

    #[test]
    fn hits_play_at_once_or_on_the_next_step() {
        let mut engine = engine();
        engine.shared.hits[0].store(1, Relaxed);
        assert_eq!(loud(&run(&mut engine, 1280, 1280, |_| 0.0)), [0]);
        set(&engine, |s| s.quantize_hits = true);
        run(&mut engine, 2560, 128, |_| 0.0);
        engine.shared.hits[0].store(1, Relaxed);
        assert_eq!(loud(&run(&mut engine, 2688, 6400, |_| 0.0)), [6000 - 2688]);
    }

    #[test]
    fn sound_rolls_follow_the_grid_and_nudge() {
        for (nudge, first) in [(0.0, 6000), (10_000.0, 6480)] {
            let mut engine = engine();
            set(&engine, |s| { s.nudge = nudge; s.roll = Some(Roll { beats: 0.25, of: Rolled::Sound(0) }) });
            let hits = loud(&run(&mut engine, 1280, BEAT, |_| 0.0));
            let expected: Vec<usize> = (0..4).map(|n| first - 1280 + n * 6000).collect();
            assert!(hits.len() == 4 && hits.iter().zip(&expected).all(|(a, b)| a.abs_diff(*b) <= 1), "{hits:?} {expected:?}");
        }
    }

    #[test]
    fn a_tapped_grid_replaces_link() {
        let mut engine = engine();
        // 60 BPM with a beat at 0.1 s: half-beat repeats every 24 000 frames from frame 4800.
        set(&engine, |s| { s.tapped = Some((60.0, 100_000)); s.roll = Some(Roll { beats: 0.5, of: Rolled::Sound(0) }) });
        let hits = loud(&run(&mut engine, 0, 40_960, |_| 0.0));
        assert!(hits.len() == 2 && hits[0].abs_diff(4800) <= 1 && hits[1].abs_diff(28_800) <= 1, "{hits:?}");
    }

    #[test]
    fn track_rolls_repeat_from_the_last_grid_line_and_let_go() {
        let mut engine = engine();
        // Every frame of the song has its own value, so the output says which frame was played.
        let song = |i: usize| i as f32 / 1e6;
        run(&mut engine, 0, 12_800, song);
        set(&engine, |s| s.roll = Some(Roll { beats: 0.5, of: Rolled::Track }));
        // Half beats start at frame 12 000, so the slice is 12 000..24 000.
        let out = run(&mut engine, 12_800, 38_400, song);
        for (at, source) in [(13_000, 13_000), (23_000, 23_000), (30_000, 18_000), (42_000, 18_000)] {
            assert!((out[at - 12_800] - song(source)).abs() < 3e-6, "frame {at} played {}", out[at - 12_800] * 1e6);
        }
        // A shorter zone repeats the start of the same slice.
        set(&engine, |s| s.roll = Some(Roll { beats: 0.125, of: Rolled::Track }));
        let out = run(&mut engine, 51_200, 6400, song);
        assert!(out[200..].iter().all(|v| *v < song(15_001)));
        set(&engine, |s| s.roll = None);
        let out = run(&mut engine, 57_600, 1280, song);
        assert!(out[128..].iter().enumerate().all(|(i, v)| *v == song(57_728 + i)));
    }

    #[test]
    fn a_roll_held_from_silence_does_not_mute_the_music() {
        let mut engine = engine();
        run(&mut engine, 0, 12_800, |_| 0.0);
        for beats in [0.125, 0.5] {
            set(&engine, |s| s.roll = Some(Roll { beats, of: Rolled::Track }));
            run(&mut engine, 12_800, 25_600, |_| 0.0);
        }
        let out = run(&mut engine, 38_400, 25_600, |_| 0.5);
        assert!(out[1000..].iter().all(|v| (v - 0.5).abs() < 0.001));
    }

    #[test]
    fn track_rolls_do_not_click_at_any_pitch_or_change() {
        let mut engine = engine();
        let song = |i: usize| (i as f32 * 0.0132).sin() * 0.5;
        run(&mut engine, 0, 12_800, song);
        let mut last = song(12_799);
        let mut from = 12_800;
        for (beats, pitch) in [(0.5, 0.0), (0.5, 7.0), (0.125, 7.0), (0.25, -5.0), (0.5, 12.0)] {
            set(&engine, |s| { s.pitch = pitch; s.roll = Some(Roll { beats, of: Rolled::Track }) });
            for v in run(&mut engine, from, 25_600, song) {
                assert!((v - last).abs() < 0.05, "{beats} {pitch}: {last} to {v}");
                last = v;
            }
            from += 25_600;
        }
    }

    #[test]
    fn track_rolls_stay_on_the_grid_when_the_tempo_changes() {
        let mut engine = engine();
        // Two loud frames, 50 after beat 1, rolled for 16 beats at 120 BPM and then at 124.
        set(&engine, |s| s.roll = Some(Roll { beats: 0.5, of: Rolled::Track }));
        let (mut beat, mut near) = (1.0, vec![]);
        for block in 0..4000 {
            let tempo = if beat < 17.0 { 120.0 } else { 124.0 };
            if beat > 20.0 { set(&engine, |s| s.roll = Some(Roll { beats: 0.25, of: Rolled::Track })) }
            let mut audio = [0.0; 256];
            if block == 0 { audio[100..104].fill(0.5) }
            engine.process(&mut audio, 2, Clock { time: 0, beat, tempo });
            let step = tempo / 60.0 / RATE;
            near.extend((0..128).filter(|i| audio[i * 2] > 0.3).map(|i| {
                let beat = beat + (i as f64 - 50.0) * step;
                (beat * 4.0 - (beat * 4.0).round()).abs() / 4.0 / step
            }));
            beat += 128.0 * step;
        }
        assert!(near.len() > 40 && near.iter().all(|frames| *frames <= 2.0), "{} {near:?}", near.len());
    }

    #[test]
    fn a_long_roll_after_a_short_one_never_plays_the_future_or_silence() {
        let mut engine = engine();
        run(&mut engine, 0, 1280, |_| 0.5);
        set(&engine, |s| s.roll = Some(Roll { beats: 0.125, of: Rolled::Track }));
        run(&mut engine, 1280, 12_800, |_| 0.5);
        set(&engine, |s| s.roll = Some(Roll { beats: 2.0, of: Rolled::Track }));
        let out = run(&mut engine, 14_080, 3 * BEAT, |_| 0.5);
        let quiet = out.iter().filter(|v| **v < 0.4).count();
        assert!(quiet < 400, "{quiet} quiet frames");
    }

    #[test]
    fn isolate_applies_to_the_chosen_sources_and_lets_go() {
        // Whole waves in a quarter beat, so that the repeats join without a click.
        let bass = |i: usize| (i as f32 / 750.0 * std::f32::consts::TAU).sin() * 0.3;
        let loudest = |out: &[f32]| out.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        let mut engine = engine();
        set(&engine, |s| { s.isolate = Some(Effect::Isolator); s.knobs = [-1.0, 0.0, 0.0] });
        assert!(loudest(&run(&mut engine, 0, 12_800, bass)[6400..]) < 0.01);
        // A Roll of the track belongs to the X-PAD.
        set(&engine, |s| { s.sources = [false, true]; s.roll = Some(Roll { beats: 0.25, of: Rolled::Track }) });
        assert!(loudest(&run(&mut engine, 12_800, 12_800, bass)[6400..]) < 0.01);
        set(&engine, |s| s.roll = None);
        assert!(loudest(&run(&mut engine, 25_600, 12_800, bass)[6400..]) > 0.25);
        set(&engine, |s| s.isolate = None);
        let out = run(&mut engine, 38_400, 2560, bass);
        assert!(out[1280..].iter().enumerate().all(|(i, v)| *v == bass(39_680 + i)));
    }

    #[test]
    fn scene_follows_isolate_and_both_let_go() {
        // Isolate takes the bass out before Scene can repeat it.
        let bass = |i: usize| (i as f32 / 750.0 * std::f32::consts::TAU).sin() * 0.3;
        let mut engine = engine();
        set(&engine, |s| (s.isolate, s.knobs) = (Some(Effect::Isolator), [-1.0, 0.0, 0.0]));
        run(&mut engine, 0, 2 * BEAT, bass);
        set(&engine, |s| (s.scene, s.amount) = (Some(Scene::Echo), 1.0));
        let out = run(&mut engine, 2 * BEAT, 2 * BEAT, bass);
        assert!(out[BEAT..].iter().all(|v| v.abs() < 0.01));
        set(&engine, |s| s.isolate = None);
        let out = run(&mut engine, 4 * BEAT, 2 * BEAT, bass);
        assert!(out[BEAT..].iter().any(|v| v.abs() > 0.2) && out.iter().all(|v| v.abs() <= 1.0));
        set(&engine, |s| s.amount = 0.0);
        run(&mut engine, 6 * BEAT, 2 * BEAT, bass);
        let out = run(&mut engine, 8 * BEAT, 2560, bass);
        assert!(out.iter().enumerate().all(|(i, v)| *v == bass(8 * BEAT + i)));
    }

    #[test]
    fn an_aligned_beat_moves_the_grid() {
        let mut engine = engine();
        // The DJ tapped a tenth of a beat late.
        set(&engine, |s| { s.aligned = -0.1; s.roll = Some(Roll { beats: 1.0, of: Rolled::Sound(0) }) });
        let hits = loud(&run(&mut engine, 12_800, 2 * BEAT, |_| 0.0));
        assert!(hits.len() == 2 && hits[0].abs_diff(BEAT + 2400 - 12_800) <= 1, "{hits:?}");
    }

    #[test]
    fn overdub_repeats_hits_every_four_beats_until_they_are_muted_or_deleted() {
        let mut engine = engine();
        let mut looped = [Looped::No; SOUNDS];
        set(&engine, |s| s.looped = Some(looped));
        looped[0] = Looped::Playing;
        for at in [1280, 25_600] {
            set(&engine, |s| s.looped = Some(looped));
            engine.shared.hits[0].store(1, Relaxed);
            run(&mut engine, at, 128, |_| 0.0);
        }
        let mut from = 25_728;
        let mut round = |engine: &mut Engine| {
            let hits = loud(&run(engine, from, 4 * BEAT, |_| 0.0)).into_iter().map(|i| i + from).collect::<Vec<_>>();
            from += 4 * BEAT;
            hits
        };
        for n in 1..3 {
            let expected = [1280 + n * 4 * BEAT, 25_600 + n * 4 * BEAT];
            let hits = round(&mut engine);
            assert!(hits.len() == 2 && hits.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1), "{hits:?} {expected:?}");
        }
        for (state, count) in [(Looped::Muted, 0), (Looped::Playing, 2), (Looped::No, 0), (Looped::Playing, 0)] {
            looped[0] = state;
            set(&engine, |s| s.looped = Some(looped));
            assert_eq!(round(&mut engine).len(), count, "{state:?}");
        }
    }

    #[test]
    fn the_release_lever_takes_the_other_effects_with_it() {
        let song = |i: usize| (i as f32 / 240.0 * std::f32::consts::TAU).sin() * 0.3;
        let mut engine = engine();
        set(&engine, |s| (s.scene, s.amount, s.pulled) = (Some(Scene::Echo), 1.0, 1.0));
        run(&mut engine, 0, 2 * BEAT, song);
        let out = run(&mut engine, 2 * BEAT, 2560, song);
        assert!(out.iter().all(|v| v.abs() < 1e-5));
        set(&engine, |s| (s.scene, s.pulled) = (None, 0.0));
        run(&mut engine, 2 * BEAT + 2560, 2 * BEAT, song);
        let from = 4 * BEAT + 2560;
        assert!(run(&mut engine, from, 2560, song).iter().enumerate().all(|(i, v)| *v == song(from + i)));
    }

    #[test]
    fn the_release_lever_takes_everything_whatever_the_fx_sources_are() {
        let song = |i: usize| (i as f32 / 240.0 * std::f32::consts::TAU).sin() * 0.3;
        let long = |_| Sound { name: String::new(), rate: RATE, audio: vec![[0.4; 2]; 20 * BEAT] };
        let mut engine = Engine::new(Arc::new(Shared::new(settings())), Arc::new((0..SOUNDS).map(long).collect()), RATE);
        set(&engine, |s| s.sources = [false; 2]);
        engine.shared.hits[0].store(1, Relaxed);
        run(&mut engine, 0, 2560, song);
        set(&engine, |s| s.pulled = 1.0);
        run(&mut engine, 2560, BEAT, song);
        let from = (2560 + BEAT).next_multiple_of(128);
        assert!(run(&mut engine, from, 2560, song).iter().all(|v| v.abs() < 1e-5));
        // The long sample must not come back.
        set(&engine, |s| s.pulled = 0.0);
        run(&mut engine, from + 2560, 2560, song);
        assert!(run(&mut engine, from + 5120, 2560, song).iter().enumerate().all(|(i, v)| *v == song(from + 5120 + i)));
    }

    #[test]
    fn a_hit_deleted_before_it_plays_stays_out_of_the_loop() {
        let mut engine = engine();
        let looped = |first| { let mut all = [Looped::No; SOUNDS]; all[0] = first; Some(all) };
        set(&engine, |s| (s.quantize_hits, s.looped) = (true, looped(Looped::Playing)));
        engine.shared.hits[0].store(1, Relaxed);
        run(&mut engine, 1280, 128, |_| 0.0);
        set(&engine, |s| s.looped = looped(Looped::No));
        assert!(loud(&run(&mut engine, 1408, 9 * BEAT, |_| 0.0)).is_empty());
    }

    #[test]
    fn added_sound_never_clips() {
        let mut engine = engine();
        for _ in 0..20 {
            engine.shared.hits[0].store(1, Relaxed);
            assert!(run(&mut engine, 0, 128, |_| 0.95).iter().all(|v| v.abs() <= 1.0));
        }
        // The Master is untouched again once the limiter has let go.
        run(&mut engine, 0, 48_000, |_| 0.95);
        assert!(run(&mut engine, 48_000, 128, |_| 0.95).iter().all(|v| *v == 0.95));
    }
}
