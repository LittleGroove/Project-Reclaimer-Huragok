//! The Windows calls no crate wraps safely, kept in this one module: the crate denies `unsafe_code` everywhere else.
//!
//! - **Ctrl+Break** ([`send_ctrl_break`]): Windows delivers a console's control events only to processes on that
//!   console, so a helper process attaches to the server's console and generates the event there.
//! - **A process by its handle** ([`Handle`]): its creation time (its birth, and its start time in seconds), its
//!   priority class, and ending it. A handle names one process for as long as it's open, so a number reused
//!   meanwhile can't be reached by mistake.
//! - **Elevation** ([`is_elevated`]): Windows gives Realtime only to a program started as administrator; and tests whose
//!   premise is an account denied something know an administrator may be let in anyway (`crate::elevated`).
//! - **Its own standard handles kept to itself** ([`keep_std_handles`]): Windows hands a new process every inheritable
//!   handle of the one starting it, whatever it's told to give it for its input and output.
//! - **A folder or file only this user's** ([`make_private`]): its access list made this user's and SYSTEM's alone,
//!   nothing inherited from the drive, as Linux and macOS's 0700 and 0600 (no crate already here sets one).
//! - **Who is at the other end of a named pipe** ([`process_user`], [`owner_of`]): the user a process runs as, and a
//!   pipe's owner, so a command talks only to its own user's Huragok.
//! - **A path's short 8.3 form and its long one** ([`short_path`], [`long_path`]): the profile folder as
//!   `C:\Users\ZQTEST~1`, as the temporary folder is often named, and as `C:\Users\Zq Tester` when it was handed over in
//!   its short form, so it's hidden in both (`crate::private`).
//!
//! Every `unsafe` block is one Win32 call whose arguments are plain values, a handle this module owns, or a pointer
//! to a local that outlives the call.

#![allow(unsafe_code)]

use std::io;
use std::mem::size_of;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation, PROTECTED_DACL_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_BREAK_EVENT, FreeConsole, GenerateConsoleCtrlEvent, GetStdHandle, STD_ERROR_HANDLE,
    STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetPriorityClass, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_TERMINATE, SetPriorityClass, TerminateProcess,
};

/// Seconds from Windows' epoch (1601) to 1970.
const EPOCH_GAP: i64 = 11_644_473_600;

/// What a handle may do.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Access {
    /// Read its start time and priority class.
    Read,
    /// Read, and set its priority class.
    SetPriority,
    /// Read, and end it.
    Terminate,
}

/// An open handle to one process, closed when dropped.
pub(crate) struct Handle(HANDLE);

