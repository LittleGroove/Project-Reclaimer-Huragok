//! The one Windows call the alert sound needs, kept in this module: the crate denies `unsafe_code` everywhere else.
//!
//! Windows' own PlaySound (winmm) plays a WAV from memory without waiting (`SND_ASYNC`), and never a default sound in
//! its place (`SND_NODEFAULT`). Windows reads the bytes while it plays, so they're kept here until the next sound,
//! which first stops this one (a null sound stops whatever this process plays, and returns once it has stopped).
//!
//! Each `unsafe` block is one Win32 call whose arguments are plain values, nulls, or bytes this module keeps.

#![allow(unsafe_code)]

use std::sync::Mutex;

use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// The bytes of the sound playing, kept while Windows reads them.
static PLAYING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Starts `wav` playing, not waiting for it.
pub(super) fn play(wav: &[u8]) -> Result<(), String> {
    let mut kept = PLAYING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // SAFETY: a null sound and no module: whatever this process plays stops, before its bytes are let go below
    unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
    kept.clear();
    kept.extend_from_slice(wav);
    // SAFETY: a whole WAV in memory (SND_MEMORY), kept in PLAYING, untouched until the next call has stopped it
    let started = unsafe { PlaySoundW(kept.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
    if started != 0 { Ok(()) } else { Err("PlaySound didn't play it".into()) }
}
