//! Hears where the beat is in the Master. The tempo comes from Link (see docs/adr/0003), so only
//! the position is unknown: every onset of the last bars is added up by its place within a beat.
//! Runs on the audio thread: it must not wait, allocate or print.

use std::f64::consts::TAU;

/// Places within a beat.
const PLACES: usize = 96;
/// Seconds per look at the loudness.
const STEP: f64 = 0.003;
/// In beats. An onset this old counts for about a third.
const MEMORY: f64 = 16.0;
/// Beats to hear before the first answer.
const ENOUGH: f64 = 8.0;
/// The places up to this far around the answer belong to it: a tenth of a beat.
const CLOSE: usize = 10;
/// How probable an answer must be.
const SURE: f32 = 0.9;
/// An onset is seen only once the loudness has risen: this many looks after Rekordbox's beat, in
/// the middle of 94 tracks.
const DELAY: f64 = 2.0;
/// Below this, the music is too quiet to hear a beat in.
const QUIET: f32 = 1e-5;

/// Below 150 Hz, from there to 2 kHz, and above.
const BANDS: usize = 3;
/// What an onset in each band says about the beat being at its place, and a quarter, half and
/// three quarters of a beat earlier. Fitted to Rekordbox's grids of 200 tracks. For
/// example, a hi-hat says little by itself, but one half a beat away supports the beat.
const WEIGHTS: [[f32; 4]; BANDS] = [[0.23, 1.11, 0.64, -0.26], [1.97, -0.23, -0.32, 0.68], [0.91, -1.20, 0.62, 0.20]];

/// Where the beat is, as a part of one of Link's beats.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub place: f32,
    /// For how many beats the answer has been the same.
    pub lasting: f32,
}

pub struct Listener {
    /// Low-pass filters at 150 Hz and 2 kHz, two stages each.
    filters: [[f32; 2]; 2],
    speeds: [f32; 2],
    energy: [f32; BANDS],
    frames: u32,
    frames_per_step: u32,
    /// The loudness of the last looks, to see it rise.
    before: [[f32; 4]; BANDS],
    onsets: [[f32; PLACES]; BANDS],
    listened: f64,
    last_beat: f64,
    heard: Option<Heard>,
}

impl Listener {
    pub fn new(rate: f64) -> Self {
        let speed = |hertz: f64| (1.0 - (-TAU * hertz / rate).exp()) as f32;
        Self {
            filters: [[0.0; 2]; 2], speeds: [speed(150.0), speed(2000.0)], energy: [0.0; BANDS], frames: 0,
            frames_per_step: (STEP * rate) as u32, before: [[0.0; 4]; BANDS], onsets: [[0.0; PLACES]; BANDS],
            listened: 0.0, last_beat: 0.0, heard: None,
        }
    }

    /// Takes one frame at a beat of Link's. Returns the new answer once per beat, `None` in it
    /// while unsure.
    pub fn hear(&mut self, [left, right]: [f32; 2], beat: f64) -> Option<Option<Heard>> {
        let sound = (left + right) / 2.0;
        let below = [0, 1].map(|i| {
            let [first, second] = &mut self.filters[i];
            *first += (sound - *first) * self.speeds[i];
            *second += (*first - *second) * self.speeds[i];
            *second
        });
        for (energy, band) in self.energy.iter_mut().zip([below[0], below[1] - below[0], sound - below[1]]) { *energy += band * band }
        self.frames += 1;
        if self.frames < self.frames_per_step { return None }

        let passed = beat - self.last_beat;
        if !(0.0..0.5).contains(&passed) {
            // Link jumped, so everything heard so far was at other places.
            (self.onsets, self.listened, self.heard) = ([[0.0; PLACES]; BANDS], 0.0, None);
        }
        let passed = passed.clamp(0.0, 0.5);
        let kept = (-passed / MEMORY).exp() as f32;
        let place = (beat.rem_euclid(1.0) * PLACES as f64) as usize % PLACES;
        for band in 0..BANDS {
            let loudness = (std::mem::take(&mut self.energy[band]) / self.frames as f32).sqrt();
            let before = &mut self.before[band];
            let rise = (loudness - before.iter().sum::<f32>() / before.len() as f32).max(0.0);
            before.rotate_left(1);
            before[3] = loudness;
            for onsets in &mut self.onsets[band] { *onsets *= kept }
            self.onsets[band][place] += rise;
        }
        self.frames = 0;
        self.listened += passed;
        let new_beat = beat.floor() != self.last_beat.floor();
        self.last_beat = beat;
        if !new_beat { return None }
        self.heard = self.answer(passed);
        Some(self.heard)
    }

