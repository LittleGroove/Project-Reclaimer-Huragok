//! One Huragok per data folder: an OS lock on a file in it (04, the inventory's "an OS single-instance lock"). The
//! system holds it for the process and lets go when it ends, however it ends: there's nothing stale to clean up, and
//! two starting at the same moment can't both win (the Python version needed hard links, a takeover mark and a 3 s
//! tolerance for that, `lock.py:38-45, 81-211`).

use std::fs::{File, OpenOptions, TryLockError};
use std::io;

use crate::places::DataFolder;

/// The lock, held while this lives.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

/// Why the lock wasn't taken.
#[derive(Debug)]
pub enum Refused {
    /// Another Huragok runs for this data folder.
    Held,
    /// The file couldn't be opened or locked.
    Io(io::Error),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Held => f.write_str("Huragok is already running for this data folder"),
            Refused::Io(error) => write!(f, "couldn't take the data folder's lock: {error}"),
        }
    }
}

fn open(data: &DataFolder) -> io::Result<File> {
    std::fs::create_dir_all(data.root())?;
    OpenOptions::new().create(true).truncate(false).read(true).write(true).open(data.lock())
}

/// Takes the data folder's lock for this process.
pub fn take(data: &DataFolder) -> Result<Lock, Refused> {
    let file = open(data).map_err(Refused::Io)?;
    match file.try_lock() {
        Ok(()) => Ok(Lock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(Refused::Held),
        Err(TryLockError::Error(error)) => Err(Refused::Io(error)),
    }
}

/// Whether a Huragok holds the data folder's lock now (a look: taken and let go at once). `status` trusts this over
/// a connection that doesn't answer.
pub fn held(data: &DataFolder) -> bool {
    if !data.lock().exists() {
        return false;
    }
    let Ok(file) = OpenOptions::new().read(true).write(true).open(data.lock()) else { return false };
    match file.try_lock() {
        Ok(()) => {
            let _ = file.unlock();
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_cant_be_won_twice_and_is_let_go_with_its_holder() {
        let root = std::env::temp_dir().join(format!("huragok-lock-test-{}", std::process::id()));
        let data = DataFolder::new(&root);
        assert!(!held(&data));
        let first = take(&data).expect("the first takes it");
        assert!(matches!(take(&data), Err(Refused::Held)), "never twice");
        assert!(held(&data));
        drop(first);
        assert!(!held(&data));
        let again = take(&data).expect("free once its holder let go");
        drop(again);
        let _ = std::fs::remove_dir_all(&root);
    }
}
