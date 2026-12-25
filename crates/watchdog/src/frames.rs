//! How a server keeps up, from its console's `health` reply (Project Reclaimer 0.10 and later): the watchdog's second
//! frame-rate source beside the server's own "falling behind" log lines, and what the window shows (P27; behaviour
//! from ONI RCON's spec, `design/oni-rcon/06`, "Frame rate over RCON `health`").
//!
//! **As 0.10.12 answers it** (3 December 2026, a hidden server of E8's own with two headless players,
//! `design/health-and-stats.md`): `frame_rate` and the frame times (`frame_ms_p50`, `frame_ms_p99`, `frame_ms_max`)
//! over the last minute, 0 in an empty lobby; `seconds_behind_last_minute`, the very seconds its log line counts
//! ("Server falling behind: under 54 frames a second for 33 of the last 60 seconds …" came with
//! `seconds_behind_last_minute: 33` and `falling_behind: true`); `upload_bytes_per_second`,
//! `download_bytes_per_second`, `memory_mb`, `players`. Its fields are guarded by the console reader
//! (`rcon::known::HEALTH`); a value that isn't a number here is left out, never guessed.

use serde_json::Value;

/// What one `health` reply says. Every figure is optional: one that's missing or isn't a number is left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frames {
    /// Frames a second over the last minute with players on; 0 in an empty lobby (idle).
    pub frame_rate: Option<f64>,
    /// The median frame, ms.
    pub p50_ms: Option<f64>,
    /// The 99th percentile frame, ms.
    pub p99_ms: Option<f64>,
    /// The longest frame, ms.
    pub longest_ms: Option<f64>,
    /// Seconds of the last minute under the pace: what its log's "falling behind" line counts.
    pub behind_seconds: Option<u32>,
    /// The server says it's falling behind.
    pub falling_behind: Option<bool>,
    /// Bytes a second sent.
    pub upload: Option<f64>,
    /// Bytes a second received.
    pub download: Option<f64>,
    /// Players on.
    pub players: Option<u32>,
    /// The memory it says it uses, MB.
    pub memory_mb: Option<f64>,
}

fn number(data: &Value, key: &str) -> Option<f64> {
    data.get(key).and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= 0.0)
}

fn whole(data: &Value, key: &str) -> Option<u32> {
    number(data, key).map(|n| n.min(f64::from(u32::MAX)) as u32)
}

impl Frames {
    /// The `health` reply's data (or status.json's `health`). `None` when it holds no frame rate at all.
    pub fn read(data: &Value) -> Option<Frames> {
        let frames = Frames {
            frame_rate: number(data, "frame_rate"),
            p50_ms: number(data, "frame_ms_p50"),
            p99_ms: number(data, "frame_ms_p99"),
            longest_ms: number(data, "frame_ms_max"),
            behind_seconds: whole(data, "seconds_behind_last_minute"),
            falling_behind: data.get("falling_behind").and_then(Value::as_bool),
            upload: number(data, "upload_bytes_per_second"),
            download: number(data, "download_bytes_per_second"),
            players: whole(data, "players"),
            memory_mb: number(data, "memory_mb"),
        };
        frames.frame_rate.is_some().then_some(frames)
    }

    /// An empty lobby: the server reports 0 frames a second with nobody on.
    pub fn idle(&self) -> bool {
        self.frame_rate.is_some_and(|rate| rate <= 0.0)
    }

    /// Of the last minute spent falling behind, 0 to 1: what a log line's "for S of the last N seconds" gives.
    pub fn share_behind(&self) -> Option<f64> {
        self.behind_seconds.map(|seconds| (f64::from(seconds) / 60.0).min(1.0))
    }

    /// In a few words, as the window shows it: `59 fps · p99 17.2 ms · longest 29.9 ms`, or `idle`.
    pub fn words(&self) -> String {
        let Some(rate) = self.frame_rate else { return String::new() };
        if self.idle() {
            return "idle".into();
        }
        let mut parts = vec![format!("{rate:.0} fps")];
        if let Some(p99) = self.p99_ms.filter(|ms| *ms > 0.0) {
            parts.push(format!("p99 {p99:.1} ms"));
        }
        if let Some(longest) = self.longest_ms.filter(|ms| *ms > 0.0) {
            parts.push(format!("longest {longest:.1} ms"));
        }
        if let Some(seconds) = self.behind_seconds.filter(|s| *s > 0) {
            parts.push(format!("behind {seconds} s of the last minute"));
        }
        parts.join(" · ")
    }

    /// Its traffic in a few words: `up 3.3 KB/s · down 1.2 KB/s` (empty when not said).
    pub fn traffic(&self) -> String {
        let mut parts = Vec::new();
        if let Some(up) = self.upload {
            parts.push(format!("up {}", rate(up)));
        }
        if let Some(down) = self.download {
            parts.push(format!("down {}", rate(down)));
        }
        parts.join(" · ")
    }
}

/// Bytes a second as people read them: B/s under 1,000, KB/s under 1,000,000, else MB/s, one place.
pub fn rate(bytes: f64) -> String {
    if bytes < 1_000.0 {
        format!("{bytes:.0} B/s")
    } else if bytes < 1_000_000.0 {
        format!("{:.1} KB/s", bytes / 1_000.0)
    } else {
        format!("{:.1} MB/s", bytes / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 0.10.12's reply in a game with two players, 3 December 2026 (trimmed of fields not read).
    fn in_game() -> Value {
        json!({"download_bytes_per_second": 5562.844431518558, "falling_behind": true, "frame_ms_max": 1495.4681,
               "frame_ms_p50": 16.645699999999998, "frame_ms_p99": 17.3724, "frame_rate": 58.50926600524307,
               "max_players": 16, "memory_mb": 1772, "phase": "in_game", "players": 2,
               "seconds_behind_last_minute": 33, "upload_bytes_per_second": 3344.4696001976604, "version": "0.10.12"})
    }

    #[test]
    fn a_health_reply_reads_as_0_10_12_gives_it() {
        let frames = Frames::read(&in_game()).expect("a frame rate");
        assert_eq!(frames.behind_seconds, Some(33));
        assert_eq!(frames.falling_behind, Some(true));
        assert_eq!(frames.players, Some(2));
        assert_eq!(frames.memory_mb, Some(1772.0));
        assert!((frames.share_behind().unwrap() - 0.55).abs() < 1e-9);
        assert_eq!(frames.words(), "59 fps · p99 17.4 ms · longest 1495.5 ms · behind 33 s of the last minute");
        assert_eq!(frames.traffic(), "up 3.3 KB/s · down 5.6 KB/s");
    }

    #[test]
    fn an_empty_lobby_is_idle_and_odd_values_are_left_out() {
        let lobby = json!({"frame_rate": 0.0, "frame_ms_p99": 0.0, "seconds_behind_last_minute": 0, "players": 0});
        let frames = Frames::read(&lobby).unwrap();
        assert!(frames.idle());
        assert_eq!(frames.words(), "idle");
        let odd = json!({"frame_rate": "fast", "seconds_behind_last_minute": -4});
        assert_eq!(Frames::read(&odd), None, "no frame rate, nothing read");
        let odd = json!({"frame_rate": 60, "seconds_behind_last_minute": "lots", "falling_behind": 1});
        let frames = Frames::read(&odd).unwrap();
        assert_eq!((frames.behind_seconds, frames.falling_behind), (None, None));
        assert_eq!(rate(999.0), "999 B/s");
        assert_eq!(rate(2_500_000.0), "2.5 MB/s");
    }
}
