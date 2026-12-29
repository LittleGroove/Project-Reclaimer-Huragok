//! The voice toggles' file edge (B2): one of the two writes Huragok makes into a server's own files (the other is
//! `roles`, D17, through the same [`VoiceFiles`], which knows where each server's file is). Only the four voice keys
//! (`voice`, `voice_global`, `voice_team`, `voice_proximity`), only in the server's own `[[server]]` block (never
//! `[defaults]`, which every server in the file reads, never a new block), the rest of the file as the host wrote it
//! (`toml_edit`), with its line endings and byte order mark ([`write_toml`]). The server applies a change by itself
//! within seconds (`auto_reload`, on by default from 0.9.18). The file is written whole: to a copy beside it, then over
//! it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use toml_edit::{DocumentMut, Item, Table, value};
use vergil::rank::RoleBlock;
use vergil::{RolesPut, ServerFiles, VoiceFile};

/// The voice keys a toggle may change (one list with the warnings', whose fingerprint of a file leaves them out).
pub const KEYS: [&str; 4] = warnings::checks::VOICE_KEYS;

/// Where each server's file and block are.
#[derive(Default)]
pub struct VoiceFiles {
    servers: Mutex<HashMap<i64, (PathBuf, String)>>,
}

/// How a `dedicated.toml` was written, so a write keeps it: its byte order mark, and its line endings. `toml_edit` ends
/// every line it writes itself with LF and keeps the rest as read, so a CRLF file came back with both (found building
/// D17, 2 December 2026: the voice toggles did that to a file `dedicated init` wrote on Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    bom: bool,
    crlf: bool,
}

/// A server's file, read, and how it was written.
pub(crate) fn read_toml(path: &Path) -> Result<(DocumentMut, Shape), String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("couldn't read {}: {error}", path.display()))?;
    let body = text.trim_start_matches('\u{feff}');
    let shape = Shape { bom: text.starts_with('\u{feff}'), crlf: body.contains("\r\n") && !body.replace("\r\n", "").contains('\n') };
    let doc = body.parse::<DocumentMut>().map_err(|error| not_toml(path, body, &error))?;
    Ok((doc, shape))
}

/// Why a file isn't TOML: the parser's message and the line, never its whole error, which quotes the line it stopped
/// at: the console's password, when a quote was left off it (audit 2026-12-07, H4). These words reach moderators
/// (`!toggleglobal`'s "Couldn't: …") and the warnings.
fn not_toml(path: &Path, body: &str, error: &toml_edit::TomlError) -> String {
    let message = error.message().trim();
    match error.span() {
        Some(span) => {
            let line = body.get(..span.start.min(body.len())).unwrap_or(body).matches('\n').count() + 1;
            format!("{} isn't TOML: line {line}: {message}", path.display())
        }
        None => format!("{} isn't TOML: {message}", path.display()),
    }
}

/// A server's file written whole, as it was written before (its `shape`): to a copy beside it (`<file><suffix>`),
/// then over it.
pub(crate) fn write_toml(path: &Path, doc: &DocumentMut, shape: Shape, suffix: &str) -> Result<(), String> {
    let mut out = doc.to_string();
    if shape.crlf {
        out = out.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    if shape.bom {
        out.insert(0, '\u{feff}');
    }
    let mut copy = path.as_os_str().to_owned();
    copy.push(suffix);
    let copy = PathBuf::from(copy);
    std::fs::write(&copy, out).map_err(|error| format!("couldn't write {}: {error}", copy.display()))?;
    std::fs::rename(&copy, path).map_err(|error| {
        let _ = std::fs::remove_file(&copy);
        format!("couldn't write {}: {error}", path.display())
    })
}

fn block<'d>(doc: &'d mut DocumentMut, name: &str) -> Option<&'d mut Table> {
    doc.get_mut("server")?
        .as_array_of_tables_mut()?
        .iter_mut()
        .find(|table| table.get("name").and_then(Item::as_str).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

impl VoiceFiles {
    /// A server's file and the name of its block.
    pub fn set(&self, id: i64, config: PathBuf, name: &str) {
        self.servers.lock().unwrap_or_else(|p| p.into_inner()).insert(id, (config, name.to_owned()));
    }

    /// A server forgotten.
    pub fn forget(&self, id: i64) {
        self.servers.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
    }

    fn of(&self, id: i64) -> Result<(PathBuf, String), String> {
        self.servers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&id)
            .cloned()
            .ok_or_else(|| "Huragok doesn't know where this server's dedicated.toml is".to_owned())
    }
}

