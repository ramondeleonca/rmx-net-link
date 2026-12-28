//! Measures the Station's Insert: `pulse` plays short pulses to a sound card and `listen`
//! logs when they arrive. See README.md.

use objc2::rc::Retained;
use objc2_core_audio::*;
use objc2_core_audio_types::*;
use objc2_foundation::NSString;
use std::{
    ffi::c_void,
    ptr::{NonNull, null, null_mut},
    sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;

const BUFFER_FRAMES: u32 = 128;
const PULSE_LEVEL: f32 = 0.25;
const HEARD_LEVEL: f32 = 0.1;

// Written by the audio callback, read by the main thread. One mode runs per process.
static PEAKS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
static CALLS: AtomicU64 = AtomicU64::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static QUIET_FRAMES: AtomicU64 = AtomicU64::new(0);
static EVENTS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static EVENT_COUNT: AtomicU64 = AtomicU64::new(0);
static SAMPLE_RATE: AtomicU64 = AtomicU64::new(0);

fn check(what: &str, status: i32) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(format!("{what} failed ({status})")) }
}

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: 0 }
}

/// Reads a property as a list of plain values. `T` must match what Core Audio stores there.
fn list<T: Copy>(object: u32, selector: u32, scope: u32) -> Result<Vec<T>> {
    let mut address = address(selector, scope);
    let mut size = 0u32;
    unsafe {
        let status = AudioObjectGetPropertyDataSize(
            object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size));
        check("reading a property size", status)?;
        let mut data = Vec::<T>::with_capacity(size as usize / size_of::<T>());
        let status = AudioObjectGetPropertyData(
            object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size),
            NonNull::new(data.as_mut_ptr()).unwrap().cast());
        check("reading a property", status)?;
        data.set_len(size as usize / size_of::<T>());
        Ok(data)
    }
}

fn one<T: Copy>(object: u32, selector: u32, scope: u32) -> Result<T> {
    list(object, selector, scope)?.first().copied().ok_or("empty property".into())
}

fn string(object: u32, selector: u32) -> Result<Retained<NSString>> {
    let raw: *mut NSString = one(object, selector, kAudioObjectPropertyScopeGlobal)?;
    unsafe { Retained::from_raw(raw) }.ok_or("missing name".into())
}

fn find_device(name: &str) -> Result<u32> {
    let devices: Vec<u32> =
        list(kAudioObjectSystemObject as u32, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal)?;
    let named = |d: &u32| string(*d, kAudioObjectPropertyName).map(|n| n.to_string()).unwrap_or_default();
    devices.iter().copied().find(|d| named(d).to_lowercase().contains(&name.to_lowercase())).ok_or_else(|| {
        format!("no sound card named {name:?}. Found: {}", devices.iter().map(named).collect::<Vec<_>>().join(", "))
    })
}

unsafe fn buffers<'a>(list: NonNull<AudioBufferList>) -> &'a [AudioBuffer] {
    unsafe {
        let list = list.as_ptr();
        std::slice::from_raw_parts((&raw const (*list).mBuffers).cast(), (*list).mNumberBuffers as usize)
    }
}

unsafe fn samples<'a>(buffer: &AudioBuffer) -> &'a mut [f32] {
    if buffer.mData.is_null() { return &mut []; }
    unsafe { std::slice::from_raw_parts_mut(buffer.mData.cast(), buffer.mDataByteSize as usize / 4) }
}

fn record_event(time: &AudioTimeStamp, frame: usize) {
    let offset = frame as u64 * 1_000_000_000 / SAMPLE_RATE.load(Relaxed).max(1);
    let index = EVENT_COUNT.load(Relaxed);
    EVENTS[index as usize % EVENTS.len()].store(unsafe { AudioConvertHostTimeToNanos(time.mHostTime) } + offset, Relaxed);
    EVENT_COUNT.store(index + 1, Relaxed);
}

