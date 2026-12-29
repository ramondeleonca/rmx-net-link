//! The Sources: four built-in drums, and the DJ's samples from the Bank folders.

use std::{f64::consts::TAU, path::Path};

/// The buttons that play a Source. A Bank takes over all of them.
pub const BUTTONS: usize = 4;
pub const BANKS: usize = 4;
/// The built-in drums, then the Slots of each Bank.
pub const SOUNDS: usize = BUTTONS * (1 + BANKS);
const LONGEST_SECONDS: usize = 30;
const DRUM_PEAK: f32 = 0.8;

pub struct Sound {
    /// Empty for an empty Slot.
    pub name: String,
    pub rate: f64,
    pub audio: Vec<[f32; 2]>,
}

/// Loads the DJ's own drums from `drums`, and the first four WAV files, by name, of the folders
/// `bank 1` to `bank 4`. Makes the folders if they are missing, so the DJ can see where samples go.
pub fn load(folder: &Path) -> Vec<Sound> {
    let mut sounds = drums();
    let mut kit: Vec<Sound> = files(&folder.join("drums")).collect();
    // One gain for the whole kit brings it to the level of the built-in drums and keeps its balance.
    let peak = kit.iter().flat_map(|s| s.audio.iter().flatten()).fold(0.0f32, |a, b| a.max(b.abs()));
    if peak > 0.0 { kit.iter_mut().flat_map(|s| s.audio.iter_mut().flatten()).for_each(|v| *v *= DRUM_PEAK / peak) }
    for (drum, word) in sounds.iter_mut().zip(["kick", "snare", "clap", "hat"]) {
        if let Some(own) = kit.iter_mut().find(|s| s.name.to_lowercase().contains(word)) {
            (drum.rate, drum.audio) = (own.rate, std::mem::take(&mut own.audio));
        }
    }
    for bank in 1..=BANKS {
        let mut loaded: Vec<Sound> = files(&folder.join(format!("bank {bank}"))).take(BUTTONS).collect();
        loaded.resize_with(BUTTONS, || Sound { name: String::new(), rate: 48_000.0, audio: vec![] });
        sounds.extend(loaded);
    }
    sounds
}

/// The WAV files of a folder that can be read, by name.
fn files(folder: &Path) -> impl Iterator<Item = Sound> {
    if let Err(error) = std::fs::create_dir_all(folder) { eprintln!("samples: {}: {error}", folder.display()) }
    let mut files: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path())
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
        .filter(|f| !f.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    files.sort();
    files.into_iter().filter_map(|file| {
        read(&file).inspect_err(|error| eprintln!("samples: skipped {}: {error}", file.display())).ok()
    })
}

fn read(file: &Path) -> Result<Sound, hound::Error> {
    let mut reader = hound::WavReader::open(file)?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let longest = spec.sample_rate as usize * LONGEST_SECONDS * channels;
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().take(longest).collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let full = (1u32 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().take(longest).map(|s| s.map(|s| s as f32 / full)).collect::<Result<_, _>>()?
        }
    };
    Ok(Sound {
        name: file.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        rate: spec.sample_rate as f64,
        // One broken sample would stay in the effects' filters for good.
        audio: samples.iter().map(|v| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }).collect::<Vec<_>>().chunks_exact(channels).map(|f| [f[0], *f.get(1).unwrap_or(&f[0])]).collect(),
    })
}

fn drums() -> Vec<Sound> {
    const RATE: f64 = 48_000.0;
    let mut seed = 0x2545_f491_u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f64 / u32::MAX as f64 * 2.0 - 1.0
    };
    let mut drum = |name: &str, seconds: f64, wave: &mut dyn FnMut(f64, f64) -> f64| {
        let frames = (seconds * RATE) as usize;
        let audio: Vec<f64> = (0..frames).map(|i| wave(i as f64 / RATE, noise()) * ((frames - i) as f64 / 200.0).min(1.0)).collect();
        let peak = audio.iter().fold(0.0f64, |a, b| a.max(b.abs()));
        Sound { name: name.into(), rate: RATE, audio: audio.iter().map(|v| [(v / peak) as f32 * DRUM_PEAK; 2]).collect() }
    };
    let decay = |t: f64, seconds: f64| (-t / seconds).exp();
    let (mut last_clap, mut last_hat) = (0.0, 0.0);
    vec![
        // The pitch falls from 170 to 48 Hz.
        drum("Kick", 0.45, &mut |t, _| (TAU * (48.0 * t + 122.0 * 0.03 * (1.0 - decay(t, 0.03)))).sin() * decay(t, 0.14)),
        drum("Snare", 0.3, &mut |t, n| n * 0.7 * decay(t, 0.07) + (TAU * 190.0 * t).sin() * 0.6 * decay(t, 0.05)),
        drum("Clap", 0.35, &mut |t, n| {
            let bursts = if t < 0.03 { decay(t % 0.01, 0.004) } else { decay(t - 0.03, 0.07) };
            let bright = n - std::mem::replace(&mut last_clap, n) * 0.6;
            bright * bursts
        }),
        drum("Hi-hat", 0.12, &mut |t, n| (n - std::mem::replace(&mut last_hat, n)) * decay(t, 0.025)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_banks_in_order_and_skips_what_it_cannot_read() {
        let folder = std::env::temp_dir().join(format!("rmx-net-link-test-{}", std::process::id()));
        let bank = folder.join("bank 2");
        std::fs::create_dir_all(&bank).unwrap();
        std::fs::write(bank.join("a broken.wav"), "not audio").unwrap();
        std::fs::create_dir_all(folder.join("drums")).unwrap();
        for (name, channels, bits) in [("c.WAV", 1, 24), ("b.wav", 2, 16), ("../drums/HI HAT x.wav", 1, 16)] {
            let spec = hound::WavSpec { channels, sample_rate: 44_100, bits_per_sample: bits, sample_format: hound::SampleFormat::Int };
            let mut writer = hound::WavWriter::create(bank.join(name), spec).unwrap();
            for _ in 0..channels * 10 { writer.write_sample(1 << (bits - 2)).unwrap() }
            writer.finalize().unwrap();
        }
        let sounds = load(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(sounds.len(), SOUNDS);
        let names: Vec<_> = sounds.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names[..4], ["Kick", "Snare", "Clap", "Hi-hat"]);
        assert!(sounds[3].audio.len() == 10 && (sounds[3].audio[0][0] - DRUM_PEAK).abs() < 1e-6 && sounds[0].audio.len() > 10);
        assert_eq!(names[8..12], ["b", "c", "", ""]);
        assert!(sounds[8..10].iter().all(|s| s.audio.len() == 10 && s.audio[3] == [0.5; 2]));
        assert!(sounds[..4].iter().all(|s| s.audio.iter().all(|f| f[0].abs() <= 0.8001)));
    }
}
