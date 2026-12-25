//! Linux and macOS: signals, nice values and the effective user, through `rustix` (no unsafe code here).

use std::io;

use rustix::process::{Pid, Signal};

fn pid(number: u32) -> io::Result<Pid> {
    i32::try_from(number).ok().and_then(Pid::from_raw).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
}

/// SIGINT to that one process: `dedicated`'s clean stop ("asked to stop: stopping every server").
pub(crate) fn interrupt(number: u32) -> io::Result<()> {
    Ok(rustix::process::kill_process(pid(number)?, Signal::INT)?)
}

/// SIGKILL to that one process.
pub(crate) fn kill(number: u32) -> io::Result<()> {
    Ok(rustix::process::kill_process(pid(number)?, Signal::KILL)?)
}

/// SIGTERM to whatever is left in the process group `number` led (a server's own group, numbered as it was).
pub(crate) fn end_group(number: u32) -> io::Result<()> {
    Ok(rustix::process::kill_process_group(pid(number)?, Signal::TERM)?)
}

/// Its nice value. (`getpriority` can rightly answer -1; rustix tells that apart from a failure.)
pub(crate) fn nice(number: u32) -> io::Result<i32> {
    Ok(rustix::process::getpriority_process(Some(pid(number)?))?)
}

/// Sets its nice value. Lowering it (a higher priority) needs root, or CAP_SYS_NICE on Linux.
pub(crate) fn set_nice(number: u32, nice: i32) -> io::Result<()> {
    Ok(rustix::process::setpriority_process(Some(pid(number)?), nice)?)
}

/// Huragok runs as root.
pub(crate) fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Linux: Huragok may raise a priority without being root (CAP_SYS_NICE, capability 23: Docker's `--cap-add
/// SYS_NICE`).
pub(crate) fn has_sys_nice() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else { return false };
    status
        .lines()
        .find_map(|line| line.strip_prefix("CapEff:"))
        .and_then(|value| u64::from_str_radix(value.trim(), 16).ok())
        .is_some_and(|caps| caps >> 23 & 1 == 1)
}

/// macOS: the file carries `com.apple.quarantine` (a web browser's download, and what was unpacked from one).
#[cfg(target_os = "macos")]
pub(crate) fn quarantined(path: &std::path::Path) -> bool {
    rustix::fs::getxattr_query(path, crate::program::QUARANTINE).is_ok()
}

/// Only macOS has the quarantine.
#[cfg(not(target_os = "macos"))]
pub(crate) fn quarantined(_path: &std::path::Path) -> bool {
    false
}
