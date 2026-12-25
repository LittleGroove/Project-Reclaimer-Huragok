//! The Windows calls no crate wraps, kept in this one module: the crate denies `unsafe_code` everywhere else.
//!
//! - **This program alone on a console** ([`alone_on_a_console`]): Windows opened a console for it (a double click, a
//!   scheduled task on a Windows older than 11 24H2), rather than it sharing the terminal it was typed in. Then
//!   [`let_go_of_the_console`] closes that window, so the service and the window run with none. From 24H2 the program's
//!   manifest (`consoleAllocationPolicy`, `crates/huragok/huragok.manifest`) means Windows opens none at all.
//! - **Taking back "Log on as a batch job"** ([`take_back_batch_logon`]): LSA's `LsaRemoveAccountRights`, an
//!   administrator's; only the elevated helper (`huragok _elevated`) calls it, and only once the user has said yes, for
//!   a right an earlier copy recorded giving for its task at boot (on Windows Huragok starts by itself at login only
//!   since 24 December 2026: nothing gives the right any more).
//!
//! - **Typing hidden** ([`input_echo_off`], [`set_input_mode`]): the console's echo off while the bot's token is pasted
//!   (`huragok discord token`), so it's never on the screen; its mode put back after.
//! - **The user's own Path** ([`user_path`], [`set_user_path`], D27): `HKCU\Environment`'s `Path`, read as written
//!   (its `%VARIABLES%` unexpanded) and written back as `REG_EXPAND_SZ`, then `WM_SETTINGCHANGE` ("Environment")
//!   broadcast so Explorer hands it to every terminal opened from then on. Never the machine's Path, never elevated.
//!
//! Every `unsafe` block is one Win32 call whose arguments are plain values, or pointers to locals and buffers that
//! outlive it; what Windows hands back is freed the way its documentation says, on every path.

#![allow(unsafe_code)]

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, LocalFree, NTSTATUS};
use windows_sys::Win32::Security::Authentication::Identity::{
    LSA_HANDLE, LSA_OBJECT_ATTRIBUTES, LSA_UNICODE_STRING, LsaClose, LsaEnumerateAccountRights, LsaFreeMemory, LsaNtStatusToWinError,
    LsaOpenPolicy, LsaRemoveAccountRights, POLICY_CREATE_ACCOUNT, POLICY_LOOKUP_NAMES,
};
use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows_sys::Win32::Security::PSID;
use windows_sys::Win32::System::Console::{
    ENABLE_ECHO_INPUT, FreeConsole, GetConsoleMode, GetConsoleProcessList, GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_EXPAND_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};

/// Windows' `ERROR_FILE_NOT_FOUND`: the value isn't there.
const FILE_NOT_FOUND: u32 = 2;
/// Windows' `ERROR_MORE_DATA`: the value grew between asking its size and reading it.
const MORE_DATA: u32 = 234;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The user's own `Path`, as written (`%VARIABLES%` unexpanded); `None` when they have none.
pub(crate) fn user_path() -> Result<Option<String>, String> {
    let (key, name) = (wide("Environment"), wide("Path"));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    for _ in 0..4 {
        let mut bytes: u32 = 0;
        // SAFETY: both names are NUL-terminated locals; with no buffer, Windows only writes the size it needs into a
        // local.
        let sized = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), flags, null_mut(), null_mut(), &mut bytes) };
        if sized == FILE_NOT_FOUND {
            return Ok(None);
        }
        if sized != 0 {
            return Err(format!("Windows wouldn't read your Path (error {sized})"));
        }
        let mut buffer = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the buffer is a local of `size` bytes, which Windows writes at most, NUL-terminated.
        let read = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), flags, null_mut(), buffer.as_mut_ptr().cast(), &mut size)
        };
        match read {
            0 => {
                let chars = (size as usize / 2).min(buffer.len());
                let text = String::from_utf16_lossy(&buffer[..chars]);
                return Ok(Some(text.trim_end_matches('\0').to_string()));
            }
            MORE_DATA => continue,
            FILE_NOT_FOUND => return Ok(None),
            error => return Err(format!("Windows wouldn't read your Path (error {error})")),
        }
    }
    Err("your Path kept changing while it was read".into())
}