impl Handle {
    /// Opens process `pid`.
    pub(crate) fn open(pid: u32, access: Access) -> io::Result<Handle> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION
            | match access {
                Access::Read => 0,
                Access::SetPriority => PROCESS_SET_INFORMATION,
                Access::Terminate => PROCESS_TERMINATE,
            };
        // SAFETY: plain values in; a null handle out means it failed, and says why in the last error.
        let handle = unsafe { OpenProcess(rights, 0, pid) };
        if handle.is_null() { Err(io::Error::last_os_error()) } else { Ok(Handle(handle)) }
    }

    /// When it started, in whole seconds since 1970: as `sysinfo` counts them, so the two can be compared.
    pub(crate) fn started(&self) -> io::Result<i64> {
        let ticks = self.created()?;
        Ok(i64::try_from(ticks / 10_000_000).unwrap_or(i64::MAX) - EPOCH_GAP)
    }

    /// Its creation time as Windows keeps it, a FILETIME (100 ns since 1601): set once as it's made, never moved by
    /// a correction of the clock.
    pub(crate) fn created(&self) -> io::Result<u64> {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: a handle this struct owns, and four locals to write into.
        let ok = unsafe { GetProcessTimes(self.0, &mut created, &mut exited, &mut kernel, &mut user) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    /// Its priority class (`HIGH_PRIORITY_CLASS` and the rest).
    pub(crate) fn priority_class(&self) -> io::Result<u32> {
        // SAFETY: a handle this struct owns.
        let class = unsafe { GetPriorityClass(self.0) };
        if class == 0 { Err(io::Error::last_os_error()) } else { Ok(class) }
    }

    /// Sets its priority class. Windows gives High to a Realtime it won't allow, and says nothing: read it back.
    pub(crate) fn set_priority_class(&self, class: u32) -> io::Result<()> {
        // SAFETY: a handle this struct owns and a plain value.
        if unsafe { SetPriorityClass(self.0, class) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Ends it at once, with exit code 1.
    pub(crate) fn terminate(&self) -> io::Result<()> {
        // SAFETY: a handle this struct owns and a plain value.
        if unsafe { TerminateProcess(self.0, 1) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this struct and is closed once, here.
        unsafe { CloseHandle(self.0) };
    }
}

/// Run inside the helper process (`huragok _ctrl-break <pid>`): attach to `pid`'s console and send Ctrl+Break to its
/// process group (the server's own, started with `CREATE_NEW_PROCESS_GROUP`, so numbered as the server is). Only in
/// a process of its own: it gives up the caller's console. 0 when sent; 2 when its console couldn't be attached to; 3
/// when the event couldn't be generated.
pub(crate) fn send_ctrl_break(pid: u32) -> u8 {
    // SAFETY: each call takes plain values; the null handler routine is allowed ("ignore Ctrl+C here").
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return 2;
        }
        SetConsoleCtrlHandler(None, 1); // so the helper doesn't stop itself
        let sent = GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid);
        FreeConsole();
        if sent == 0 { 3 } else { 0 }
    }
}

/// Huragok runs elevated (as administrator).
pub(crate) fn is_elevated() -> bool {
    let mut token: HANDLE = null_mut();
    // SAFETY: the current process's pseudo-handle, a plain value, and a local to write the token into.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let token = Handle(token); // closed when dropped, as a process handle is
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut written = 0u32;
    let size = u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap_or(u32::MAX);
    // SAFETY: an open token, and a local of exactly the size given to write into.
    let ok = unsafe {
        GetTokenInformation(token.0, TokenElevation, (&raw mut elevation).cast(), size, &mut written)
    };
    ok != 0 && elevation.TokenIsElevated != 0
}

/// The security identifier of the user this process runs as (`S-1-5-21-…`): the same in every session that user has,
/// signed in or started by a task at boot (S4U), so the local connection can be theirs alone across sessions.
pub(crate) fn user_sid() -> Option<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: the current process's pseudo-handle, a plain value, and a local to write the token into.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    token_user(&Handle(token)) // closed when dropped, as a process handle is
}

/// The security identifier of the user process `pid` runs as, when Windows lets this process read its token (`None`
/// when it won't, or there's no such process).
pub(crate) fn process_user(pid: u32) -> Option<String> {
    let process = Handle::open(pid, Access::Read).ok()?;
    let mut token: HANDLE = null_mut();
    // SAFETY: a process handle `process` owns, a plain value, and a local to write the token into.
    if unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    token_user(&Handle(token))
}

/// The user an open token is for, as SID text.
fn token_user(token: &Handle) -> Option<String> {
    use windows_sys::Win32::Security::{TOKEN_USER, TokenUser};
    // TOKEN_USER and the SID after it: 256 bytes is more than any SID needs (at most 68), in u64s for alignment
    let mut buffer = [0u64; 32];
    let mut written = 0u32;
    let size = u32::try_from(size_of_val(&buffer)).unwrap_or(u32::MAX);
    // SAFETY: an open token, and a local buffer of exactly the size given to write into, aligned for TOKEN_USER.
    let ok = unsafe { GetTokenInformation(token.0, TokenUser, buffer.as_mut_ptr().cast(), size, &mut written) };
    if ok == 0 {
        return None;
    }
    // SAFETY: Windows wrote a TOKEN_USER at the start of the buffer, whose SID pointer points inside the buffer, which
    // lives past the call.
    unsafe { sid_text((*(buffer.as_ptr().cast::<TOKEN_USER>())).User.Sid) }
}

