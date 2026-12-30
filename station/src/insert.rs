//! The macOS Insert: takes the DJ software's output to the controller's sound card, silences
//! the original and plays it back on the same card, with our sounds mixed in. See docs/adr/0002.

use crate::{engine::{Clock, Engine, Shared}, sounds::Sound};
use objc2::{AllocAnyThread, rc::{Retained, autoreleasepool}, runtime::AnyObject};
use objc2_core_audio::*;
use objc2_core_audio_types::*;
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, ns_string};
use rusty_link::{AblLink, SessionState};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    ptr::{NonNull, null},
    sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}},
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;

const BLOCK_FRAMES: u32 = 128;
/// Offered among the programs: play only our own sounds.
const STANDALONE: &str = "None (standalone)";

/// Counts audio blocks, so the watching thread can tell when sound stops flowing.
static BLOCKS: AtomicU64 = AtomicU64::new(0);

/// Keeps the Insert running for as long as the Station does, and reports each change:
/// `Ok` while sound passes through, otherwise what it is waiting for. `source` gives the names of
/// the chosen program and sound card.
pub fn keep_running(source: impl Fn() -> [String; 2], music: &Music, report: impl Fn(Result<()>)) {
    let mut running: Option<(Target, Insert)> = None;
    let mut failed = false;
    loop {
        let [program, card] = source();
        let found = Target::find(&program, &card);
        // Another or a restarted program, another card, a replugged one or a new sample rate all need a new Insert.
        if running.as_ref().is_some_and(|(target, _)| found.as_ref() != Ok(target)) {
            running = None;
        }
        let state = match (&running, found) {
            (Some(_), _) => Ok(()),
            (None, Err(waiting)) => Err(waiting),
            (None, Ok(target)) => {
                // A retry keeps showing why the last try failed.
                if !failed { report(Err("Starting. macOS may be asking for permission.".into())) }
                let started = Insert::start(&target, music).map(|insert| running = Some((target, insert)));
                failed = started.is_err();
                started
            }
        };
        report(state);
        let before = BLOCKS.load(Relaxed);
        std::thread::sleep(Duration::from_secs(1));
        if running.is_some() && BLOCKS.load(Relaxed) == before {
            running = None;
            report(Err("The sound stopped flowing. Starting again.".into()));
        }
    }
}

/// What the audio thread needs to add our sounds.
pub struct Music {
    pub shared: Arc<Shared>,
    pub sounds: Arc<Vec<Sound>>,
    pub link: Arc<AblLink>,
}

/// Belongs to the audio thread while the Insert runs.
struct Player {
    engine: Engine,
    link: Arc<AblLink>,
    session: SessionState,
    standalone: bool,
}

#[derive(PartialEq)]
struct Target {
    /// None when standalone.
    processes: Vec<u32>,
    card: u32,
    channels: u32,
    rate: f64,
}

impl Target {
    fn find(program: &str, card: &str) -> Result<Self> {
        let card = find_card(card)?;
        let processes = if program == STANDALONE { Vec::new() } else { find_processes(program)? };
        let format = output_format(card)?;
        Ok(Self { processes, card, channels: format.mChannelsPerFrame, rate: format.mSampleRate })
    }
}

/// What macOS has made for us. Zero or `None` means not made yet, so a failed start cleans up too.
#[derive(Default)]
struct Insert {
    tap: u32,
    device: u32,
    callback: AudioDeviceIOProcID,
    /// Freed last, once the audio thread no longer uses it.
    player: Option<Box<Player>>,
}

