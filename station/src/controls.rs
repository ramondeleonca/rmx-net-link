//! The state of the Panel. The Station owns it, so that every Panel shows the same.

use crate::{
    engine::{Roll, Rolled, Settings, ZONES},
    isolate::EFFECTS,
    scene::SCENES,
    sounds::{BANKS, BUTTONS},
};
use serde::Serialize;
use serde_json::Value;

/// Taps further apart than this start a new count.
const TAP_PAUSE: i64 = 2_000_000;
/// How much the Level knob amplifies at its end.
const FULL_LEVEL: f64 = 1.6;
const TAPS_NEEDED: usize = 4;
const TAPS_KEPT: usize = 9;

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
    /// Whether effects apply to the track.
    pub fx_input: bool,
    /// Whether effects apply to what the X-PAD section plays.
    pub fx_xpad: bool,
    /// A Panel disappeared while its finger was on the X-PAD, and the Roll goes on.
    pub lost: bool,
    /// The Panel whose finger is on the X-PAD.
    #[serde(skip)]
    touched: Option<u64>,
    #[serde(skip)]
    taps: Vec<i64>,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            level: 0.5, isolate: None, low: 0.0, mid: 0.0, high: 0.0, scene: None, amount: 0.0, sub1: 0.0, sub2: 0.0, fx_input: true, fx_xpad: true, pitch: 0.0, quantize: true, quantize_hits: false, hold: true, bank: 0, rolled: None,
            zone: None, nudge: 0.0, tapped: None, lost: false, touched: None, taps: vec![],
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
                return Ok(Some(self.sound(button)));
            }
            Some("pad") => {
                let zone = optional_index(&message["zone"], ZONES.len())?;
                // Touching the zone that Hold keeps going stops it.
                let held = self.hold && self.touched.is_none() && zone == self.zone;
                self.touched = zone.map(|_| panel);
                if held { self.zone = None } else if zone.is_some() || !self.hold { self.zone = zone }
                self.lost = false;
            }
            Some("stop") => (self.zone, self.touched, self.lost) = (None, None, false),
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
            "fx_input" => self.fx_input = switch()?,
            "fx_xpad" => self.fx_xpad = switch()?,
            "nudge" => self.nudge = number(-100.0, 100.0)?,
            "quantize" => self.quantize = switch()?,
            "quantize_hits" => self.quantize_hits = switch()?,
            "hold" => {
                self.hold = switch()?;
                if !self.hold && self.touched.is_none() { self.zone = None }
            }
            "bank" => self.bank = index(value, BANKS + 1)?,
            "rolled" => self.rolled = optional_index(value, BUTTONS)?,
            "tapped" if value.is_null() => (self.tapped, self.taps) = (None, vec![]),
            _ => return Err(format!("cannot set {name}")),
        }
        Ok(())
    }

    fn tap(&mut self, now: i64) {
        if self.taps.last().is_some_and(|last| now - last > TAP_PAUSE) { self.taps.clear() }
        self.taps.push(now);
        if self.taps.len() > TAPS_KEPT { self.taps.remove(0); }
        let (first, count) = (self.taps[0], self.taps.len());
        if count >= TAPS_NEEDED && now > first {
            let tempo = (count - 1) as f64 * 60e6 / (now - first) as f64;
            self.tapped = Some(Tapped { tempo: tempo.clamp(40.0, 300.0), time: now });
        }
    }

    /// A Panel is gone. The sound goes on until the DJ decides.
    pub fn lose_panel(&mut self, panel: u64) {
        // Another Panel may have taken over the X-PAD since.
        if self.touched != Some(panel) { return }
        self.touched = None;
        self.lost = self.zone.is_some() && !self.hold;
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
            sources: [self.fx_input, self.fx_xpad],
            pitch: self.pitch,
            quantize: self.quantize,
            quantize_hits: self.quantize_hits,
            nudge: self.nudge * 1000.0,
            tapped: self.tapped.map(|t| (t.tempo, t.time)),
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
        assert_eq!(tap(9_000_000).unwrap().time, 1_500_000);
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
