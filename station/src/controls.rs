//! The state of the Panel. The Station owns it, so that every Panel shows the same.

use crate::{
    engine::{Looped, Roll, Rolled, Settings, ZONES},
    isolate::EFFECTS,
    listen::{Heard, within_half},
    release::RELEASES,
    scene::SCENES,
    sounds::{BANKS, BUTTONS, SOUNDS},
};
use serde::Serialize;
use serde_json::Value;

/// Taps further apart than this start a new count. A beat at 60 BPM, the slowest that can be tapped.
const TAP_PAUSE: i64 = 1_000_000;
/// How much the Level knob amplifies at its end.
const FULL_LEVEL: f64 = 1.6;
const TAPS_NEEDED: usize = 4;
pub const BEATS_PER_BAR: f64 = 4.0;
/// About 60 ms at 125 BPM.
const CLOSE_TO_A_BEAT: f64 = 0.125;
const TAPS_KEPT: usize = 9;
/// In beats. The Grid follows the beat it hears this fast, so that nobody hears it slide.
const SLIDE: f64 = 0.02;
/// A smaller difference, 5 ms at 125 BPM, is not worth a move.
const SAME_BEAT: f64 = 0.01;
/// Further away, only an answer that lasts is believed.
const FAR: f64 = 0.15;
/// And this far away, it may as well be the off-beat that was heard. In one of ten dance tracks it
/// is, which would spoil the Grid for decks that follow Link. So the DJ has to decide.
const NEAR_HALF: f64 = 0.35;
const LASTING: f32 = 16.0;

/// A tapped Grid that replaces Link's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Tapped {
    pub tempo: f64,
    /// When one of its beats was.
    pub time: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Controls {
    /// 0 to 1. The center is the normal level.
    pub level: f64,
    /// Semitones, -12 to 12.
    pub pitch: f64,
    pub quantize: bool,
    pub quantize_hits: bool,
    pub hold: bool,
    /// 0 for the built-in drums, 1 to 4 for the DJ's Banks.
    pub bank: usize,
    /// The button whose Source the X-PAD rolls, or none for the track.
    pub rolled: Option<usize>,
    /// The X-PAD zone that is rolling.
    pub zone: Option<usize>,
    /// Milliseconds, -100 to 100. Later is positive.
    pub nudge: f64,
    pub tapped: Option<Tapped>,
    /// How many beats, at most half a bar, the DJ has moved the Grid away from Link's.
    pub aligned: Option<f64>,
    /// Whether the Grid follows the beat heard in the Master.
    pub listen: bool,
    /// How many beats that has moved the Grid away from Link's. It grows while the music is faster.
    pub heard: Option<f64>,
    /// The Isolate effect that is on: isolator, cut/add, trans/roll or gate/drive.
    pub isolate: Option<usize>,
    /// The Isolate knobs, -1 to 1.
    pub low: f64,
    pub mid: f64,
    pub high: f64,
    /// The Scene effect that is on, in the order of `SCENES`.
    pub scene: Option<usize>,
    /// The Scene wheel, 0 to 1.
    pub amount: f64,
    /// The Scene section's two knobs, -1 to 1.
    pub sub1: f64,
    pub sub2: f64,
    /// What the Release lever does, in the order of `RELEASES`.
    pub release_fx: usize,
    /// How far the lever is pulled, 0 to 1.
    pub release: f64,
    pub overdub: bool,
    /// Whether effects apply to the track.
    pub fx_input: bool,
    /// Whether effects apply to what the X-PAD section plays.
    pub fx_xpad: bool,
    /// A Panel disappeared while its finger was on the X-PAD or the lever, and the sound goes on.
    pub lost: bool,
    /// The Panel whose finger is on the X-PAD.
    #[serde(skip)]
    touched: Option<u64>,
    /// The Panel whose finger is on the lever.
    #[serde(skip)]
    pulled: Option<u64>,
    /// What the Overdub loop holds.
    #[serde(skip)]
    looped: [Looped; SOUNDS],
    #[serde(skip)]
    taps: Vec<i64>,
    /// The DJ has said where the beat is, so only small corrections are welcome.
    #[serde(skip)]
    beat_by_hand: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            level: 0.5, isolate: None, low: 0.0, mid: 0.0, high: 0.0, scene: None, amount: 0.0, sub1: 0.0, sub2: 0.0, release_fx: 0, release: 0.0, overdub: false, fx_input: true, fx_xpad: true, pitch: 0.0, quantize: true, quantize_hits: false, hold: true, bank: 0, rolled: None,
            zone: None, nudge: 0.0, tapped: None, aligned: None, listen: true, heard: None, beat_by_hand: false, lost: false, touched: None, pulled: None, looped: [Looped::No; SOUNDS], taps: vec![],
        }
    }
}

