//! The two clocks (X11). Every wait is measured on the monotonic clock ([`Mono`]), which never jumps when the
//! computer's clock is set. The wall clock (a [`Timestamp`]) is for what's stored and for times of day, read in the
//! local time zone the caller hands over, so a daily restart still fires on the night the clocks change and close to
//! midnight.

use std::fmt;
use std::ops::{Add, Sub};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// A moment on the monotonic clock: milliseconds from an origin the caller picks (Huragok's own start, say). It can
/// be before that origin: a server that was already running when Huragok started began before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mono(i64);

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

impl Mono {
    /// `ms` milliseconds after the origin.
    pub const fn from_millis(ms: i64) -> Mono {
        Mono(ms)
    }

    /// `seconds` after the origin.
    pub const fn from_secs(seconds: i64) -> Mono {
        Mono(seconds.saturating_mul(1000))
    }

    /// Milliseconds after the origin (negative before it).
    pub const fn as_millis(self) -> i64 {
        self.0
    }

    /// `instant`, against the origin the caller picked.
    pub fn of(instant: Instant, origin: Instant) -> Mono {
        match instant.checked_duration_since(origin) {
            Some(after) => Mono(millis(after)),
            None => Mono(-millis(origin.duration_since(instant))),
        }
    }

    /// How long after `earlier` this is: zero when it isn't after it.
    pub fn since(self, earlier: Mono) -> Duration {
        Duration::from_millis(u64::try_from(self.0.saturating_sub(earlier.0)).unwrap_or(0))
    }
}

impl Add<Duration> for Mono {
    type Output = Mono;
    fn add(self, duration: Duration) -> Mono {
        Mono(self.0.saturating_add(millis(duration)))
    }
}

impl Sub<Duration> for Mono {
    type Output = Mono;
    fn sub(self, duration: Duration) -> Mono {
        Mono(self.0.saturating_sub(millis(duration)))
    }
}

/// Now, on both clocks, with the local time zone the times of day are read in.
#[derive(Clone, Debug)]
pub struct Now {
    /// The monotonic clock: every wait.
    pub mono: Mono,
    /// The wall clock: what's stored, and times of day.
    pub wall: Timestamp,
    /// The host's time zone (`TimeZone::system()` in the service).
    pub zone: TimeZone,
}

impl Now {
    /// Now, from its parts.
    pub fn new(mono: Mono, wall: Timestamp, zone: TimeZone) -> Now {
        Now { mono, wall, zone }
    }

    /// The local calendar date.
    pub fn date(&self) -> Date {
        self.zone.to_datetime(self.wall).date()
    }

    /// How long until `at` on the wall clock: zero once it's past.
    pub fn until(&self, at: Timestamp) -> Duration {
        Duration::try_from(at.duration_since(self.wall)).unwrap_or(Duration::ZERO)
    }

    /// How long ago `at` was on the wall clock: zero if it's still to come.
    pub fn since(&self, at: Timestamp) -> Duration {
        Duration::try_from(self.wall.duration_since(at)).unwrap_or(Duration::ZERO)
    }

    /// `at` as the host's clock on the wall reads it: `"03:41"`.
    pub fn clock_text(&self, at: Timestamp) -> String {
        let local = self.zone.to_datetime(at);
        format!("{:02}:{:02}", local.hour(), local.minute())
    }
}

/// A time of day on the 24-hour clock, for the daily restart (`daily_restart = "04:00"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DailyTime {
    /// 0-23.
    pub hour: i8,
    /// 0-59.
    pub minute: i8,
}

impl DailyTime {
    /// `"04:00"`, `" 4:00 "`; `""` is no daily restart. Anything else is a mistake, said the way the host reads it.
    pub fn parse(text: &str) -> Result<Option<DailyTime>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let wrong = || format!("'{text}' isn't a time of day; use the 24-hour clock, like \"04:00\"");
        let (hours, minutes) = text.split_once(':').ok_or_else(wrong)?;
        let digits =
            |part: &str, sizes: &[usize]| sizes.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        if !digits(hours, &[1, 2]) || !digits(minutes, &[2]) {
            return Err(wrong());
        }
        let (hour, minute): (i8, i8) = (hours.parse().map_err(|_| wrong())?, minutes.parse().map_err(|_| wrong())?);
        if hour > 23 || minute > 59 {
            return Err(wrong());
        }
        Ok(Some(DailyTime { hour, minute }))
    }

    /// The instant this time comes on `day` in `zone`. On the night the clocks go forward a time inside the skipped
    /// hour (01:30) comes an hour later on the clock, at the same instant as the old offset would have it; on the
    /// night they go back, the first of the two. Either way it's one instant a day, so it fires.
    pub fn on(self, day: Date, zone: &TimeZone) -> Option<Timestamp> {
        zone.to_timestamp(day.at(self.hour, self.minute, 0, 0)).ok()
    }

    /// When it next comes: today's, or tomorrow's once today's has gone.
    pub fn next(self, now: &Now) -> Option<Timestamp> {
        let today = now.date();
        match self.on(today, &now.zone) {
            Some(slot) if slot > now.wall => Some(slot),
            _ => self.on(today.tomorrow().ok()?, &now.zone),
        }
    }
}

impl fmt::Display for DailyTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}