/// A SID as text (`S-1-5-21-…`).
///
/// # Safety
/// `sid` is a valid SID that lives past the call.
unsafe fn sid_text(sid: windows_sys::Win32::Security::PSID) -> Option<String> {
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    let mut text: *mut u16 = null_mut();
    // SAFETY: a valid SID (the caller's promise), and a local for the string Windows allocates.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 || text.is_null() {
        return None;
    }
    // SAFETY: the string Windows just allocated for us.
    Some(unsafe { taken_string(text) })
}

/// The owner of the kernel object `handle` is open to (a named pipe), as SID text: whoever made it, or the user it
/// named as owner, which can only be the maker's own user or one of their groups (short of the administrators'
/// restore right). `None` when Windows won't say.
pub(crate) fn owner_of(handle: std::os::windows::io::BorrowedHandle<'_>) -> Option<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows_sys::Win32::Security::{OWNER_SECURITY_INFORMATION, PSID};
    let mut owner: PSID = null_mut();
    let mut found: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: a handle the caller holds open past the call; a local for the owner (inside the descriptor) and for the
    // descriptor Windows allocates (freed by `Drop`); nulls for what isn't asked for.
    let error = unsafe {
        GetSecurityInfo(handle.as_raw_handle(), SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, &mut owner, null_mut(), null_mut(), null_mut(), &mut found)
    };
    if error != 0 || found.is_null() {
        return None;
    }
    let descriptor = Descriptor(found);
    if owner.is_null() {
        return None;
    }
    // SAFETY: the owner's SID, inside `descriptor`, which lives past the call.
    let text = unsafe { sid_text(owner) };
    drop(descriptor);
    text
}

/// Whether the named pipe a client's handle `pipe` is open to is served by this same user: see
/// [`crate::pipe_is_mine`]. `server` is the server's process number, as the pipe gives it.
pub(crate) fn pipe_is_mine(pipe: std::os::windows::io::BorrowedHandle<'_>, server: Option<u32>) -> bool {
    judged(user_sid().as_deref(), server.and_then(process_user).as_deref(), || owner_of(pipe))
}

/// The judgement behind [`pipe_is_mine`]: the server process's user (`server_user`) decides when it can be read; only
/// when it can't, the pipe's owner (`owner`, asked only then). Nothing is anyone's when this user's own SID is unknown.
fn judged(me: Option<&str>, server_user: Option<&str>, owner: impl FnOnce() -> Option<String>) -> bool {
    let Some(me) = me else { return false };
    match server_user {
        Some(user) => user == me,
        None => owner().as_deref() == Some(me),
    }
}

/// This process's own input, output and error are no longer handed to the processes it starts. Windows gives a new
/// process every inheritable handle of its starter (`CreateProcess` with handles inherited, as Rust's `Command`
/// does), even when its own input and output are a file or nothing: a server or a background Huragok started from a
/// command whose output is a pipe (`huragok server start x | more`, a test reading it) held that pipe open for as long
/// as it ran, and whoever read it waited for good. A child given `Stdio::inherit()` still gets them: Rust duplicates
/// the handle for it.
pub(crate) fn keep_std_handles() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: a plain value in; the handle out is this process's own (or null, or invalid: skipped).
        let handle = unsafe { GetStdHandle(which) };
        if handle.is_null() || handle as isize == -1 {
            continue;
        }
        // SAFETY: a handle this process owns, and plain flags. One that can't be changed (a console's, on old
        // Windows) is left as it is.
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}

/// A path's short 8.3 form as Windows gives it (`C:\Users\ZQTEST~1` for `C:\Users\Zq Tester`): `None` when it can't
/// say (the path isn't there), or the short form is the path itself (8.3 names off on its drive, or every name short).
pub(crate) fn short_path(path: &Path) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let long = wide(path);
    let mut buffer = vec![0u16; 1024];
    let size = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: a NUL-ended string that lives past the call, and a local buffer of exactly the size given to write into.
    let length = unsafe { GetShortPathNameW(long.as_ptr(), buffer.as_mut_ptr(), size) } as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    let short = String::from_utf16_lossy(&buffer[..length]);
    (short != path.to_string_lossy()).then(|| std::path::PathBuf::from(short))
}