impl Controls {
    /// Follows one message from a Panel. Returns the sound to play now, if it is a Hit.
    pub fn follow(&mut self, message: &Value, panel: u64, now: i64) -> Result<Option<usize>, String> {
        match message["type"].as_str() {
            Some("hit") => {
                let button = index(&message["button"], BUTTONS)?;
                self.rolled = Some(button);
                let sound = self.sound(button);
                if self.overdub && self.looped[sound] == Looped::No { self.looped[sound] = Looped::Playing }
                return Ok(Some(sound));
            }
            Some("mute") => {
                let sound = self.sound(index(&message["button"], BUTTONS)?);
                self.looped[sound] = match self.looped[sound] {
                    Looped::No => Looped::No,
                    Looped::Playing => Looped::Muted,
                    Looped::Muted => Looped::Playing,
                };
            }
            Some("delete") => self.looped[self.sound(index(&message["button"], BUTTONS)?)] = Looped::No,
            Some("release") => {
                let depth = message["depth"].as_f64().ok_or("depth must be a number")?.clamp(0.0, 1.0);
                if depth > 0.0 { (self.release, self.pulled, self.lost) = (depth, Some(panel), false) } else { self.let_go() }
            }
            Some("pad") => {
                let zone = optional_index(&message["zone"], ZONES.len())?;
                // Touching the zone that Hold keeps going stops it.
                let held = self.hold && self.touched.is_none() && zone == self.zone;
                self.touched = zone.map(|_| panel);
                if held { self.zone = None } else if zone.is_some() || !self.hold { self.zone = zone }
                // It may be the lever that was lost.
                self.lost &= self.release > 0.0;
            }
            Some("stop") => {
                (self.zone, self.touched, self.lost) = (None, None, false);
                self.let_go();
            }
            Some("keep") => self.lost = false,
            Some("tap") => self.tap(now),
            Some("set") => {
                // Checked as a whole first, so a wrong value changes nothing.
                let mut next = self.clone();
                for (name, value) in message.as_object().into_iter().flatten().filter(|(name, _)| *name != "type") {
                    next.set(name, value)?;
                }
                *self = next;
            }
            _ => return Err("unknown message".into()),
        }
        Ok(None)
    }

    fn set(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let number = |low: f64, high: f64| value.as_f64().map(|v| v.clamp(low, high)).ok_or(format!("{name} must be a number"));
        let switch = || value.as_bool().ok_or(format!("{name} must be true or false"));
        match name {
            "level" => self.level = number(0.0, 1.0)?,
            "pitch" => self.pitch = number(-12.0, 12.0)?,
            "low" => self.low = number(-1.0, 1.0)?,
            "mid" => self.mid = number(-1.0, 1.0)?,
            "high" => self.high = number(-1.0, 1.0)?,
            "isolate" => self.isolate = optional_index(value, EFFECTS.len())?,
            "scene" => self.scene = optional_index(value, SCENES.len())?,
            "amount" => self.amount = number(0.0, 1.0)?,
            "sub1" => self.sub1 = number(-1.0, 1.0)?,
            "sub2" => self.sub2 = number(-1.0, 1.0)?,
            "release_fx" => self.release_fx = index(value, RELEASES.len())?,
            "overdub" => {
                self.overdub = switch()?;
                if !self.overdub { self.looped = [Looped::No; SOUNDS] }
            }
            "fx_input" => self.fx_input = switch()?,
            "fx_xpad" => self.fx_xpad = switch()?,
            "nudge" => self.nudge = number(-100.0, 100.0)?,
            "quantize" => self.quantize = switch()?,
            "quantize_hits" => self.quantize_hits = switch()?,
            "hold" => {
                self.hold = switch()?;
                if !self.hold && self.touched.is_none() { self.end_roll() }
            }
            "bank" => self.bank = index(value, BANKS + 1)?,
            "rolled" => self.rolled = optional_index(value, BUTTONS)?,
            "tapped" if value.is_null() => {
                (self.tapped, self.aligned, self.taps) = (None, None, vec![]);
                self.link_jumped();
            }
            "listen" => {
                self.listen = switch()?;
                self.link_jumped();
            }
            _ => return Err(format!("cannot set {name}")),
        }
        Ok(())
    }

