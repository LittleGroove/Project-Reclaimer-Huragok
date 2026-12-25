//! Whether a server reports through the relay, and where its reports go (the Python version's `StatsCapture`, without
//! its file writes: B1 passes the relay's address in the server's environment as it starts, so nothing is put back).
//!
//! - The service is where the server would report on its own: its `stats_server`, as the program reads it (a
//!   `RECLAIMER_DEDICATED_STATS_SERVER` where Huragok runs wins over its `dedicated.toml`); with none set (the
//!   project's public service), the one its `server.log` says (0.10.12: `this build's defaults: stats <url>`; any
//!   version: `[stats] reporting to <url> as …` from a run that wasn't relayed), kept in `stats_relay.upstream`. A
//!   relay's address is never taken for it.
//! - `"off"`: it reports nowhere, and is left alone. Not known yet: it starts reporting on its own this time, and
//!   through the relay once its log has said where.
//! - Giving up: two game reports in a row the service turned down (a 4xx, not "busy" or "too many") and the relay
//!   stands aside for that server for good (`gave_up`, `why`): players' ranks come first. A lookup's answer never
//!   counts (0.10.9's `GET /v1/unlocks/revision` is answered 404, and stopped every live relay on 22 November 2026),
//!   nor does a service that can't be reached. A give-up holds only while the server reports to that service: one
//!   reporting somewhere else now goes back on (a live install, 25 November 2026: a new server took the name of one
//!   the public 0.9 service had turned down, and its games were left out without a word).
//! - Whatever can't be done never holds a server up: it starts reporting on its own, and why is said once.

use db::rusqlite::{Connection, OptionalExtension, Result, params};

use crate::relay::{is_report, relayed, same_service};

/// The variable the program reads its `stats_server` from, over its file.
pub const VARIABLE: &str = "RECLAIMER_DEDICATED_STATS_SERVER";
/// Game reports turned down in a row before the relay stands aside for a server.
pub const REFUSALS: u32 = 2;

/// A server's `stats_relay` row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RelayRow {
    /// The service its reports go to.
    pub upstream: Option<String>,
    /// The port its relay listens on (a server still running reports there).
    pub port: Option<u16>,
    /// When the relay stood aside for it for good.
    pub gave_up: Option<i64>,
    /// Why.
    pub why: Option<String>,
}

/// A server's `stats_relay` row (an empty one when it has none).
pub fn row(conn: &Connection, server: i64) -> Result<RelayRow> {
    Ok(conn
        .query_row("SELECT upstream, port, gave_up, why FROM stats_relay WHERE server = ?1", params![server], |row| {
            Ok(RelayRow {
                upstream: row.get(0)?,
                port: row.get::<_, Option<i64>>(1)?.and_then(|port| u16::try_from(port).ok()),
                gave_up: row.get(2)?,
                why: row.get(3)?,
            })
        })
        .optional()?
        .unwrap_or_default())
}

/// Every server's port kept: the relays to listen on again as Huragok starts (servers still running report there).
pub fn ports(conn: &Connection) -> Result<Vec<(i64, u16, RelayRow)>> {
    let mut statement = conn.prepare("SELECT server FROM stats_relay WHERE port IS NOT NULL ORDER BY server")?;
    let servers: Vec<i64> = statement.query_map([], |row| row.get(0))?.collect::<Result<_>>()?;
    let mut out = Vec::new();
    for server in servers {
        let kept = row(conn, server)?;
        if let Some(port) = kept.port {
            out.push((server, port, kept));
        }
    }
    Ok(out)
}

/// A server's `stats_relay` row written whole.
pub fn save(conn: &Connection, server: i64, kept: &RelayRow) -> Result<()> {
    conn.execute(
        "INSERT INTO stats_relay (server, upstream, port, gave_up, why) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (server) DO UPDATE SET upstream = excluded.upstream, port = excluded.port, gave_up = excluded.gave_up,
         why = excluded.why",
        params![server, kept.upstream, kept.port.map(i64::from), kept.gave_up, kept.why],
    )?;
    Ok(())
}

/// A server's `stats_server` as the program reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatsServer {
    /// None set, or empty: the project's public service (the program's own default).
    Default,
    /// `"off"`: it reports nowhere.
    Off,
    /// A service of the host's own.
    Named(String),
}

/// `stats_server` from a server's `dedicated.toml` text, with the variable where Huragok runs over it. A relay's address
/// left there (the Python version's, from a Huragok that didn't stop cleanly) is no service: the program's default.
pub fn stats_server(config: &str, variable: Option<&str>) -> StatsServer {
    let from_file = || -> Option<String> {
        let table: toml::Table = config.trim_start_matches('\u{feff}').parse().ok()?;
        table.get("stats_server").and_then(toml::Value::as_str).map(str::to_string)
    };
    let value = match variable.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Some(value.to_string()),
        None => from_file(),
    };
    match value.as_deref().map(str::trim) {
        None | Some("") => StatsServer::Default,
        Some(value) if value.eq_ignore_ascii_case("off") => StatsServer::Off,
        Some(value) if relayed(value) => StatsServer::Default,
        Some(value) => StatsServer::Named(value.trim_end_matches('/').to_string()),
    }
}

/// What a server's start passes, and what changed in its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Through the relay, to this service.
    Relay {
        /// The service.
        upstream: String,
    },
    /// On its own (its own `stats_server`), and why.
    Own {
        /// Why, in the host's words.
        why: String,
    },
}