impl ServerFiles for VoiceFiles {
    fn voice(&self, server: i64) -> Result<VoiceFile, String> {
        let (path, name) = self.of(server)?;
        let (mut doc, _) = read_toml(&path)?;
        let defaults: HashMap<String, bool> = doc
            .get("defaults")
            .and_then(Item::as_table)
            .map(|t| KEYS.iter().filter_map(|k| t.get(k).and_then(Item::as_bool).map(|v| ((*k).to_owned(), v))).collect())
            .unwrap_or_default();
        let auto_reload = doc.get("auto_reload").and_then(Item::as_bool).unwrap_or(true);
        let Some(own) = block(&mut doc, &name) else {
            return Err(format!("{} has no [[server]] block named {name} now", path.display()));
        };
        let keys = KEYS
            .iter()
            .map(|key| {
                let inherited = defaults.get(*key).copied().unwrap_or(true);
                let mine = own.get(key).and_then(Item::as_bool);
                ((*key).to_owned(), (mine.unwrap_or(inherited), mine.is_some(), inherited))
            })
            .collect();
        Ok(VoiceFile { keys, auto_reload })
    }

    fn set_voice(&self, server: i64, key: &str, wanted: Option<bool>) -> Result<(), String> {
        if !KEYS.contains(&key) {
            return Err(format!("{key} isn't a voice key"));
        }
        let (path, name) = self.of(server)?;
        let (mut doc, shape) = read_toml(&path)?;
        // Never a new block: one the file doesn't have would be a server with no port, which the program refuses
        let Some(own) = block(&mut doc, &name) else {
            return Err(format!("{} has no [[server]] block named {name} now", path.display()));
        };
        match wanted {
            Some(on) => {
                own[key] = value(on);
            }
            None => {
                own.remove(key);
            }
        }
        write_toml(&path, &doc, shape, ".huragok-voice")
    }

    fn put_roles(&self, server: i64, blocks: &[RoleBlock]) -> Result<RolesPut, String> {
        let (path, _) = self.of(server)?;
        crate::roles::put_roles(&path, blocks)
    }