    /// The lever springs back, and leaves nothing but the clean track.
    fn let_go(&mut self) {
        self.pulled = None;
        if self.release == 0.0 { return }
        (self.release, self.isolate, self.scene) = (0.0, None, None);
        (self.zone, self.touched, self.lost) = (None, None, false);
        self.end_overdub();
    }

    fn end_roll(&mut self) {
        self.zone = None;
        // It may be the lever that was lost.
        self.lost &= self.release > 0.0;
    }

    /// The engine started over, and has neither the loop nor the music that a Roll would repeat.
    pub fn sound_restarted(&mut self) {
        self.end_roll();
        self.end_overdub();
    }

    /// Ends Overdub and deletes its loop.
    fn end_overdub(&mut self) {
        (self.overdub, self.looped) = (false, [Looped::No; SOUNDS]);
    }

    /// What the loop holds for the buttons of the current Bank.
    pub fn loop_names(&self) -> [Option<&'static str>; BUTTONS] {
        std::array::from_fn(|button| match self.looped[self.sound(button)] {
            Looped::No => None,
            Looped::Playing => Some("playing"),
            Looped::Muted => Some("muted"),
        })
    }

    /// Whether this Panel's finger is on something that ends when it lifts.
    pub fn is_held_by(&self, panel: u64) -> bool {
        self.touched == Some(panel) || self.pulled == Some(panel)
    }

    fn tap(&mut self, now: i64) {
        if self.taps.last().is_some_and(|last| now - last > TAP_PAUSE) { self.taps.clear() }
        self.taps.push(now);
        if self.taps.len() > TAPS_KEPT { self.taps.remove(0); }
        let (first, count) = (self.taps[0], self.taps.len());
        if count >= TAPS_NEEDED && now > first {
            let tempo = (count - 1) as f64 * 60e6 / (now - first) as f64;
            (self.tapped, self.aligned) = (Some(Tapped { tempo: tempo.clamp(60.0, 300.0), time: now }), None);
        }
    }

    /// Makes this moment the first beat of a bar and leaves the tempo alone. `link_beat` is Link's.
    pub fn start_bar(&mut self, now: i64, link_beat: f64, link_tempo: f64) {
        let (tempo, beat) = match self.tapped {
            Some(Tapped { tempo, time }) => (tempo, (now - time) as f64 * tempo / 60e6),
            None => (link_tempo, link_beat + self.moved()),
        };
        let within_bar = |beats: f64| beats - (beats / BEATS_PER_BAR + 0.5).floor() * BEATS_PER_BAR;
        let off = within_bar(beat - self.nudge * 1000.0 * tempo / 60e6);
        // A finger is less exact than the Grid. Close to a beat, only the count changes.
        let off = if (off - off.round()).abs() < CLOSE_TO_A_BEAT { off.round() } else { off };
        match &mut self.tapped {
            Some(tapped) => tapped.time += (off * 60e6 / tempo) as i64,
            None => {
                self.aligned = Some(within_bar(self.aligned.unwrap_or(0.0) - off));
                self.beat_by_hand |= off.fract() != 0.0;
            }
        }
    }

    /// How many beats the Grid is away from Link's.
    fn moved(&self) -> f64 {
        self.aligned.unwrap_or(0.0) + self.heard.unwrap_or(0.0)
    }