/// Writes the user's own `Path` as `REG_EXPAND_SZ`, then tells running programs the environment changed (5 s each at
/// most, a hung window skipped).
pub(crate) fn set_user_path(value: &str) -> Result<(), String> {
    let (key, name, data) = (wide("Environment"), wide("Path"), wide(value));
    let bytes = u32::try_from(data.len() * 2).map_err(|_| "your Path would be too long".to_string())?;
    // SAFETY: the names and the value are NUL-terminated locals; `bytes` is the value's size, its NUL included.
    let set = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_EXPAND_SZ, data.as_ptr().cast(), bytes) };
    if set != 0 {
        return Err(format!("Windows wouldn't write your Path (error {set})"));
    }
    let environment = wide("Environment");
    let mut result: usize = 0;
    // SAFETY: a broadcast with a NUL-terminated local as its text, which outlives the call (it waits, 5 s at most for
    // each window); the result goes into a local.
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, environment.as_ptr() as isize, SMTO_ABORTIFHUNG, 5000, &mut result);
    }
    Ok(())
}

/// Whether this process is the only one on its console: Windows made the console for it alone. False with no console
/// at all, and in a terminal (the shell shares it).
pub(crate) fn alone_on_a_console() -> bool {
    let mut pids = [0u32; 4];
    // SAFETY: a local buffer and its length; Windows writes at most that many numbers and returns how many there are
    // (0 when there's no console).
    let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
    count == 1
}

/// Lets go of this process's console: a console only it was on closes. Writing to the terminal does nothing after.
pub(crate) fn let_go_of_the_console() -> bool {
    // SAFETY: no arguments; it fails harmlessly when there's no console.
    unsafe { FreeConsole() != 0 }
}

/// What's typed on this console's input isn't shown (its echo off): the mode it had, to put back with
/// [`set_input_mode`]; `None` when standard input isn't a console (a pipe, a file) or its mode can't be changed.
pub(crate) fn input_echo_off() -> Option<u32> {
    // SAFETY: a plain value in; a handle out (null or invalid when there's none, both refused below), never closed here
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    if input.is_null() || input == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut mode = 0u32;
    // SAFETY: the handle above and a local Windows writes the mode into; it fails (0) when the handle isn't a console's
    if unsafe { GetConsoleMode(input, &mut mode) } == 0 {
        return None;
    }
    // SAFETY: the same handle and a plain value
    (unsafe { SetConsoleMode(input, mode & !ENABLE_ECHO_INPUT) } != 0).then_some(mode)
}

/// Puts this console's input mode back as [`input_echo_off`] found it.
pub(crate) fn set_input_mode(mode: u32) {
    // SAFETY: a plain value in; a handle out, checked
    let input = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    if !input.is_null() && input != INVALID_HANDLE_VALUE {
        // SAFETY: the handle above and a plain value; a failure leaves it as it is
        unsafe { SetConsoleMode(input, mode) };
    }
}

/// NTSTATUS: LSA has no account object for the SID: it holds no right of its own (ntstatus.h).
const STATUS_OBJECT_NAME_NOT_FOUND: NTSTATUS = 0xC000_0034_u32 as i32;
/// The right, as LSA names it.
const BATCH_LOGON: &str = "SeBatchLogonRight";

/// An NTSTATUS in words: Windows' own message for it, and its number.
fn status_said(what: &str, status: NTSTATUS) -> String {
    // SAFETY: a plain value in, a plain value out.
    let code = unsafe { LsaNtStatusToWinError(status) };
    format!("{what}: {} (0x{:08X})", std::io::Error::from_raw_os_error(code as i32), status as u32)
}

