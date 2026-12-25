//! The computer's free memory, watched with hysteresis (P28; behaviour from ONI RCON's spec, `design/oni-rcon/06`,
//! "HOST panel": alert under the limit, re-armed only once back above 1.1 times it). One for the whole computer, told
//! what's available once a minute by the service (`sysinfo`, on Windows, Linux and macOS alike); never a container's
//! or a remote machine's (dropped with docker, P28).
//!
//! ```text
//!   let mut free = FreeMemory::default();
//!   free.look(available_mb, settings.min_free_mb) -> Option<Memory>   // Low once on the way down, Back once over 1.1×
//! ```
//!
//! With the limit 1024: 900 is low (said); 800 says nothing more; 1050 is still low; 1500 is back (said); 500 is low
//! again (said again).

/// The share above the limit memory must climb back over before going under it is said again.
pub const REARM: f64 = 1.1;

/// What changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    /// Available memory went under the limit.
    Low {
        /// MB available now.
        available_mb: u64,
        /// The limit, MB.
        limit_mb: u64,
    },
    /// It climbed back over [`REARM`] times the limit.
    Back {
        /// MB available now.
        available_mb: u64,
        /// The limit, MB.
        limit_mb: u64,
    },
}

impl Memory {
    /// In words, for the log and the window.
    pub fn words(&self) -> String {
        match self {
            Memory::Low { available_mb, limit_mb } => format!(
                "this computer is short of memory: {available_mb} MB available, under the {limit_mb} MB limit \
                 (watchdog.min_free_mb). Servers may slow down or crash; closing other programs, or running fewer \
                 servers, frees some"
            ),
            Memory::Back { available_mb, limit_mb } => {
                format!("this computer has memory to spare again: {available_mb} MB available (the limit is {limit_mb} MB)")
            }
        }
    }
}

/// The computer's free memory, as last judged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FreeMemory {
    low: bool,
}

impl FreeMemory {
    /// Whether it's low now (said, and not back over [`REARM`] times the limit since).
    pub fn low(&self) -> bool {
        self.low
    }

    /// What's available now, against `limit_mb` (0: never checked, and nothing is low).
    pub fn look(&mut self, available_mb: u64, limit_mb: u64) -> Option<Memory> {
        if limit_mb == 0 {
            self.low = false;
            return None;
        }
        if !self.low && available_mb < limit_mb {
            self.low = true;
            return Some(Memory::Low { available_mb, limit_mb });
        }
        if self.low && available_mb as f64 >= limit_mb as f64 * REARM {
            self.low = false;
            return Some(Memory::Back { available_mb, limit_mb });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_the_limit_is_said_once_and_again_only_after_climbing_over_a_tenth_above_it() {
        let mut free = FreeMemory::default();
        let said: Vec<Option<&str>> = [3000, 900, 800, 1050, 1126, 1127, 500, 400]
            .into_iter()
            .map(|mb| {
                free.look(mb, 1024).map(|m| match m {
                    Memory::Low { .. } => "low",
                    Memory::Back { .. } => "back",
                })
            })
            .collect();
        // 1024 × 1.1 = 1126.4: 1126 isn't over it, 1127 is
        assert_eq!(said, [None, Some("low"), None, None, None, Some("back"), Some("low"), None]);
        assert!(free.low());
    }

    #[test]
    fn a_limit_of_0_checks_nothing_and_lets_go_of_a_low() {
        let mut free = FreeMemory::default();
        assert_eq!(free.look(10, 0), None);
        assert!(free.look(10, 1024).is_some());
        assert_eq!(free.look(10, 0), None);
        assert!(!free.low());
        let low = Memory::Low { available_mb: 900, limit_mb: 1024 }.words();
        assert!(low.contains("900 MB available, under the 1024 MB limit"), "{low}");
    }
}