    /// Slides the Grid onto the beat heard in the Master. Called once per beat.
    pub fn hear(&mut self, beat: Heard) {
        if !self.listen { return }
        let off = within_half(-f64::from(beat.place) - self.moved());
        let before = self.heard.unwrap_or(0.0);
        if off.abs() > FAR {
            // A jump would be heard in what is repeating.
            let repeating = self.zone.is_some() || self.looped != [Looped::No; SOUNDS];
            if self.beat_by_hand || repeating || off.abs() > NEAR_HALF || beat.lasting < LASTING { return }
            self.heard = Some(within_half(before + off));
        } else if off.abs() > SAME_BEAT || self.heard.is_none() {
            // Not kept within half a beat, or following slightly faster music would end in a jump.
            self.heard = Some(before + off.clamp(-SLIDE, SLIDE));
        }
    }

    /// Whatever was heard belongs to Link's old beat.
    pub fn link_jumped(&mut self) {
        (self.heard, self.beat_by_hand) = (None, false);
    }

    /// A Panel is gone. The sound goes on until the DJ decides.
    pub fn lose_panel(&mut self, panel: u64) {
        // Another Panel may have taken over since.
        if self.touched == Some(panel) {
            self.touched = None;
            self.lost |= self.zone.is_some() && !self.hold;
        }
        if self.pulled == Some(panel) { (self.pulled, self.lost) = (None, true) }
    }

    fn sound(&self, button: usize) -> usize {
        self.bank * BUTTONS + button
    }

    pub fn settings(&self) -> Settings {
        Settings {
            level: (self.level * FULL_LEVEL) as f32,
            isolate: self.isolate.map(|effect| EFFECTS[effect]),
            knobs: [self.low, self.mid, self.high].map(|knob| knob as f32),
            scene: self.scene.map(|scene| SCENES[scene]),
            amount: self.amount as f32,
            subs: [self.sub1, self.sub2].map(|knob| knob as f32),
            release: RELEASES[self.release_fx],
            pulled: self.release,
            looped: self.overdub.then_some(self.looped),
            sources: [self.fx_input, self.fx_xpad],
            pitch: self.pitch,
            quantize: self.quantize,
            quantize_hits: self.quantize_hits,
            nudge: self.nudge * 1000.0,
            tapped: self.tapped.map(|t| (t.tempo, t.time)),
            aligned: self.moved(),
            roll: self.zone.map(|zone| Roll {
                beats: ZONES[zone],
                of: self.rolled.map_or(Rolled::Track, |button| Rolled::Sound(self.sound(button))),
            }),
        }
    }
}

fn index(value: &Value, count: usize) -> Result<usize, String> {
    value.as_u64().map(|v| v as usize).filter(|v| *v < count).ok_or(format!("expected a whole number below {count}"))
}