/// A path's long form as Windows gives it, each short 8.3 name in it written out (`C:\Users\Zq Tester` for
/// `C:\Users\ZQTEST~1`), never through a link: `None` when it can't say (the path isn't there), or the long form is the
/// path itself. GitHub's Windows runner hands its programs `TEMP` in its short form (25 December 2026).
pub(crate) fn long_path(path: &Path) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;
    let short = wide(path);
    let mut buffer = vec![0u16; 1024];
    let size = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: a NUL-ended string that lives past the call, and a local buffer of exactly the size given to write into.
    let length = unsafe { GetLongPathNameW(short.as_ptr(), buffer.as_mut_ptr(), size) } as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    let long = String::from_utf16_lossy(&buffer[..length]);
    (long != path.to_string_lossy()).then(|| std::path::PathBuf::from(long))
}

/// What every file system flags that keeps and enforces access lists (NTFS, ReFS): `FILE_PERSISTENT_ACLS`, from
/// `GetVolumeInformationW`. FAT and exFAT (a USB stick) don't.
const FILE_PERSISTENT_ACLS: u32 = 0x8;

/// A path as Windows takes it: UTF-16, NUL-ended.
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// A NUL-ended string Windows allocated (`LocalAlloc`), read and freed.
///
/// # Safety
/// `text` is null, or a NUL-ended UTF-16 string Windows allocated for the caller, not used again.
unsafe fn taken_string(text: *mut u16) -> String {
    use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
    if text.is_null() {
        return String::new();
    }
    let mut length = 0;
    // SAFETY: a NUL-ended string (the caller's promise); read up to its NUL.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` u16s were just read as part of the string.
    let read = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
    // SAFETY: Windows allocated it for the caller, and it's freed once, here.
    unsafe { LocalFree(text as HLOCAL) };
    read
}

/// A security descriptor Windows allocated, freed when dropped.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    /// One made from its SDDL text (`D:P(A;OICI;FA;;;SY)`).
    fn from_text(text: &str) -> io::Result<Descriptor> {
        use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
        let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let mut made: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: a NUL-ended string, a local for the descriptor Windows allocates (freed by `Drop`), and null for its
        // size, which isn't wanted.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), SDDL_REVISION_1, &mut made, null_mut()) } == 0 || made.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor(made))
    }

    /// A file's or folder's own, its access list only.
    fn of(name: &[u16]) -> io::Result<Descriptor> {
        use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        let mut found: PSECURITY_DESCRIPTOR = null_mut();
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: a NUL-ended path; nulls for the owner, group and audit list, which aren't asked for; locals for the
        // access list (inside the descriptor) and the descriptor Windows allocates (freed by `Drop`).
        let error = unsafe {
            GetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), &mut dacl, null_mut(), &mut found)
        };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        Ok(Descriptor(found))
    }

    /// Its access list as SDDL text (`D:PAI(A;OICI;FA;;;S-1-5-21-…)(A;OICI;FA;;;SY)`), as Windows writes it.
    fn access_text(&self) -> io::Result<String> {
        use windows_sys::Win32::Security::Authorization::{ConvertSecurityDescriptorToStringSecurityDescriptorW, SDDL_REVISION_1};
        let mut text: *mut u16 = null_mut();
        // SAFETY: a descriptor this struct owns, plain values, a local for the string Windows allocates, and null for
        // its length, which isn't wanted.
        let ok = unsafe { ConvertSecurityDescriptorToStringSecurityDescriptorW(self.0, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut text, null_mut()) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the string Windows just allocated for us.
        Ok(unsafe { taken_string(text) })
    }

    /// Its access list, inside it (valid while it lives).
    fn access_list(&self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted) = (0, 0);
        let mut dacl: *mut ACL = null_mut();
        // SAFETY: a descriptor this struct owns, and locals to write into.
        if unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut dacl, &mut defaulted) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if present == 0 || dacl.is_null() {
            return Err(io::Error::other("the access list made has no entries"));
        }
        Ok(dacl)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::{HLOCAL, LocalFree};
        // SAFETY: Windows allocated it for this struct, and it's freed once, here.
        unsafe { LocalFree(self.0 as HLOCAL) };
    }
}