/// Notes the peak of each channel and the time of each pulse that follows 50 ms of quiet.
fn watch(audio: &[f32], channels: usize, time: &AudioTimeStamp) {
    let mut quiet = QUIET_FRAMES.load(Relaxed);
    for (frame, values) in audio.chunks_exact(channels).enumerate() {
        for (value, peak) in values.iter().zip(&PEAKS) {
            peak.fetch_max(value.abs().to_bits(), Relaxed);
        }
        if values.iter().any(|v| v.abs() > HEARD_LEVEL) {
            if quiet > SAMPLE_RATE.load(Relaxed) / 20 { record_event(time, frame) }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    QUIET_FRAMES.store(quiet, Relaxed);
}

unsafe extern "C-unwind" fn pulse(
    _: u32, _: NonNull<AudioTimeStamp>, _: NonNull<AudioBufferList>, _: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>, time: NonNull<AudioTimeStamp>, _: *mut c_void,
) -> i32 {
    unsafe {
        let Some(buffer) = buffers(output).first() else { return 0 };
        let rate = SAMPLE_RATE.load(Relaxed);
        let start = FRAMES.load(Relaxed);
        let mut frames = 0;
        for (i, values) in samples(buffer).chunks_exact_mut(buffer.mNumberChannels as usize).enumerate() {
            let position = (start + i as u64) % rate;
            values.fill(if position < rate / 1000 { PULSE_LEVEL } else { 0.0 });
            if position == 0 { record_event(time.as_ref(), i) }
            frames += 1;
        }
        FRAMES.store(start + frames, Relaxed);
        CALLS.fetch_add(1, Relaxed);
    }
    0
}

unsafe extern "C-unwind" fn listen(
    _: u32, _: NonNull<AudioTimeStamp>, input: NonNull<AudioBufferList>, time: NonNull<AudioTimeStamp>,
    _: NonNull<AudioBufferList>, _: NonNull<AudioTimeStamp>, _: *mut c_void,
) -> i32 {
    unsafe {
        if let Some(buffer) = buffers(input).first() {
            watch(samples(buffer), buffer.mNumberChannels as usize, time.as_ref());
        }
        CALLS.fetch_add(1, Relaxed);
    }
    0
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (device, callback): (u32, AudioDeviceIOProc) = match args[..] {
        ["pulse", card] => (find_device(card)?, Some(pulse)),
        ["listen", card] => (find_device(card)?, Some(listen)),
        _ => return Err("usage: mac-audio-test pulse <sound card> | listen <sound card>".into()),
    };
    SAMPLE_RATE.store(one::<f64>(device, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal)? as u64, Relaxed);
    unsafe {
        let mut address = address(kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeGlobal);
        let mut frames = BUFFER_FRAMES;
        let status = AudioObjectSetPropertyData(
            device, NonNull::from(&mut address), 0, null(), 4, NonNull::from(&mut frames).cast());
        check("setting the block size", status)?;
        let mut proc_id: AudioDeviceIOProcID = None;
        check("adding the callback", AudioDeviceCreateIOProcID(device, callback, null_mut(), NonNull::from(&mut proc_id)))?;
        check("starting audio", AudioDeviceStart(device, proc_id))?;
    }
    println!("{}: running, {BUFFER_FRAMES} frames per block at {} Hz, pid {}", args[0], SAMPLE_RATE.load(Relaxed), std::process::id());

    let mut printed = 0;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let count = EVENT_COUNT.load(Relaxed);
        for i in printed..count {
            println!("{} pulse {}", args[0], EVENTS[i as usize % EVENTS.len()].load(Relaxed));
        }
        printed = count;
        let peaks: Vec<_> = PEAKS.iter().map(|p| format!("{:.3}", f32::from_bits(p.swap(0, Relaxed)))).collect();
        println!("{} blocks {} peaks {}", args[0], CALLS.load(Relaxed), peaks.join(" "));
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