impl Insert {
    fn start(target: &Target, music: &Music) -> Result<Self> {
        let mut insert = Self::default();
        let standalone = target.processes.is_empty();
        let player = insert.player.insert(Box::new(Player {
            engine: Engine::new(music.shared.clone(), music.sounds.clone(), target.rate),
            link: music.link.clone(),
            session: SessionState::new(),
            standalone,
        }));
        let player: *mut Player = &mut **player;
        let uid = string(target.card, kAudioDevicePropertyDeviceUID)?;
        if !standalone { insert.tap(target, &uid)? }
        unsafe {
            let (yes, no) = (NSNumber::new_bool(true), NSNumber::new_bool(false));
            let card = dictionary(&[(kAudioSubDeviceUIDKey, &uid)]);
            let taps = if standalone { Vec::new() } else {
                let tap_uid = string(insert.tap, kAudioTapPropertyUID)?;
                // No drift compensation: the tap and the card share one clock, and it would resample the music.
                vec![dictionary(&[(kAudioSubTapUIDKey, &tap_uid), (kAudioSubTapDriftCompensationKey, &no)])]
            };
            let own_uid = NSString::from_str(&format!("rmx-net-link-{}-{}", std::process::id(), insert.tap));
            let combined = dictionary(&[
                (kAudioAggregateDeviceNameKey, ns_string!("rmx-net-link")),
                (kAudioAggregateDeviceUIDKey, &own_uid),
                (kAudioAggregateDeviceMainSubDeviceKey, &uid),
                (kAudioAggregateDeviceIsPrivateKey, &yes),
                (kAudioAggregateDeviceSubDeviceListKey, &NSArray::from_retained_slice(&[card])),
                (kAudioAggregateDeviceTapListKey, &NSArray::from_retained_slice(&taps)),
            ]);
            // NSDictionary and CFDictionary are the same object to macOS.
            let combined = &*(Retained::as_ptr(&combined) as *const CFDictionary);
            check("creating the combined device", AudioHardwareCreateAggregateDevice(combined, NonNull::from(&mut insert.device)))?;

            let mut address = address(kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeGlobal);
            let mut frames = BLOCK_FRAMES;
            check("setting the block size", AudioObjectSetPropertyData(
                insert.device, NonNull::from(&mut address), 0, null(), 4, NonNull::from(&mut frames).cast()))?;
            check("adding the callback", AudioDeviceCreateIOProcID(
                insert.device, Some(pass), player.cast(), NonNull::from(&mut insert.callback)))?;
            // The first start waits here while macOS asks for permission.
            check("starting audio", AudioDeviceStart(insert.device, insert.callback))?;
        }
        Ok(insert)
    }

    /// Takes the program's sound and silences the original.
    fn tap(&mut self, target: &Target, uid: &NSString) -> Result<()> {
        let processes: Vec<_> = target.processes.iter().map(|p| NSNumber::new_u32(*p)).collect();
        unsafe {
            let description = CATapDescription::initWithProcesses_andDeviceUID_withStream(
                CATapDescription::alloc(), &NSArray::from_retained_slice(&processes), uid, 0);
            description.setPrivate(true);
            // The original comes back by itself if we stop or crash.
            description.setMuteBehavior(CATapMuteBehavior::MutedWhenTapped);
            check("creating the tap", AudioHardwareCreateProcessTap(Some(&description), &mut self.tap))?;
            let tapped: AudioStreamBasicDescription = one(self.tap, kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal)?;
            if (tapped.mChannelsPerFrame, tapped.mSampleRate) != (target.channels, target.rate) {
                return Err(format!("The program's sound has {} channels at {} Hz, the sound card {} at {} Hz.",
                    tapped.mChannelsPerFrame, tapped.mSampleRate, target.channels, target.rate));
            }
        }
        Ok(())
    }
}

impl Drop for Insert {
    fn drop(&mut self) {
        // The card may already be gone, so failures here mean there is nothing left to clean up.
        unsafe {
            if self.callback.is_some() {
                AudioDeviceStop(self.device, self.callback);
                AudioDeviceDestroyIOProcID(self.device, self.callback);
            }
            if self.device != 0 { AudioHardwareDestroyAggregateDevice(self.device); }
            if self.tap != 0 { AudioHardwareDestroyProcessTap(self.tap); }
        }
    }
}