/// Whether the file system `name` is on keeps access lists (NTFS, ReFS: not FAT or exFAT).
fn keeps_access_lists(name: &[u16]) -> io::Result<bool> {
    use windows_sys::Win32::Storage::FileSystem::{GetVolumeInformationW, GetVolumePathNameW};
    // A volume's own path is never longer than a path on it, with its last `\`
    let mut root = vec![0u16; name.len() + 1];
    let size = u32::try_from(root.len()).unwrap_or(u32::MAX);
    // SAFETY: a NUL-ended path, and a buffer of exactly the length given.
    if unsafe { GetVolumePathNameW(name.as_ptr(), root.as_mut_ptr(), size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut flags = 0u32;
    // SAFETY: the NUL-ended root just written, nulls and zero sizes for what isn't wanted, and a local for the flags.
    let ok = unsafe { GetVolumeInformationW(root.as_ptr(), null_mut(), 0, null_mut(), null_mut(), &mut flags, null_mut(), 0) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(flags & FILE_PERSISTENT_ACLS != 0)
}

/// An access list's SDDL text taken apart: whether it's protected (nothing inherited: `P` among its flags), and its
/// entries as written, sorted.
fn access_parts(text: &str) -> (bool, Vec<&str>) {
    let rest = text.strip_prefix("D:").unwrap_or_default();
    let (flags, entries) = rest.split_at(rest.find('(').unwrap_or(rest.len()));
    let mut entries: Vec<&str> = entries.split(')').map(|entry| entry.trim_start_matches('(')).filter(|entry| !entry.is_empty()).collect();
    entries.sort_unstable();
    (flags.contains('P'), entries)
}

/// `path` only this user's and SYSTEM's to reach: an access list of its own giving the two full control, nothing
/// inherited from the folder it's in (a drive's root gives every account in), and for a folder (`folder`) inherited by
/// everything in it, what's there already and what's made later. `Ok(true)` when it changed; `Ok(false)` when it was so
/// already, or its file system keeps no access lists (FAT, exFAT). Looked at first, so a second call changes nothing.
pub(crate) fn make_private(path: &Path, folder: bool) -> io::Result<bool> {
    use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
    let name = wide(&std::path::absolute(path)?);
    if !keeps_access_lists(&name)? {
        return Ok(false);
    }
    let sid = user_sid().ok_or_else(|| io::Error::other("Windows wouldn't say which user this is"))?;
    let inherited = if folder { "OICI" } else { "" };
    let wanted = Descriptor::from_text(&format!("D:P(A;{inherited};FA;;;{sid})(A;{inherited};FA;;;SY)"))?;
    // Compared as Windows writes each (its own names for well-known accounts, its order of flags)
    let (now, then) = (Descriptor::of(&name)?.access_text()?, wanted.access_text()?);
    let (protected, entries) = access_parts(&now);
    if protected && entries == access_parts(&then).1 {
        return Ok(false);
    }
    let list = wanted.access_list()?;
    // SAFETY: a NUL-ended path; nulls for the owner, group and audit list, which aren't changed; an access list inside
    // `wanted`, which lives past the call.
    let error = unsafe {
        SetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, null_mut(), null_mut(), list, null())
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    Ok(true)
}

/// `path`'s access list as SDDL text, for the tests.
#[cfg(test)]
fn access_text(path: &Path) -> io::Result<String> {
    Descriptor::of(&wide(&std::path::absolute(path)?))?.access_text()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// `icacls`' own words for a path's access list: Windows' tool, apart from this module's reading.
    fn icacls(path: &Path) -> String {
        let out = std::process::Command::new("icacls").arg(path).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A path's access list taken apart, owned.
    fn parts(path: &Path) -> (bool, Vec<String>) {
        let text = super::access_text(path).unwrap();
        let (protected, entries) = super::access_parts(&text);
        (protected, entries.into_iter().map(str::to_string).collect())
    }

    /// Access list entries (`(A;;FA;;;S-1-5-…)(A;;FA;;;SY)`) as Windows writes them back, sorted: its own names for
    /// the accounts it knows, as `make_private` compares them. GitHub's Windows runner runs as the built-in
    /// Administrator, whose SID Windows writes `LA` (25 December 2026).
    fn written(entries: &str) -> Vec<String> {
        let text = super::Descriptor::from_text(&format!("D:{entries}")).unwrap().access_text().unwrap();
        super::access_parts(&text).1.into_iter().map(str::to_string).collect()
    }

    #[test]
    fn an_access_lists_text_is_taken_apart_into_whether_its_protected_and_its_entries() {
        let (protected, entries) = super::access_parts("D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;S-1-5-21-1-2-3-1001)");
        assert!(protected);
        assert_eq!(entries, ["A;OICI;FA;;;S-1-5-21-1-2-3-1001", "A;OICI;FA;;;SY"]);
        assert!(!super::access_parts("D:AI(A;OICIID;FA;;;SY)").0, "inherited: not protected");
        assert_eq!(super::access_parts("D:NO_ACCESS_CONTROL"), (false, vec![]), "no list at all lets everyone in");
        assert_eq!(super::access_parts(""), (false, vec![]));
    }

    /// The audit of 7 December 2026, H3: a data folder outside the user's profile (a portable copy, one moved to
    /// another drive) took its drive's access list, which lets every account on the PC read and change it (the
    /// database with the bot's token in it). Made private, only this user and SYSTEM are in its list and in its files',
    /// nothing inherited from above, and a file made there later is theirs alone too. Only a folder of this test's own.
    #[test]
    fn a_folder_made_private_is_this_users_and_systems_alone_and_so_is_everything_in_it() {
        let root = std::env::temp_dir().join(format!("huragok-private-acl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("data folder");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("huragok.db"), b"before").unwrap();
        // Every account let in, inherited by what's in it, as a drive's root gives them
        let open = std::process::Command::new("icacls").arg(&root).args(["/grant", "*S-1-5-11:(OI)(CI)M"]).output().unwrap();
        assert!(open.status.success(), "{}", String::from_utf8_lossy(&open.stdout));
        assert!(icacls(&folder.join("huragok.db")).contains("NT AUTHORITY\\Authenticated Users:(I)(M)"), "{}", icacls(&folder.join("huragok.db")));
        let sid = super::user_sid().unwrap();
        assert!(super::make_private(&folder, true).unwrap(), "changed");
        assert_eq!(parts(&folder), (true, written(&format!("(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)"))), "nothing inherited, the two alone");
        // icacls says the same: no Authenticated Users, no Users, nothing inherited ("(I)") on the folder
        let said = icacls(&folder);
        assert!(!said.contains("Authenticated Users") && !said.contains("BUILTIN\\Users") && !said.contains("(I)"), "{said}");
        assert!(said.contains("NT AUTHORITY\\SYSTEM:(OI)(CI)(F)"), "{said}");
        // The file there already, and one made after: only the two, inherited from the folder
        std::fs::write(folder.join("made after.txt"), b"after").unwrap();
        for file in [folder.join("huragok.db"), folder.join("made after.txt")] {
            assert_eq!(parts(&file).1, written(&format!("(A;ID;FA;;;{sid})(A;ID;FA;;;SY)")), "{}", file.display());
            assert!(!icacls(&file).contains("Authenticated Users"), "{}", icacls(&file));
        }
        assert_eq!(std::fs::read(folder.join("huragok.db")).unwrap(), b"before", "still this user's to read");
        assert!(!super::make_private(&folder, true).unwrap(), "private already: nothing changed");
        // A file on its own (an export written elsewhere): the two, nothing inherited
        let file = root.join("export.db.zst");
        std::fs::write(&file, b"secrets").unwrap();
        assert!(super::make_private(&file, false).unwrap());
        assert_eq!(parts(&file), (true, written(&format!("(A;;FA;;;{sid})(A;;FA;;;SY)"))));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Windows writes some accounts by its own short names, never their SIDs: this computer's built-in Administrator
    /// (its own SID's computer part, then 500) as `LA`, SYSTEM as `SY`. GitHub's Windows runner runs as that account
    /// (25 December 2026), so its own entries read `LA`: an entry is compared as Windows writes it, never as the SID's
    /// text. A user's SID that isn't this computer's account (a domain's) can't say, and is left out.
    #[test]
    fn the_built_in_administrators_entry_is_written_la_and_compared_as_windows_writes_it() {
        assert_eq!(written("(A;;FA;;;S-1-5-18)"), ["A;;FA;;;SY"]);
        let sid = super::user_sid().unwrap();
        let Some((computer, _)) = sid.rsplit_once('-') else { panic!("{sid}") };
        let administrator = format!("{computer}-500");
        let mine = written(&format!("(A;;FA;;;{administrator})"));
        if mine != ["A;;FA;;;LA"] {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "skipped: this account's SID isn't this computer's own (a domain's?), so its 500 isn't the built-in Administrator");
            return;
        }
        assert_eq!(written(&format!("(A;OICI;FA;;;{administrator})(A;OICI;FA;;;SY)")), ["A;OICI;FA;;;LA", "A;OICI;FA;;;SY"]);
    }

    #[test]
    fn this_users_sid_is_the_one_windows_names() {
        let sid = super::user_sid().expect("a SID");
        assert!(sid.starts_with("S-1-5-"), "{sid}");
        // whoami says the same
        let whoami = std::process::Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]).output().unwrap();
        assert!(String::from_utf8_lossy(&whoami.stdout).contains(&sid), "{sid}");
    }

    /// The audit of 7 December 2026, H5: a command talks to a named pipe only when this same user serves it. The user
    /// a process runs as is read from its token: this process's is this user's; Windows' own (the System process,
    /// number 4) never is, read or not.
    #[test]
    fn the_user_a_process_runs_as_is_read_and_another_accounts_is_never_this_users() {
        let me = super::user_sid().unwrap();
        assert_eq!(super::process_user(std::process::id()).as_deref(), Some(me.as_str()));
        assert_ne!(super::process_user(4).as_deref(), Some(me.as_str()), "the System process");
        assert_eq!(super::process_user(u32::MAX - 3), None, "no such process");
    }

    /// The judgement: the server process's user decides when it can be read (another user's process is refused
    /// whoever owns the pipe); only when it can't be read does the pipe's owner, which must be this user. Nothing
    /// is this user's when their own SID is unknown.
    #[test]
    fn a_pipe_is_this_users_only_when_its_server_runs_as_them_or_else_they_own_it() {
        let (me, other) = ("S-1-5-21-1-2-3-1001", "S-1-5-21-1-2-3-1002");
        assert!(super::judged(Some(me), Some(me), || None), "served by this user");
        assert!(!super::judged(Some(me), Some(other), || Some(me.into())), "another user's server, whoever owns the pipe");
        assert!(!super::judged(Some(me), Some("S-1-5-18"), || Some(me.into())), "SYSTEM's isn't the user's either");
        assert!(super::judged(Some(me), None, || Some(me.into())), "the server can't be read: the owner is this user");
        assert!(!super::judged(Some(me), None, || Some(other.into())), "the server can't be read: another's pipe");
        assert!(!super::judged(Some(me), None, || None), "neither can be read: refused");
        assert!(!super::judged(None, Some(me), || Some(me.into())), "this user unknown: refused");
    }
}
