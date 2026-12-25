//! How a server's console client paces its tries to connect again (P5; behaviour from ONI RCON's spec,
//! `design/oni-rcon/02`, "Connection states, reconnect backoff, jitter"): from 2 s, doubling to 60 s, each wait with a
//! random few seconds more so a fleet that dropped together doesn't come back in step, and at most 8 servers signing
//! in at once across the whole fleet ([`SIGN_INS`]). Pure but for the random roll ([`roll`]), so it's tested as a
//! table.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;

/// The first wait after a failed or dropped connection.
pub const FIRST: Duration = Duration::from_secs(2);
/// The longest wait: it doubles up to here and stays.
pub const LONGEST: Duration = Duration::from_secs(60);
/// Servers signing in at once, at most, across the fleet.
pub const AT_ONCE: usize = 8;
/// A link that held this long was a good one: the next wait starts again from [`FIRST`].
pub const HELD: Duration = Duration::from_secs(60);

/// The sign-ins under way across the fleet: each client holds one of its 8 permits from opening the connection until
/// the console has answered its sign-in.
pub static SIGN_INS: Semaphore = Semaphore::const_new(AT_ONCE);

/// One server's waits between tries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pacing {
    tries: u32,
}

impl Pacing {
    /// The wait before the next try, without its jitter: 2, 4, 8, 16, 32, then 60 s.
    pub fn base(&self) -> Duration {
        let doubled = FIRST.as_secs().saturating_mul(1u64.checked_shl(self.tries).unwrap_or(u64::MAX));
        Duration::from_secs(doubled.min(LONGEST.as_secs()))
    }

    /// The wait before the next try, `roll` (any number, [`roll`]'s) choosing its jitter; the one after is longer.
    pub fn next(&mut self, roll: u64) -> Duration {
        let base = self.base();
        if base < LONGEST {
            self.tries += 1;
        }
        base + jitter(base, roll)
    }

    /// Straight to the longest wait (every spot on the console taken: trying again soon won't help).
    pub fn longest(&mut self) {
        while self.base() < LONGEST {
            self.tries += 1;
        }
    }

    /// From the start again (signed in, and the link held).
    pub fn reset(&mut self) {
        self.tries = 0;
    }
}

/// The random part of a wait: whole seconds from 0 to half of `base`, as `roll` picks.
pub fn jitter(base: Duration, roll: u64) -> Duration {
    Duration::from_secs(roll % (base.as_secs() / 2 + 1))
}

/// A random number for [`Pacing::next`]: the standard library's own random keys over a counter, so no two calls (or
/// clients, or runs) roll alike.
pub fn roll() -> u64 {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    RandomState::new().hash_one(COUNT.fetch_add(1, Ordering::Relaxed))
}
