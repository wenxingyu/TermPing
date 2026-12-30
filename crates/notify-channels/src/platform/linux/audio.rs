//! Built-in chimes and voice clips can play without a command-line player. Keep the blocking
//! PulseAudio simple API in a short-lived child so even a stuck server is bounded.
use super::super::{embedded_wav, run, Problem};
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void},
    process::{Command, ExitCode},
    ptr::{null, null_mut},
    time::Duration,
};

const MODE: &str = "--internal-play-chime";

pub(crate) fn play(name: &str, volume: u32, claude_lead_ms: u32) -> Result<(), Problem> {
    let exe = std::env::current_exe().map_err(|_| Problem::Unavailable)?;
    run(
        Command::new(exe).args([MODE, name, &volume.to_string(), &claude_lead_ms.to_string()]),
        Duration::from_secs(5),
    )
}

pub fn run_linux_chime() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(MODE.as_ref()) {
        return None;
    }
    let name = args.next();
    let volume = args.next().and_then(|s| s.to_str()?.parse::<u32>().ok());
    let lead = args
        .next()
        .and_then(|s| s.to_str()?.parse().ok())
        .unwrap_or(500);
    let wav = name.and_then(|s| embedded_wav(s.to_str()?, lead));
    let result = match (wav.as_deref(), volume) {
        (Some(wav), Some(volume @ 1..=100)) => pulse(wav, volume),
        _ => Err(()),
    };
    Some(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

type New = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const SampleSpec,
    *const c_void,
    *const c_void,
    *mut c_int,
) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Drain = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void);

fn pulse(wav: &[u8], volume: u32) -> Result<(), ()> {
    // All bundled WAVs use a fixed 44-byte header and mono PCM16 samples.
    let pcm: Vec<u8> = wav[44..]
        .chunks_exact(2)
        .flat_map(|pair| {
            let sample = i16::from_le_bytes([pair[0], pair[1]]);
            ((i32::from(sample) * volume as i32 / 100) as i16).to_le_bytes()
        })
        .collect();
    let spec = SampleSpec {
        format: 3, // PA_SAMPLE_S16LE
        rate: 24000,
        channels: 1,
    };
    // SAFETY: signatures and layout follow pulse/simple.h. All pointers remain
    // valid through the synchronous calls and the stream is freed before dlclose.
    unsafe {
        let lib = Library::new("libpulse-simple.so.0").map_err(|_| ())?;
        let new = lib.get::<New>(b"pa_simple_new").map_err(|_| ())?;
        let write = lib.get::<Write>(b"pa_simple_write").map_err(|_| ())?;
        let drain = lib.get::<Drain>(b"pa_simple_drain").map_err(|_| ())?;
        let free = lib.get::<Free>(b"pa_simple_free").map_err(|_| ())?;
        let stream = new(
            null(),
            c"TermPing".as_ptr(),
            1,
            null(),
            c"Notification".as_ptr(),
            &spec,
            null(),
            null(),
            null_mut(),
        ); // PA_STREAM_PLAYBACK
        if stream.is_null() {
            return Err(());
        }
        let ok = write(stream, pcm.as_ptr().cast(), pcm.len(), null_mut()) == 0
            && drain(stream, null_mut()) == 0;
        free(stream);
        ok.then_some(()).ok_or(())
    }
}
