//! Huragok's role blocks (D17): the second write Huragok makes into a server's `dedicated.toml`, beside the voice keys
//! (B2, `voice.rs`). Only `[roles.<name>]` blocks of Huragok's own, known by [`ROLE_MARK`] on the line above each:
//! written where the file has none of that name, brought up to date where it has Huragok's, and left alone where it has
//! the host's. Nothing else changes: the rest of the file stays as the host wrote it (`toml_edit`), with its line
//! endings (a file of CRLF lines stays CRLF) and its byte order mark. Written whole: to a copy beside it, then over it.
//! The server applies it at a reload (Vergil asks for one, `engine/roles.rs`).

use std::path::Path;

use toml_edit::{Array, Item, Table, value};
use vergil::RolesPut;
use vergil::rank::{ROLE_MARK, RoleBlock};

/// Whether a block is Huragok's own: [`ROLE_MARK`] in the lines above its header.
fn ours(table: &Table) -> bool {
    table.decor().prefix().and_then(|p| p.as_str()).is_some_and(|prefix| prefix.lines().any(|line| line.trim() == ROLE_MARK))
}

/// Whether Huragok's own block already says what `block` does.
fn says(table: &Table, block: &RoleBlock) -> bool {
    let can: Option<Vec<&str>> = table.get("can").and_then(Item::as_array).map(|a| a.iter().filter_map(|v| v.as_str()).collect());
    table.get("title").and_then(Item::as_str) == Some(block.title)
        && table.get("rank").and_then(Item::as_integer) == Some(i64::from(block.rank))
        && can.as_deref() == Some(block.can)
        && table.get("icon").is_none()
}

/// `block`'s keys into `table`; any other key there (`players`, the host's) stays.
fn fill(table: &mut Table, block: &RoleBlock) {
    table["title"] = value(block.title);
    table["rank"] = value(i64::from(block.rank));
    table["can"] = value(block.can.iter().copied().collect::<Array>());
    table.remove("icon");
}

