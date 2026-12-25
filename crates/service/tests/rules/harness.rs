//! What the tests share: a servers folder of their own in the system's temporary folder, and server folders written
//! the way `dedicated init` writes them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use service::folders::{self, Found, Scan};

/// A servers folder for one test, removed when dropped.
pub struct Servers(PathBuf);

impl Servers {
    pub fn new(test: &str) -> Servers {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join("huragok-service-rules").join(format!("{test}-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Servers(service::places::plain(&root))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// A server folder holding `dedicated.toml` with `body`, and the program.
    pub fn folder(&self, name: &str, body: &str) -> PathBuf {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(folders::CONFIG), body).unwrap();
        let program = if cfg!(windows) { folders::EXECUTABLE } else { folders::NATIVE };
        std::fs::write(folder.join(program), b"MZ").unwrap();
        service::places::plain(&folder)
    }

    /// A folder with one server called `name` on `port`, with a console.
    pub fn server(&self, folder: &str, name: &str, port: u16) -> PathBuf {
        self.folder(folder, &block(name, port))
    }

    /// The folder's stats key, as the program writes it at its first start.
    pub fn key(&self, folder: &Path, key: &str) {
        std::fs::create_dir_all(folder.join("data")).unwrap();
        let text = format!(r#"{{"version": 1, "seed": "secret", "public_key": "{key}"}}"#);
        std::fs::write(folder.join("data").join("stats-key.json"), text).unwrap();
    }

    /// One look, knowing nothing yet.
    pub fn scan(&self) -> Scan {
        folders::scan(&self.0, &HashMap::new(), &HashMap::new())
    }

    /// One look, with these servers already looked after (name -> folder).
    pub fn scan_knowing(&self, known: &[(&str, &Path)]) -> Scan {
        let known = known.iter().map(|(name, folder)| (name.to_lowercase(), folder.to_path_buf())).collect();
        folders::scan(&self.0, &HashMap::new(), &known)
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A `dedicated.toml` with `[rcon]` and one `[[server]]` block.
pub fn block(name: &str, port: u16) -> String {
    format!("[rcon]\npassword = \"a-password\"\n\n[[server]]\nname = \"{name}\"\nport = {port}\n")
}

/// The names found, in order.
pub fn names(scan: &Scan) -> Vec<&str> {
    scan.servers.iter().map(|server| server.name.as_str()).collect()
}

/// The server found with this name.
pub fn named<'s>(scan: &'s Scan, name: &str) -> &'s Found {
    scan.servers.iter().find(|server| server.name == name).unwrap_or_else(|| panic!("{name} wasn't found"))
}