    fn answer(&self, beats_per_step: f64) -> Option<Heard> {
        let mean = self.onsets.map(|band| band.iter().sum::<f32>() / PLACES as f32);
        if self.listened < ENOUGH || mean.iter().sum::<f32>() < QUIET { return None }
        let mut scores = [0.0f32; PLACES];
        for band in 0..BANDS {
            let smooth: [f32; PLACES] = std::array::from_fn(|place| {
                let near = |off: usize| self.onsets[band][(place + PLACES + off - 5) % PLACES] * (6 - off.abs_diff(5)) as f32;
                (0..=10).map(near).sum::<f32>() / 6.0 / mean[band].max(QUIET / 10.0)
            });
            for (place, score) in scores.iter_mut().enumerate() {
                for (quarter, weight) in WEIGHTS[band].iter().enumerate() { *score += weight * smooth[(place + quarter * PLACES / 4) % PLACES] }
            }
        }
        let best = (0..PLACES).max_by(|a, b| scores[*a].total_cmp(&scores[*b]))?;
        let chances = scores.map(|score| (score - scores[best]).exp());
        let close: f32 = (0..=2 * CLOSE).map(|off| chances[(best + PLACES + off - CLOSE) % PLACES]).sum();
        if close / chances.iter().sum::<f32>() < SURE { return None }
        let place = ((best as f64 + 0.5) / PLACES as f64 - DELAY * beats_per_step).rem_euclid(1.0) as f32;
        // The music may be a little faster or slower than Link, so the answer may move slowly.
        let same = self.heard.filter(|heard| within_half((heard.place - place) as f64).abs() < CLOSE as f64 / 2.0 / PLACES as f64);
        Some(Heard { place, lasting: same.map_or(0.0, |heard| heard.lasting + 1.0) })
    }
}

/// The shortest way to the same place in a beat, from -0.5 to 0.5.
pub fn within_half(beats: f64) -> f64 {
    beats - (beats + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    const TEMPO: f64 = 125.0;

    /// Plays `seconds` of drums with a kick on every beat, `late` beats after Link's, and a hi-hat between.
    fn listen(listener: &mut Listener, from: f64, seconds: f64, late: f64, volume: f32) -> Option<Heard> {
        let mut answer = None;
        for i in 0..(seconds * RATE) as usize {
            let beat = from + i as f64 / RATE * TEMPO / 60.0;
            let since = |place: f64| (beat - late - place).rem_euclid(1.0) * 60.0 / TEMPO;
            let kick = (since(0.0) * 55.0 * TAU).sin() * (-since(0.0) * 12.0).exp() + (since(0.0) * 700.0 * TAU).sin() * (-since(0.0) * 150.0).exp() * 0.4;
            let hat = (since(0.5) * 9000.0 * TAU).sin() * (-since(0.5) * 40.0).exp() * 0.3;
            let sound = (kick + hat) as f32 * volume;
            if let Some(new) = listener.hear([sound; 2], beat) { answer = new }
        }
        answer
    }

    #[test]
    fn it_hears_the_kick_and_not_the_hi_hat() {
        for late in [0.0, 0.2, 0.5, 0.77] {
            let heard = listen(&mut Listener::new(RATE), 100.0, 12.0, late, 0.5).expect("sure");
            assert!(within_half(heard.place as f64 - late).abs() < 0.02, "{late}: {heard:?}");
            assert!(heard.lasting > 8.0);
        }
    }

    #[test]
    fn it_admits_when_it_hears_no_beat() {
        assert_eq!(listen(&mut Listener::new(RATE), 100.0, 12.0, 0.0, 0.0), None);
        assert_eq!(listen(&mut Listener::new(RATE), 100.0, 2.0, 0.0, 0.5), None);
        let mut listener = Listener::new(RATE);
        listen(&mut listener, 100.0, 12.0, 0.0, 0.5);
        // Link jumped by a third of a beat, so what was heard before no longer counts.
        assert_eq!(listen(&mut listener, 200.3, 2.0, 0.3, 0.5), None);
    }
}