/// What to do at a server's start: `on`, the relay setting; `server`, its `stats_server`; `kept`, its row, changed
/// where a give-up is taken back or the service is new. Said lines come back with it (a give-up taken back).
pub fn plan(on: bool, server: &StatsServer, kept: &mut RelayRow) -> (Plan, Option<String>) {
    if !on {
        return (Plan::Own { why: "the stats relay is off (stats.relay): it reports straight to the stats service".into() }, None);
    }
    let upstream = match server {
        StatsServer::Off => {
            return (Plan::Own { why: "its stats_server is \"off\": it reports nowhere, and is left as it is".into() }, None);
        }
        StatsServer::Named(url) => Some(url.clone()),
        StatsServer::Default => kept.upstream.clone(),
    };
    let Some(upstream) = upstream else {
        return (
            Plan::Own {
                why: "where it reports isn't known yet: it reports on its own this time, and through Huragok once its \
                      server.log has said where"
                    .into(),
            },
            None,
        );
    };
    let mut said = None;
    if kept.gave_up.is_some() {
        let refused = kept.upstream.clone().unwrap_or_default();
        if refused.is_empty() || same_service(&refused, &upstream) {
            let why = kept.why.clone().unwrap_or_else(|| "the service turned its reports down".into());
            return (Plan::Own { why: format!("the relay stood aside for good ({why}): it reports straight to the service") }, None);
        }
        said = Some(format!(
            "the stats relay is back on: it reports to {upstream} now, not to the service that turned its reports down ({refused})"
        ));
        kept.gave_up = None;
        kept.why = None;
    }
    if !upstream.starts_with("http://") {
        let why = if upstream.starts_with("https://") {
            format!("its stats service ({upstream}) is https, and the relay speaks plain http: it reports straight to it")
        } else {
            format!("its stats_server ({upstream}) isn't an http:// address: it reports on its own")
        };
        kept.upstream = Some(upstream);
        return (Plan::Own { why }, said);
    }
    kept.upstream = Some(upstream.clone());
    (Plan::Relay { upstream }, said)
}

/// What the server's log says about where it reports: `url` from `[stats] reporting to <url>` (or 0.9's `Stats
/// reporting to <url>;`), or 0.10.12's `this build's defaults: stats <url>`. A relay's address says nothing. While the
/// relay stands aside, a service other than the one that turned it down takes it back. The line to say, if any.
pub fn learned(kept: &mut RelayRow, url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() || relayed(url) || !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    if kept.gave_up.is_some() {
        let refused = kept.upstream.clone().unwrap_or_default();
        if !refused.is_empty() && same_service(&refused, url) {
            return None;
        }
        kept.gave_up = None;
        kept.why = None;
        kept.upstream = Some(url.to_string());
        return Some(format!(
            "the stats relay is back on from its next start: it reports to {url} now, not to the service that turned its reports down ({refused})"
        ));
    }
    if kept.upstream.as_deref() == Some(url) {
        return None;
    }
    let first = kept.upstream.is_none();
    kept.upstream = Some(url.to_string());
    first.then(|| format!("its reports go through Huragok from its next start (to {url})"))
}

/// Whether the service turned a game's report down: a 4xx, but not 408 or 429 (busy). A 502 (it couldn't be reached)
/// isn't either.
pub fn turned_down(status: u16) -> bool {
    (400..500).contains(&status) && status != 408 && status != 429
}

/// Reports turned down in a row, for one server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refusals {
    in_a_row: u32,
}

impl Refusals {
    /// An answer the relay passed back. `Some(why)` when this is the [`REFUSALS`]th game report in a row the service
    /// turned down: stand aside for good. Only a game's report counts; a lookup's 4xx is the service's answer (no such
    /// player, no unlocks yet), and a 502 (it couldn't be reached) or a 408 or 429 (busy) isn't a refusal.
    pub fn answered(&mut self, method: &str, path: &str, status: u16) -> Option<String> {
        if !is_report(method, path) {
            return None;
        }
        if (200..300).contains(&status) {
            self.in_a_row = 0;
            return None;
        }
        if !turned_down(status) {
            return None;
        }
        self.in_a_row += 1;
        (self.in_a_row >= REFUSALS).then(|| {
            let what = format!("{method} {}", path.split('?').next().unwrap_or(path));
            format!("the service turned down {REFUSALS} game reports in a row that came through Huragok ({status}, {what})")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_programs_stats_server_is_the_variable_over_the_file() {
        let file = "# my server\ndata = \"data\"\nstats_server = \"http://203.0.113.1:8792/\"  # where finished games go\n\n[[server]]\nname = \"One\"\n";
        assert_eq!(stats_server(file, None), StatsServer::Named("http://203.0.113.1:8792".into()));
        assert_eq!(stats_server(file, Some("off")), StatsServer::Off);
        assert_eq!(stats_server("stats_server = \"\"\n", None), StatsServer::Default);
        assert_eq!(stats_server("data = \"data\"\n[[server]]\nstats_server = \"x\"\n", None), StatsServer::Default, "a block's own isn't the top's");
        assert_eq!(stats_server("stats_server = \"http://127.0.0.1:45999\"\n", None), StatsServer::Default, "a relay's address is no service");
        assert_eq!(stats_server("stats_server = 'OFF'\n", None), StatsServer::Off);
    }
}
