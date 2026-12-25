//! What the console client reads from a server's files, fresh every time (`rcon::ServerFiles`): a restart rewrites the
//! host key, and the host can change the password. Ported from `ServerConfig.rcon_endpoint`, `host_key` and
//! `instance_current` (`core/serverfolders.py`).

use std::path::PathBuf;
use std::time::Duration;

use rcon::{Endpoint, ServerFiles};
use toml::{Table, Value};

use crate::folders::CONFIG;

/// 0.9 writes `instance.json` and `rcon-host.key` within moments of each other as it starts.
const INSTANCE_SLACK: Duration = Duration::from_secs(120);

/// One server's files, as its console client reads them.
#[derive(Clone, Debug)]
pub struct Files {
    /// Its name: its `[[server]]` block's.
    pub name: String,
    /// Its folder.
    pub folder: PathBuf,
    /// Its own data folder.
    pub data_dir: PathBuf,
}

fn string(table: &Table, key: &str) -> Option<String> {
    match table.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

fn port(table: &Table, key: &str) -> Option<u16> {
    match table.get(key) {
        Some(Value::Integer(number)) => u16::try_from(*number).ok(),
        _ => None,
    }
}

impl Files {
    /// `instance.json` is the running server's: 0.9 writes it, with `rcon-host.key`, as it starts. 0.10 writes none,
    /// so on a server updated from 0.9 it's what 0.9 last wrote: older than the key 0.10 rewrites at every start, and
    /// its password, port and address may be stale (a password changed since would be refused again and again, and
    /// five refusals lock this machine out).
    fn instance_current(&self) -> bool {
        let modified = |name: &str| std::fs::metadata(self.data_dir.join(name)).and_then(|meta| meta.modified());
        let Ok(written) = modified("instance.json") else { return false };
        match modified("rcon-host.key") {
            Ok(key) => written + INSTANCE_SLACK >= key,
            Err(_) => true, // no key to tell by (0.9 before 0.9.15's key): as before
        }
    }

    /// From its `dedicated.toml` now: its block's (or `[rcon]`'s) address, port and password.
    fn as_configured(&self) -> Option<(String, u16, String)> {
        let text = std::fs::read_to_string(self.folder.join(CONFIG)).ok()?;
        let top: Table = text.trim_start_matches('\u{feff}').parse().ok()?;
        let rcon = match top.get("rcon") {
            Some(Value::Table(table)) => table.clone(),
            _ => Table::new(),
        };
        let Some(Value::Array(blocks)) = top.get("server") else { return None };
        let block = blocks.iter().find_map(|block| match block {
            Value::Table(block) if string(block, "name").is_some_and(|name| name.trim() == self.name) => Some(block),
            _ => None,
        })?;
        let game = port(block, "port").unwrap_or(0);
        let host = string(&rcon, "address").unwrap_or_else(|| "127.0.0.1".into());
        let password = string(block, "rcon_password").or_else(|| string(&rcon, "password")).unwrap_or_default();
        Some((host, port(block, "rcon_port").unwrap_or(game), password))
    }
}

impl ServerFiles for Files {
    fn name(&self) -> String {
        self.name.clone()
    }

    /// Where and how to sign in, read fresh: on 0.9 its `instance.json` says (what the server runs with); on 0.10,
    /// and with a 0.9 `instance.json` left over, its `dedicated.toml`. An address that listens everywhere is reached
    /// on this machine, at the loopback of its own kind.
    fn endpoint(&self) -> Option<Endpoint> {
        let (mut host, mut port, mut password) = self.as_configured()?;
        if self.instance_current()
            && let Ok(text) = std::fs::read_to_string(self.data_dir.join("instance.json"))
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(rcon) = value.get("rcon")
        {
            if let Some(address) = rcon.get("address").and_then(|a| a.as_str()).filter(|a| !a.is_empty()) {
                host = address.to_string();
            }
            if let Some(number) = rcon.get("port").and_then(serde_json::Value::as_u64).and_then(|p| u16::try_from(p).ok()) {
                port = number;
            }
            if let Some(word) = rcon.get("password").and_then(|p| p.as_str()).filter(|p| !p.is_empty()) {
                password = word.to_string();
            }
        }
        // Every address of IPv4 is reached at its loopback; every address of IPv6 at its own (audit 2026-12-07, E9):
        // Windows' IPv6 sockets take IPv6 alone, so a console on `::` there refuses 127.0.0.1, and Linux's and macOS's
        // take both
        match host.as_str() {
            "0.0.0.0" | "" => host = "127.0.0.1".into(),
            "::" | "[::]" => host = "::1".into(),
            _ => {}
        }
        (!password.is_empty()).then_some(Endpoint { host, port, password })
    }

    fn host_key(&self) -> Option<String> {
        let key = std::fs::read_to_string(self.data_dir.join("rcon-host.key")).ok()?;
        let key = key.trim();
        (!key.is_empty()).then(|| key.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_console_is_where_its_block_or_rcon_says_and_read_fresh() {
        let folder = std::env::temp_dir().join(format!("huragok-console-files-{}", std::process::id()));
        let data_dir = folder.join("data").join("alpha");
        std::fs::create_dir_all(&data_dir).unwrap();
        let config = folder.join(CONFIG);
        std::fs::write(&config, "[rcon]\npassword = \"secret12\"\naddress = \"0.0.0.0\"\n\n[[server]]\nname = \"Alpha\"\nport = 46410\n\n[[server]]\nname = \"Bravo\"\nport = 46411\nrcon_port = 46499\nrcon_password = \"own-one\"\n").unwrap();
        let files = |name: &str| Files { name: name.into(), folder: folder.clone(), data_dir: data_dir.clone() };
        assert_eq!(
            files("Alpha").endpoint(),
            Some(Endpoint { host: "127.0.0.1".into(), port: 46410, password: "secret12".into() })
        );
        assert_eq!(files("Bravo").endpoint().map(|e| (e.port, e.password)), Some((46499, "own-one".into())));
        // Every address of IPv6: its loopback, never 127.0.0.1, which a Windows IPv6 socket refuses (E9)
        for every in ["::", "[::]"] {
            std::fs::write(&config, format!("[rcon]\npassword = \"secret12\"\naddress = \"{every}\"\n\n[[server]]\nname = \"Alpha\"\nport = 46410\n")).unwrap();
            assert_eq!(files("Alpha").endpoint().map(|e| e.host).as_deref(), Some("::1"), "{every}");
        }
        std::fs::write(&config, "[rcon]\npassword = \"secret12\"\naddress = \"192.168.1.20\"\n\n[[server]]\nname = \"Alpha\"\nport = 46410\n").unwrap();
        assert_eq!(files("Alpha").endpoint().map(|e| e.host).as_deref(), Some("192.168.1.20"), "one address: that one");
        assert_eq!(files("Charlie").endpoint(), None);
        assert_eq!(files("Alpha").host_key(), None);
        std::fs::write(data_dir.join("rcon-host.key"), "  abc123\n").unwrap();
        assert_eq!(files("Alpha").host_key().as_deref(), Some("abc123"));
        std::fs::write(&config, "[[server]]\nname = \"Alpha\"\nport = 46410\n").unwrap();
        assert_eq!(files("Alpha").endpoint(), None, "no password now: no console");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