/// LSA's policy, opened to look accounts up and give them rights; closed as it goes.
struct Policy(LSA_HANDLE);

impl Policy {
    fn open() -> Result<Policy, String> {
        let attributes = LSA_OBJECT_ATTRIBUTES { Length: std::mem::size_of::<LSA_OBJECT_ATTRIBUTES>() as u32, ..Default::default() };
        let mut handle: LSA_HANDLE = 0;
        // SAFETY: zeroed attributes with their length, as LsaOpenPolicy wants them; Windows fills the local handle.
        let status = unsafe { LsaOpenPolicy(null(), &attributes, (POLICY_LOOKUP_NAMES | POLICY_CREATE_ACCOUNT) as u32, &mut handle) };
        if status != 0 {
            return Err(status_said("couldn't open the computer's security policy", status));
        }
        Ok(Policy(handle))
    }
}

impl Drop for Policy {
    fn drop(&mut self) {
        // SAFETY: the handle LsaOpenPolicy gave, closed once.
        unsafe { LsaClose(self.0) };
    }
}

/// A SID read from its text (`S-1-5-21-…`), freed as it goes.
struct Sid(PSID);

impl Sid {
    fn parse(text: &str) -> Result<Sid, String> {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sid: PSID = null_mut();
        // SAFETY: a NUL-ended local string; Windows allocates the SID, freed with LocalFree in Drop.
        if unsafe { ConvertStringSidToSidW(wide.as_ptr(), &mut sid) } == 0 {
            return Err(format!("{text} isn't a security identifier Windows reads: {}", std::io::Error::last_os_error()));
        }
        Ok(Sid(sid))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: the SID ConvertStringSidToSidW allocated, freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// The right's name as LSA takes it (no ending NUL counted).
fn right_name(wide: &mut [u16]) -> LSA_UNICODE_STRING {
    let bytes = (wide.len() * 2) as u16;
    LSA_UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: wide.as_mut_ptr() }
}

/// Whether the account `sid` holds "Log on as a batch job" itself (not through a group).
fn holds_itself(policy: &Policy, sid: &Sid) -> Result<bool, String> {
    let mut rights: *mut LSA_UNICODE_STRING = null_mut();
    let mut count = 0u32;
    // SAFETY: an open policy, a valid SID; Windows hands back an array it allocated, freed below.
    let status = unsafe { LsaEnumerateAccountRights(policy.0, sid.0, &mut rights, &mut count) };
    if status == STATUS_OBJECT_NAME_NOT_FOUND {
        return Ok(false);
    }
    if status != 0 {
        return Err(status_said("couldn't read the account's rights", status));
    }
    let mut held = false;
    for at in 0..count as usize {
        // SAFETY: `count` entries, each pointing at `Length` bytes of UTF-16, as LsaEnumerateAccountRights documents.
        let name = unsafe {
            let right = &*rights.add(at);
            String::from_utf16_lossy(std::slice::from_raw_parts(right.Buffer, right.Length as usize / 2))
        };
        held |= name == BATCH_LOGON;
    }
    // SAFETY: the array Windows allocated, freed once.
    unsafe { LsaFreeMemory(rights.cast()) };
    Ok(held)
}

/// Takes "Log on as a batch job" back from the account `sid`: whether it changed anything (it may no longer hold it).
/// Needs an administrator.
pub(crate) fn take_back_batch_logon(sid: &str) -> Result<bool, String> {
    let sid = Sid::parse(sid)?;
    let policy = Policy::open()?;
    if !holds_itself(&policy, &sid)? {
        return Ok(false);
    }
    let mut wide: Vec<u16> = BATCH_LOGON.encode_utf16().collect();
    let right = right_name(&mut wide);
    // SAFETY: an open policy, a valid SID and one right's name, all outliving the call.
    let status = unsafe { LsaRemoveAccountRights(policy.0, sid.0, false, &right, 1) };
    if status != 0 {
        return Err(status_said("Windows wouldn't take the right back", status));
    }
    Ok(true)
}