/// Runs on the audio thread: it must not wait, allocate or print.
unsafe extern "C-unwind" fn pass(
    _: u32, _: NonNull<AudioTimeStamp>, input: NonNull<AudioBufferList>, heard: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>, leaves: NonNull<AudioTimeStamp>, player: *mut c_void,
) -> i32 {
    unsafe {
        if let Some(to) = buffers(output).first() {
            let Player { engine, link, session, standalone } = &mut *player.cast::<Player>();
            let channels = to.mNumberChannels as usize;
            let to = samples(to);
            // The card's own inputs (the controller's microphone) come first; the tap is always last.
            // Standalone there is no tap, and the microphone must not reach the speakers.
            let from = if *standalone { None } else { buffers(input).last().map(|from| samples(from)) };
            match from {
                Some(from) if from.len() == to.len() => to.copy_from_slice(from),
                _ => to.fill(0.0),
            }
            // The moment the DJ software meant this sound for. Using it, and not the later moment
            // when it leaves the card, keeps our sounds on the beat of the delayed track. Standalone
            // there is no such track.
            let heard = if *standalone { leaves } else { heard };
            let time = (AudioConvertHostTimeToNanos(heard.as_ref().mHostTime) / 1000) as i64;
            link.capture_audio_session_state(session);
            engine.process(to, channels, Clock { time, beat: session.beat_at_time(time, 4.0), tempo: session.tempo() });
        }
    }
    BLOCKS.fetch_add(1, Relaxed);
    0
}

unsafe fn buffers<'a>(list: NonNull<AudioBufferList>) -> &'a [AudioBuffer] {
    unsafe {
        let list = list.as_ptr();
        std::slice::from_raw_parts((&raw const (*list).mBuffers).cast(), (*list).mNumberBuffers as usize)
    }
}

unsafe fn samples<'a>(buffer: &AudioBuffer) -> &'a mut [f32] {
    if buffer.mData.is_null() { return &mut [] }
    unsafe { std::slice::from_raw_parts_mut(buffer.mData.cast(), buffer.mDataByteSize as usize / 4) }
}

fn check(what: &str, status: i32) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(format!("macOS refused {what} ({status}).")) }
}

fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: 0 }
}

/// Reads a property as a list of plain values. `T` must match what Core Audio stores there.
fn list<T: Copy>(object: u32, selector: u32, scope: u32) -> Result<Vec<T>> {
    let mut address = address(selector, scope);
    let mut size = 0u32;
    unsafe {
        check("reading a property size", AudioObjectGetPropertyDataSize(
            object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size)))?;
        let mut data = Vec::<T>::with_capacity(size as usize / size_of::<T>());
        check("reading a property", AudioObjectGetPropertyData(
            object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size),
            NonNull::new(data.as_mut_ptr()).unwrap().cast()))?;
        data.set_len(size as usize / size_of::<T>());
        Ok(data)
    }
}

fn one<T: Copy>(object: u32, selector: u32, scope: u32) -> Result<T> {
    list(object, selector, scope)?.first().copied().ok_or("macOS returned an empty property.".into())
}

fn string(object: u32, selector: u32) -> Result<Retained<NSString>> {
    let raw: *mut NSString = one(object, selector, kAudioObjectPropertyScopeGlobal)?;
    unsafe { Retained::from_raw(raw) }.ok_or("macOS returned an empty name.".into())
}

fn card_name(card: u32) -> Option<String> {
    // Reading a name leaves a copy behind that only a pool frees, and this runs every second.
    autoreleasepool(|_| string(card, kAudioObjectPropertyName).ok().map(|name| name.to_string()))
}

/// The names of the cards that can play, without the combined device that we make ourselves.
pub fn cards() -> Vec<String> {
    let cards: Vec<u32> = list(kAudioObjectSystemObject as u32, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal).unwrap_or_default();
    cards.into_iter().filter(|card| output_format(*card).is_ok()).filter_map(card_name).filter(|name| name != "rmx-net-link").collect()
}