fn optional_index(value: &Value, count: usize) -> Result<Option<usize>, String> {
    if value.is_null() { Ok(None) } else { index(value, count).map(Some) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn after(messages: &[Value]) -> Controls {
        let mut controls = Controls::default();
        for message in messages { controls.follow(message, 1, 0).unwrap(); }
        controls
    }

    #[test]
    fn hold_keeps_the_roll_until_it_is_switched_off() {
        let touch = json!({"type": "pad", "zone": 2});
        let lift = json!({"type": "pad", "zone": null});
        let hold = |on: bool| json!({"type": "set", "hold": on});
        assert_eq!(after(&[hold(false), touch.clone(), lift.clone()]).zone, None);
        assert_eq!(after(&[touch.clone(), lift.clone()]).zone, Some(2));
        assert_eq!(after(&[touch.clone(), lift.clone(), touch.clone(), lift.clone()]).zone, None);
        assert_eq!(after(&[touch.clone(), lift.clone(), json!({"type": "pad", "zone": 1}), lift.clone()]).zone, Some(1));
        assert_eq!(after(&[hold(true), touch.clone(), lift, hold(false)]).zone, None);
        assert_eq!(after(&[hold(true), touch, hold(false)]).zone, Some(2));
    }

    #[test]
    fn a_lost_panel_keeps_the_roll_and_asks() {
        let mut controls = after(&[json!({"type": "set", "hold": false}), json!({"type": "pad", "zone": 1})]);
        controls.lose_panel(2);
        assert!(!controls.lost);
        controls.lose_panel(1);
        assert!(controls.lost && controls.zone == Some(1));
        controls.follow(&json!({"type": "keep"}), 1, 0).unwrap();
        assert!(!controls.lost && controls.zone == Some(1));
        controls.follow(&json!({"type": "stop"}), 1, 0).unwrap();
        assert_eq!(controls.zone, None);
    }

    #[test]
    fn letting_go_of_the_lever_leaves_the_clean_track() {
        let pull = |depth: f64| json!({"type": "release", "depth": depth});
        let effects = json!({"type": "set", "isolate": 1, "scene": 2, "amount": 0.7, "overdub": true});
        let mut controls = after(&[effects, json!({"type": "hit", "button": 0}), json!({"type": "pad", "zone": 1}), pull(0.4)]);
        assert!(controls.settings().pulled == 0.4 && controls.scene == Some(2) && controls.is_held_by(1));
        // A lost lever stays pulled until someone decides.
        controls.lose_panel(1);
        assert!(controls.lost && controls.release == 0.4);
        controls.follow(&json!({"type": "stop"}), 2, 0).unwrap();
        let clean = Controls { rolled: Some(0), amount: 0.7, ..Controls::default() };
        assert_eq!(controls, clean);
        // A lever that was at rest changes nothing.
        controls.follow(&json!({"type": "set", "scene": 1}), 1, 0).unwrap();
        controls.follow(&pull(0.0), 1, 0).unwrap();
        assert_eq!(controls.scene, Some(1));
    }

    #[test]
    fn overdub_keeps_track_of_each_sound() {
        let on = |on: bool| json!({"type": "set", "overdub": on});
        let to = |what: &str, button: usize| json!({"type": what, "button": button});
        assert_eq!(after(&[to("hit", 0), on(true), to("mute", 1)]).loop_names(), [None; 4]);
        let mut controls = after(&[on(true), to("hit", 0), to("hit", 1), to("hit", 2), to("mute", 1), to("delete", 2)]);
        assert_eq!(controls.loop_names(), [Some("playing"), Some("muted"), None, None]);
        controls.follow(&json!({"type": "set", "bank": 1}), 1, 0).unwrap();
        assert_eq!(controls.loop_names(), [None; 4]);
        for message in [on(false), on(true), json!({"type": "set", "bank": 0})] { controls.follow(&message, 1, 0).unwrap(); }
        assert_eq!(controls.loop_names(), [None; 4]);
    }

    #[test]
    fn a_roll_that_ended_is_not_lost() {
        for end in [|c: &mut Controls| for hold in [true, false] { c.set("hold", &json!(hold)).unwrap() }, Controls::sound_restarted] {
            let mut controls = after(&[json!({"type": "set", "hold": false}), json!({"type": "pad", "zone": 1})]);
            controls.lose_panel(1);
            assert!(controls.lost);
            end(&mut controls);
            assert!(!controls.lost && controls.zone.is_none());
        }
    }

    #[test]
    fn banks_change_what_the_buttons_play() {
        let mut controls = after(&[json!({"type": "set", "bank": 2})]);
        assert_eq!(controls.follow(&json!({"type": "hit", "button": 3}), 1, 0), Ok(Some(11)));
        controls.follow(&json!({"type": "pad", "zone": 0}), 1, 0).unwrap();
        assert_eq!(controls.settings().roll, Some(Roll { beats: 0.125, of: Rolled::Sound(11) }));
    }

    #[test]
    fn four_taps_set_the_tempo_and_a_pause_starts_over() {
        let mut controls = Controls::default();
        let mut tap = |time| { controls.follow(&json!({"type": "tap"}), 1, time).unwrap(); controls.tapped };
        assert_eq!([tap(0), tap(500_000), tap(1_000_000)], [None; 3]);
        assert_eq!(tap(1_500_000), Some(Tapped { tempo: 120.0, time: 1_500_000 }));
        // Too late to belong to the others, so it only starts a new count.
        assert_eq!(tap(2_600_000).unwrap().time, 1_500_000);
        assert_eq!([tap(3_000_000), tap(3_400_000)].map(|t| t.unwrap().tempo), [120.0; 2]);
        assert_eq!(tap(3_800_000), Some(Tapped { tempo: 150.0, time: 3_800_000 }));
    }

    #[test]
    fn the_first_beat_of_the_bar_moves_and_the_tempo_stays() {
        let mut controls = Controls::default();
        // 40 ms after Link's third beat of a bar: only the count changes.
        controls.start_bar(0, 10.08, 120.0);
        assert_eq!(controls.aligned, Some(-2.0));
        // Pressing it again on the same beat of the next bar changes nothing.
        controls.start_bar(0, 14.0, 120.0);
        assert_eq!(controls.aligned, Some(-2.0));
        // Between two beats, the beat moves too. The Nudge, 0.08 beats here, still counts.
        controls.nudge = 40.0;
        controls.start_bar(0, 14.38, 120.0);
        assert!((controls.aligned.unwrap() - 1.7).abs() < 1e-9, "{:?}", controls.aligned);
        controls.follow(&json!({"type": "set", "tapped": null, "nudge": 0}), 1, 0).unwrap();
        assert_eq!(controls.aligned, None);
        // A tapped tempo stays as well.
        for time in [0, 500_000, 1_000_000, 1_500_000] { controls.follow(&json!({"type": "tap"}), 1, time).unwrap(); }
        controls.start_bar(2_520_000, 0.0, 130.0);
        // One bar before the beat at 2.5 s, which is the same Grid.
        assert_eq!((controls.tapped, controls.aligned), (Some(Tapped { tempo: 120.0, time: 500_000 }), None));
    }

    #[test]
    fn the_grid_follows_the_beat_it_hears() {
        let heard = |place: f32, lasting: f32| Heard { place, lasting };
        let mut controls = Controls::default();
        // Close by, it slides there without a jump.
        controls.hear(heard(0.05, 0.0));
        assert_eq!(controls.heard, Some(-SLIDE));
        for _ in 0..5 { controls.hear(heard(0.05, 0.0)) }
        assert!((controls.heard.unwrap() + 0.05).abs() <= SAME_BEAT, "{:?}", controls.heard);
        // Slightly faster music is followed past half a beat.
        for i in 0..100 { controls.hear(heard((0.05 + f64::from(i) * 0.01).rem_euclid(1.0) as f32, 0.0)) }
        assert!((controls.heard.unwrap() + 1.04).abs() < 0.03, "{:?}", controls.heard);
        // Far away it has to last, and must not disturb a Roll. Half a beat away is never believed.
        controls.link_jumped();
        controls.hear(heard(0.75, 3.0));
        controls.hear(heard(0.5, 99.0));
        controls.zone = Some(1);
        controls.hear(heard(0.75, 20.0));
        assert_eq!(controls.heard, None);
        controls.zone = None;
        controls.hear(heard(0.75, 20.0));
        assert_eq!((controls.heard, controls.settings().aligned), (Some(0.25), 0.25));
        // The first beat of the bar keeps what was heard. Between two beats, the DJ's word counts.
        controls.start_bar(0, 9.75, 120.0);
        assert_eq!((controls.settings().aligned, controls.beat_by_hand), (-1.75, false));
        controls.start_bar(0, 10.05, 120.0);
        controls.hear(heard(0.75, 20.0));
        assert!((controls.settings().aligned - 1.95).abs() < 1e-9 && controls.beat_by_hand);
        // Off means Link's own beat, apart from what the DJ set.
        controls.follow(&json!({"type": "set", "listen": false, "tapped": null}), 1, 0).unwrap();
        controls.hear(heard(0.05, 0.0));
        assert_eq!(controls.settings().aligned, 0.0);
    }

    #[test]
    fn wrong_messages_change_nothing() {
        let mut controls = Controls::default();
        for message in [
            json!({"type": "hit", "button": 4}), json!({"type": "pad", "zone": 5}), json!({"type": "pad", "zone": -1}),
            json!({"type": "set", "level": 0.1, "hold": 3}), json!({"type": "set", "lost": true}), json!(null), json!([1]),
        ] {
            assert!(controls.follow(&message, 1, 0).is_err(), "{message}");
        }
        assert_eq!(controls, Controls::default());
        assert_eq!(after(&[json!({"type": "set", "level": 7})]).level, 1.0);
    }
}