/// Each of `blocks` into the file at `path` (see the module's notes): what was written, what was Huragok's already,
/// and what's the host's.
pub fn put_roles(path: &Path, blocks: &[RoleBlock]) -> Result<RolesPut, String> {
    let (mut doc, shape) = crate::voice::read_toml(path)?;
    let mut put = RolesPut { path: path.display().to_string(), ..Default::default() };
    if !doc.contains_key("roles") {
        let mut roles = Table::new();
        roles.set_implicit(true);
        doc.insert("roles", Item::Table(roles));
    }
    let Some(roles) = doc.get_mut("roles").and_then(Item::as_table_mut) else {
        return Err(format!("{} names its roles in a way Huragok doesn't write into (roles isn't a [roles.<name>] table)", path.display()));
    };
    for block in blocks {
        match roles.get_mut(block.name) {
            Some(item) => match item.as_table_mut() {
                Some(table) if ours(table) => {
                    if says(table, block) {
                        put.ours.push(block.name.to_owned());
                    } else {
                        fill(table, block);
                        put.written.push(block.name.to_owned());
                    }
                }
                _ => put.hosts.push(block.name.to_owned()),
            },
            None => {
                let mut table = Table::new();
                fill(&mut table, block);
                table.decor_mut().set_prefix(format!("\n{ROLE_MARK}\n"));
                roles.insert(block.name, Item::Table(table));
                put.written.push(block.name.to_owned());
            }
        }
    }
    if put.written.is_empty() {
        return Ok(put);
    }
    crate::voice::write_toml(path, &doc, shape, ".huragok-roles")?;
    Ok(put)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vergil::rank::ROLE_BLOCKS;

    fn folder(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("huragok-roles-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A file as `dedicated init` writes one on Windows (CRLF), with the host's notes and two servers.
    const HOSTS: &str = "# Project Reclaimer dedicated servers\r\n# the host's note\r\nadmins = [\"ff\"] # mine\r\n\r\n[rcon]\r\npassword = \"not-a-real-one\"\r\n\r\n[defaults]\r\nvoice = true\r\n\r\n[[server]]\r\nname = \"Alpha\"\r\nport = 46200\r\n\r\n[[server]]\r\nname = \"Bravo\"\r\nport = 46201\r\n";

    #[test]
    fn the_blocks_go_at_the_end_with_the_files_own_line_endings_and_nothing_else_changes() {
        let dir = folder("crlf");
        let path = dir.join("dedicated.toml");
        std::fs::write(&path, HOSTS).unwrap();
        let put = put_roles(&path, &ROLE_BLOCKS).unwrap();
        assert_eq!(put.written, ["faculty", "prospect"]);
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with(HOSTS), "the host's file as it was, the blocks after it:\n{written}");
        assert!(!written.replace("\r\n", "").contains('\n'), "CRLF throughout: {written:?}");
        let added = &written[HOSTS.len()..];
        assert_eq!(
            added,
            format!(
                "\r\n{ROLE_MARK}\r\n[roles.faculty]\r\ntitle = \"Faculty\"\r\nrank = 35\r\ncan = [\"preset:admin\", \"ban.temp:10080\"]\r\n\r\n{ROLE_MARK}\r\n[roles.prospect]\r\ntitle = \"Prospect\"\r\nrank = 15\r\ncan = [\"preset:vip\"]\r\n"
            )
        );
        // Read back as the program reads it: top-level roles, every server's
        let doc: toml_edit::DocumentMut = written.parse().unwrap();
        assert_eq!(doc["roles"]["faculty"]["rank"].as_integer(), Some(35));
        assert_eq!(doc["server"].as_array_of_tables().unwrap().len(), 2, "the servers untouched");
        // Again: Huragok's own, as it writes them: nothing written
        let again = put_roles(&path, &ROLE_BLOCKS).unwrap();
        assert_eq!((again.written.len(), again.ours), (0, vec!["faculty".to_owned(), "prospect".to_owned()]));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written, "not touched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hosts_own_block_stays_and_huragoks_is_brought_up_to_date_keeping_its_players() {
        let dir = folder("host");
        let path = dir.join("dedicated.toml");
        let text = format!(
            "\u{feff}[roles.dj]\ntitle = \"DJ\"\nrank = 12\n\n[roles.faculty] # the host's\ntitle = \"Boss\"\nrank = 33\ncan = [\"preset:admin\"]\n\n{ROLE_MARK}\n[roles.prospect]\ntitle = \"Prospect\"\nrank = 14\nicon = \"vip\"\ncan = [\"preset:vip\"]\nplayers = [\"aa\"]\n\n[[server]]\nname = \"Alpha\"\nport = 46200\n"
        );
        std::fs::write(&path, &text).unwrap();
        let put = put_roles(&path, &ROLE_BLOCKS).unwrap();
        assert_eq!((put.hosts, put.written, put.ours.len()), (vec!["faculty".to_owned()], vec!["prospect".to_owned()], 0));
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with('\u{feff}'), "its byte order mark kept");
        assert!(written.contains("[roles.faculty] # the host's\ntitle = \"Boss\"\nrank = 33\n"), "the host's own, as written: {written}");
        assert!(written.contains("[roles.dj]\ntitle = \"DJ\"\nrank = 12\n"));
        let doc: toml_edit::DocumentMut = written.trim_start_matches('\u{feff}').parse().unwrap();
        let prospect = &doc["roles"]["prospect"];
        assert_eq!((prospect["rank"].as_integer(), prospect.get("icon").is_none()), (Some(15), true), "up to date: {written}");
        assert_eq!(prospect["players"].as_array().map(|a| a.len()), Some(1), "a key that isn't Huragok's stays");
        assert!(!written.contains('\r'), "LF stays LF");
        // A block left without the mark is the host's from then on
        let unmarked = written.replace(&format!("{ROLE_MARK}\n"), "");
        std::fs::write(&path, &unmarked).unwrap();
        let put = put_roles(&path, &ROLE_BLOCKS).unwrap();
        assert_eq!((put.hosts.len(), put.written.len()), (2, 0));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), unmarked);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_isnt_toml_or_names_roles_inline_is_never_written() {
        let dir = folder("bad");
        let path = dir.join("dedicated.toml");
        std::fs::write(&path, "[[server]\nname = ").unwrap();
        assert!(put_roles(&path, &ROLE_BLOCKS).unwrap_err().contains("isn't TOML"));
        std::fs::write(&path, "roles = { vip = { rank = 10 } }\n").unwrap();
        assert!(put_roles(&path, &ROLE_BLOCKS).unwrap_err().contains("roles isn't a [roles.<name>] table"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "roles = { vip = { rank = 10 } }\n");
        assert!(put_roles(&dir.join("missing.toml"), &ROLE_BLOCKS).unwrap_err().contains("couldn't read"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