    /// The vote gate (research R10): the server's own `votes` if its block says anything of the gate, else
    /// `[defaults.votes]`; `votes = false` (or `enabled = false`) is no votes at all, so no gate. Only read: the host adds
    /// `[defaults.votes.gate]` by hand (decided 29 December 2026), and nothing here writes it.
    fn vote_gate(&self, server: i64) -> Result<bool, String> {
        let (path, name) = self.of(server)?;
        let (mut doc, _) = read_toml(&path)?;
        fn gate_of(votes: Option<&Item>) -> Option<bool> {
            let votes = votes?;
            if votes.as_bool() == Some(false) {
                return Some(false);
            }
            let table = votes.as_table_like()?;
            if table.get("enabled").and_then(Item::as_bool) == Some(false) {
                return Some(false);
            }
            let gate = table.get("gate")?.as_table_like()?;
            Some(gate.get("enabled").and_then(Item::as_bool).unwrap_or(false))
        }
        let defaults = doc.get("defaults").and_then(Item::as_table_like).and_then(|d| gate_of(d.get("votes")));
        let Some(own) = block(&mut doc, &name) else {
            return Err(format!("{} has no [[server]] block named {name} now", path.display()));
        };
        Ok(gate_of(own.get("votes")).or(defaults).unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_servers_own_block_is_written_and_the_rest_of_the_file_stays_as_written() {
        let dir = std::env::temp_dir().join(format!("huragok-voice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dedicated.toml");
        let text = "# the host's note\n[defaults]\nvoice_team = false\n\n[[server]]\nname = \"Alpha\"\nport = 46200 # mine\n\n[[server]]\nname = \"Bravo\"\nport = 46201\n";
        std::fs::write(&path, text).unwrap();
        let files = VoiceFiles::default();
        files.set(1, path.clone(), "Alpha");
        let before = files.voice(1).unwrap();
        assert_eq!(before.keys["voice_team"], (false, false, false), "[defaults] gives it");
        assert_eq!(before.keys["voice_global"], (true, false, true), "the program's default");
        files.set_voice(1, "voice_global", Some(false)).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("# the host's note\n[defaults]\nvoice_team = false\n"), "{written}");
        assert!(written.contains("port = 46200 # mine"), "comments kept: {written}");
        assert_eq!(files.voice(1).unwrap().keys["voice_global"], (false, true, true));
        assert!(!written.split("name = \"Bravo\"").nth(1).unwrap().contains("voice_global"), "only its own block");
        files.set_voice(1, "voice_global", None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "taken out again: the file as it was");
        files.set(2, path.clone(), "Charlie");
        assert!(files.set_voice(2, "voice", Some(false)).unwrap_err().contains("no [[server]] block named Charlie"), "never a new block");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_vote_gate_is_read_from_the_servers_own_votes_else_the_defaults_and_never_written() {
        let dir = std::env::temp_dir().join(format!("huragok-gate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dedicated.toml");
        let text = "[defaults.votes.gate]\nenabled = true\ntimeout_ms = 5000\ndefault_allow = true\n\n[[server]]\nname = \"Alpha\"\nport = 46200\n\n[[server]]\nname = \"Bravo\"\nport = 46201\nvotes = false\n\n[[server]]\nname = \"Charlie\"\nport = 46202\nvotes = { gate = { enabled = false } }\n";
        std::fs::write(&path, text).unwrap();
        let files = VoiceFiles::default();
        for (id, name) in [(1, "Alpha"), (2, "Bravo"), (3, "Charlie")] {
            files.set(id, path.clone(), name);
        }
        assert_eq!((files.vote_gate(1), files.vote_gate(2), files.vote_gate(3)), (Ok(true), Ok(false), Ok(false)), "the defaults', no votes at all, its own off");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "only read");
        std::fs::write(&path, "[[server]]\nname = \"Alpha\"\nport = 46200\n").unwrap();
        assert_eq!(files.vote_gate(1), Ok(false), "no gate in the file: off");
        assert!(VoiceFiles::default().vote_gate(1).is_err(), "a server whose file isn't known");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A typo on the console password's own line (its closing quote left off): the reader says where, never the line,
    /// which moderators would be told in "Couldn't: …" (audit 2026-12-07, H4).
    #[test]
    fn a_file_that_isnt_toml_is_said_by_its_line_never_quoted() {
        let dir = std::env::temp_dir().join(format!("huragok-voice-typo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dedicated.toml");
        std::fs::write(&path, "\u{feff}[rcon]\npassword = \"correct-horse-battery\n\n[[server]]\nname = \"Alpha\"\nport = 46400\n").unwrap();
        let files = VoiceFiles::default();
        files.set(1, path.clone(), "Alpha");
        let said = files.set_voice(1, "voice", Some(false)).unwrap_err();
        assert!(!said.contains("correct-horse-battery"), "{said}");
        assert!(said.contains("isn't TOML: line 2:"), "{said}");
        let said = crate::roles::put_roles(&path, &[]).unwrap_err();
        assert!(!said.contains("correct-horse-battery") && said.contains("isn't TOML"), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Decided 22 December 2026: a warning's dismissal carries over Huragok's own writes into a server's
    /// dedicated.toml. The file's fingerprint, as the warnings keep it, is the same after a voice toggle and the role
    /// blocks as they're really written (so the warnings' list of keys and their role mark are these writers'), and
    /// another after the host's own change.
    #[test]
    fn huragoks_own_writes_leave_the_files_fingerprint_as_the_warnings_keep_it() {
        use warnings::About;
        let dir = std::env::temp_dir().join(format!("huragok-voice-fingerprint-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dedicated.toml");
        let text = "\u{feff}# the host's note\r\n[defaults]\r\nvoice = true\r\n\r\n[[server]]\r\nname = \"Alpha\"\r\nport = 46200\r\n\r\n[[server]]\r\nname = \"Bravo\"\r\nport = 46201\r\n";
        std::fs::write(&path, text).unwrap();
        let about = About::File(path.clone());
        let before = about.fingerprint();
        let files = VoiceFiles::default();
        files.set(1, path.clone(), "Alpha");
        files.set(2, path.clone(), "Bravo");
        for key in KEYS {
            files.set_voice(1, key, Some(false)).unwrap();
        }
        files.set_voice(2, "voice_team", Some(true)).unwrap();
        let put = files.put_roles(1, &vergil::rank::ROLE_BLOCKS).unwrap();
        assert!(!put.written.is_empty(), "the role blocks written");
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("voice_proximity = false") && written.contains("[roles.faculty]"), "{written:?}");
        assert_eq!(about.fingerprint(), before, "Huragok's own writes: the same");
        std::fs::write(&path, written.replace("port = 46201", "port = 46202")).unwrap();
        assert_ne!(about.fingerprint(), before, "the host's change: another");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_written_on_windows_keeps_its_crlf_lines_and_its_byte_order_mark() {
        let dir = std::env::temp_dir().join(format!("huragok-voice-crlf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dedicated.toml");
        let text = "\u{feff}# the host's note\r\n[defaults]\r\nvoice = true\r\n\r\n[[server]]\r\nname = \"Alpha\"\r\nport = 46200\r\n";
        std::fs::write(&path, text).unwrap();
        let files = VoiceFiles::default();
        files.set(1, path.clone(), "Alpha");
        files.set_voice(1, "voice_team", Some(false)).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with('\u{feff}') && written.contains("voice_team = false\r\n"), "{written:?}");
        assert!(!written.replace("\r\n", "").contains('\n'), "CRLF throughout, never both: {written:?}");
        files.set_voice(1, "voice_team", None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "taken out again: the file as it was, byte for byte");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