/// Finds a card by its name or, if no card has exactly that name, by a part of it.
fn find_card(name: &str) -> Result<u32> {
    let cards: Vec<u32> = list(kAudioObjectSystemObject as u32, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal)?;
    let named = |fits: fn(&str, &str) -> bool| cards.iter().copied().find(|card| {
        card_name(*card).is_some_and(|found| fits(&found.to_lowercase(), &name.to_lowercase()))
    });
    named(|found, wanted| found == wanted).or_else(|| named(|found, wanted| found.contains(wanted)))
        .ok_or_else(|| format!("{name} is not connected."))
}

unsafe extern "C" {
    // Part of libSystem, which every program has loaded.
    fn proc_pidpath(pid: c_int, path: *mut c_void, size: u32) -> c_int;
    fn proc_name(pid: c_int, name: *mut c_void, size: u32) -> c_int;
}

/// The name of the program a process belongs to, or nothing for a part of macOS and for ourselves.
fn program_name(process: u32) -> Option<String> {
    let pid: c_int = one(process, kAudioProcessPropertyPID, kAudioObjectPropertyScopeGlobal).ok()?;
    if pid as u32 == std::process::id() { return None }
    let read = |get: unsafe extern "C" fn(c_int, *mut c_void, u32) -> c_int| {
        let mut text = [0u8; 4096];
        if unsafe { get(pid, text.as_mut_ptr().cast(), text.len() as u32) } <= 0 { return None }
        Some(unsafe { CStr::from_ptr(text.as_ptr().cast::<c_char>()) }.to_string_lossy().into_owned())
    };
    // A program that was rebuilt while it runs has lost its path, but not its name.
    read(proc_pidpath).or_else(|| read(proc_name)).and_then(|path| program_at(&path).map(str::to_owned))
}

/// Names a program after its app, helpers inside the app included. One without an app, such as a
/// development build, goes by its file name.
fn program_at(path: &str) -> Option<&str> {
    if path.starts_with("/usr/") || path.starts_with("/System/") && !path.starts_with("/System/Applications/") { return None }
    path.split('/').find_map(|part| part.strip_suffix(".app")).or(path.rsplit('/').next()).filter(|name| !name.is_empty())
}

fn processes() -> Result<Vec<u32>> {
    list(kAudioObjectSystemObject as u32, kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeGlobal)
}

/// The names of the programs that use audio, after the choice to do without one.
pub fn programs() -> Vec<String> {
    let mut names: Vec<_> = processes().unwrap_or_default().into_iter().filter_map(program_name).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names.insert(0, STANDALONE.into());
    names
}

/// Finds a program by its name. One program can use audio from several processes.
fn find_processes(program: &str) -> Result<Vec<u32>> {
    let mut found = processes()?;
    found.retain(|process| program_name(*process).is_some_and(|name| name.eq_ignore_ascii_case(program)));
    found.sort();
    if found.is_empty() { Err(format!("{program} is not running, or has not used audio yet.")) } else { Ok(found) }
}

/// The format of the card's first output stream, the one the tap follows.
fn output_format(card: u32) -> Result<AudioStreamBasicDescription> {
    let stream: u32 = one(card, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput)?;
    let format: AudioStreamBasicDescription = one(stream, kAudioStreamPropertyVirtualFormat, kAudioObjectPropertyScopeGlobal)?;
    if format.mChannelsPerFrame < 2 { return Err("The sound card is not stereo.".into()) }
    Ok(format)
}

fn dictionary(entries: &[(&CStr, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<_> = entries.iter().map(|e| NSString::from_str(e.0.to_str().unwrap())).collect();
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    NSDictionary::from_slices(&keys, &entries.iter().map(|e| e.1).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_programs_after_their_app() {
        assert_eq!(program_at("/Applications/rekordbox 7/rekordbox.app/Contents/MacOS/rekordbox"), Some("rekordbox"));
        assert_eq!(program_at("/Applications/Zen.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper"), Some("Zen"));
        assert_eq!(program_at("/Users/me/target/debug/trakker-app"), Some("trakker-app"));
        assert_eq!(program_at("trakker-app"), Some("trakker-app"));
        assert_eq!(program_at("/System/Applications/Music.app/Contents/MacOS/Music"), Some("Music"));
        assert_eq!(program_at("/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter"), None);
    }
}
