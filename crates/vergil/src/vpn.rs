//! Who may join through a VPN anyway (P12), and why an address can't join (P13): the ONI RCON package's, behaviour
//! from ONI RCON's spec, `design/oni-rcon/04` (F1 VPN OK, F4 VPN allowances, F4 CHECK IP). The console's words as
//! Project Reclaimer 0.10.12 says them, checked on a real server (3 December 2026, `design/moderation-additions.md`):
//!
//! - `vpnallow <player | player ID | IP | range> [note]` lets them in "on every server sharing the ban list" (its
//!   `vpn_allowed`); a player on is kept by their player ID; the same target again takes the new note. Nothing is
//!   announced. `vpnrevoke <player ID | IP | range>` takes exactly what was given (a number or a name is refused, and
//!   an address inside an allowed range isn't one).
//! - `vpn` says the block: `{allowed: [{allowed_at, allowed_by, allowed_by_id?, note?, target}], block_vpn,
//!   fail_closed, lists: null | {…}, ranges}`. `lists` is null while no list has been fetched.
//! - `vpn <IP>` says one address: `{address, allowed, list, listed, local, refused}`. Its `refused` leaves out the
//!   one case where the server refuses everyone: the block on, `fail_closed`, and no list yet (`vpn` says that).
//!
//! Addresses are private: what's said here names "that address", never the address itself.

use serde_json::Value;

/// Whether a target is an address or a range (`203.0.113.5`, `198.51.100.0/24`, an IPv6 one), not a player.
pub fn is_address_or_range(text: &str) -> bool {
    let text = text.trim();
    match text.split_once('/') {
        Some((address, bits)) => match (address.parse::<std::net::IpAddr>(), bits.parse::<u8>()) {
            (Ok(std::net::IpAddr::V4(_)), Ok(bits)) => bits <= 32,
            (Ok(std::net::IpAddr::V6(_)), Ok(bits)) => bits <= 128,
            _ => false,
        },
        None => text.parse::<std::net::IpAddr>().is_ok(),
    }
}

/// How a target is said where anyone may read it: a range, an address, or the player as given.
pub fn said_target(target: &str, player: &str) -> String {
    if !is_address_or_range(target) {
        player.to_owned()
    } else if target.contains('/') {
        "That range".to_owned()
    } else {
        "That address".to_owned()
    }
}

/// One allowance as a server's `vpn` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowed {
    /// The player ID, address or range, in lower case.
    pub target: String,
    /// Why, as given.
    pub note: String,
    /// When, seconds since 1970 (0.10.12 says; `None` where it doesn't).
    pub at: Option<i64>,
    /// Who gave it, as the server records it ("Alice (RCON)").
    pub by: String,
}

/// The allowances a `vpn` reply lists.
pub fn allowed(data: &Value) -> Vec<Allowed> {
    let entries = data.get("allowed").and_then(Value::as_array).cloned().unwrap_or_default();
    entries
        .iter()
        .filter_map(|entry| {
            let target = ["target", "id", "player_id", "ip", "range", "address"]
                .iter()
                .find_map(|key| entry.get(*key).and_then(Value::as_str))
                .map(str::to_lowercase)
                .filter(|t| !t.is_empty())?;
            Some(Allowed {
                target,
                note: entry.get("note").and_then(Value::as_str).unwrap_or("").to_owned(),
                at: entry.get("allowed_at").and_then(Value::as_i64),
                by: entry.get("allowed_by").and_then(Value::as_str).unwrap_or("").to_owned(),
            })
        })
        .collect()
}

/// One server's word on an address: its `vpn <IP>` and `vpn` replies' data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// The server's name.
    pub server: String,
    /// The address is local (this machine, its network): never refused.
    pub local: bool,
    /// On a VPN list.
    pub listed: bool,
    /// Which list (a web address or a file), when listed.
    pub list: Option<String>,
    /// Allowed through anyway.
    pub allowed: bool,
    /// The server says it refuses it.
    pub refused: bool,
    /// The block is on here.
    pub block: bool,
    /// The block refuses everyone but admins and allowed players while no list is loaded (`[vpn] fail_closed`).
    pub fail_closed: bool,
    /// A list is loaded.
    pub loaded: bool,
    /// Why not, when the server couldn't say (its console not connected, no answer).
    pub problem: Option<String>,
}

impl Checked {
    /// From a server's `vpn <IP>` and `vpn` replies' data.
    pub fn read(server: &str, address: &Value, block: &Value) -> Checked {
        let flag = |data: &Value, key: &str| data.get(key).and_then(Value::as_bool).unwrap_or(false);
        Checked {
            server: server.to_owned(),
            local: flag(address, "local"),
            listed: flag(address, "listed"),
            list: address.get("list").and_then(Value::as_str).map(str::to_owned),
            allowed: flag(address, "allowed"),
            refused: flag(address, "refused"),
            block: flag(block, "block_vpn"),
            fail_closed: flag(block, "fail_closed"),
            loaded: block.get("lists").is_some_and(|l| !l.is_null()),
            problem: None,
        }
    }

    /// A server that couldn't say.
    pub fn failed(server: &str, why: &str) -> Checked {
        Checked { server: server.to_owned(), problem: Some(why.to_owned()), ..Checked::default() }
    }

    /// What it comes to, in a few words, and whether it lets the address in.
    fn verdict(&self) -> (String, bool) {
        if let Some(why) = &self.problem {
            return (format!("couldn't say ({})", without_secrets(why)), true);
        }
        if self.local {
            return ("a local address: never refused".to_owned(), true);
        }
        if !self.block {
            return ("its VPN block is off: it lets everyone in".to_owned(), true);
        }
        if self.allowed {
            let listed = if self.listed { format!("on the VPN list ({}), but ", list_name(self.list.as_deref())) } else { String::new() };
            return (format!("{listed}allowed through the VPN block: let in"), true);
        }
        if !self.loaded && self.fail_closed {
            return ("no VPN list is loaded yet, and fail_closed refuses everyone but admins and allowed players until one is".to_owned(), false);
        }
        if self.listed || self.refused {
            return (format!("on the VPN list ({}): refused", list_name(self.list.as_deref())), false);
        }
        if !self.loaded {
            return ("no VPN list is loaded yet, so it lets everyone in".to_owned(), true);
        }
        ("not on the VPN list: let in".to_owned(), true)
    }
}

/// A list as it's named in a reply: a web address by its host and path alone (no `https://`, and never the user,
/// password, query or fragment it may carry: a paid list fetched with a key in its address, the audit of 7 December
/// 2026, A16), a file by its name alone (never a path on the host's machine).
pub fn list_name(list: Option<&str>) -> String {
    match list {
        None | Some("") => "a list it didn't name".to_owned(),
        Some(list) if list.contains("://") => bare_address(list.split_once("://").map_or(list, |(_, rest)| rest)),
        Some(list) => list.rsplit(['/', '\\']).next().unwrap_or(list).to_owned(),
    }
}

/// What follows a web address's `scheme://`, as its host and path alone: its user and password, its query and its
/// fragment left out.
fn bare_address(rest: &str) -> String {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit_once('@').map_or(&rest[..end], |(_, host)| host);
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    format!("{host}{path}")
}

/// A text (what a server says went wrong with a list) with every web address in it said without its user, password,
/// query or fragment, its scheme kept: "error sending request for url (https://lists.example.net/vpn.txt)" (the audit
/// of 7 December 2026, report H's H8: a fetch error says the whole address it asked).
pub fn without_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        let space = &piece[word.len()..];
        match word.find("://") {
            Some(at) => {
                // What's before the address (a bracket) and its scheme kept; closing marks after it too
                let rest = &word[at + 3..];
                let core = rest.trim_end_matches([')', ']', '}', '>', ',', '.', ';', ':', '\'', '"']);
                out.push_str(&word[..at + 3]);
                out.push_str(&bare_address(core));
                out.push_str(&rest[core.len()..]);
            }
            None => out.push_str(word),
        }
        out.push_str(space);
    }
    out
}

/// What checking an address came to, every server's word put together (servers saying the same, said once): whether
/// every server lets it in, and the words. `banned`: a ban of Huragok's own on that address (its case), which
/// refuses it on every server whatever the VPN block says.
pub fn check_text(checked: &[Checked], banned: Option<i64>) -> (bool, String) {
    let mut lines: Vec<String> = Vec::new();
    let mut every_lets_in = true;
    if let Some(case) = banned {
        lines.push(format!("That address is banned on Huragok's list (case {case}): refused on every server, whatever the VPN block says."));
        every_lets_in = false;
    }
    if checked.is_empty() {
        lines.push("No server's console is connected to check that address's VPN lists on.".to_owned());
        return (false, lines.join("\n"));
    }
    let mut groups: Vec<(String, bool, Vec<String>)> = Vec::new();
    for check in checked {
        let (said, lets_in) = check.verdict();
        every_lets_in &= lets_in;
        match groups.iter_mut().find(|(s, _, _)| *s == said) {
            Some((_, _, servers)) => servers.push(check.server.clone()),
            None => groups.push((said, lets_in, vec![check.server.clone()])),
        }
    }
    let one = groups.len() == 1;
    for (said, _, servers) in groups {
        if one {
            let on = if servers.len() == 1 { format!(" (on {})", servers[0]) } else { format!(" (on all {} servers)", servers.len()) };
            lines.push(format!("That address is {said}{on}."));
        } else {
            lines.push(format!("{}: {said}.", servers.join(", ")));
        }
    }
    (every_lets_in, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_address_or_range_is_told_from_a_player() {
        assert!(is_address_or_range("203.0.113.5"));
        assert!(is_address_or_range("198.51.100.0/24"));
        assert!(is_address_or_range("2001:db8::/32"));
        assert!(!is_address_or_range("198.51.100.0/33"));
        assert!(!is_address_or_range("Bravo"));
        assert!(!is_address_or_range(&"a".repeat(64)));
        assert_eq!(said_target("198.51.100.0/24", "x"), "That range");
        assert_eq!(said_target("203.0.113.5", "x"), "That address");
        assert_eq!(said_target("Bravo", "Bravo 1a2b3c4d"), "Bravo 1a2b3c4d");
    }

    #[test]
    fn the_allowances_are_read_as_0_10_12_lists_them() {
        // Its `vpn` reply, 3 December 2026
        let data = json!({"allowed": [
            {"allowed_at": 1796309561, "allowed_by": "E1 probe (RCON)", "target": "198.51.100.0/24"},
            {"allowed_at": 1796309561, "allowed_by": "E1 probe (RCON)", "note": "known player", "target": "AA00"},
        ], "block_vpn": false, "fail_closed": false, "lists": null, "ranges": null});
        let found = allowed(&data);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1], Allowed { target: "aa00".into(), note: "known player".into(), at: Some(1796309561), by: "E1 probe (RCON)".into() });
        assert!(allowed(&json!({})).is_empty());
    }

    fn checked(address: Value, block: Value) -> Checked {
        Checked::read("Alpha", &address, &block)
    }

    #[test]
    fn checking_an_address_says_which_list_and_never_the_address() {
        let on = json!({"block_vpn": true, "fail_closed": false, "lists": {"ranges": 45487}});
        let listed = checked(
            json!({"address": "8.8.8.8", "allowed": false, "list": "https://raw.githubusercontent.com/X4BNet/lists_vpn/main/output/datacenter/ipv4.txt", "listed": true, "local": false, "refused": true}),
            on.clone(),
        );
        let (ok, text) = check_text(std::slice::from_ref(&listed), None);
        assert!(!ok);
        assert_eq!(text, "That address is on the VPN list (raw.githubusercontent.com/X4BNet/lists_vpn/main/output/datacenter/ipv4.txt): refused (on Alpha).");
        assert!(!text.contains("8.8.8.8"));
        // Two servers saying different things: each said
        let mut off = checked(json!({"address": "8.8.8.8", "allowed": false, "list": null, "listed": false, "local": false, "refused": false}), json!({"block_vpn": false, "lists": null}));
        off.server = "Bravo".into();
        let (ok, text) = check_text(&[listed, off], None);
        assert!(!ok);
        assert!(text.contains("Alpha: on the VPN list") && text.contains("Bravo: its VPN block is off"), "{text}");
    }

    #[test]
    fn a_server_refusing_everyone_while_its_list_is_missing_is_said_though_its_check_says_not_refused() {
        // 0.10.12: `vpn 8.8.8.8` says refused false while fail_closed refuses everyone (3 December 2026)
        let check = checked(
            json!({"address": "8.8.8.8", "allowed": false, "list": null, "listed": false, "local": false, "refused": false}),
            json!({"block_vpn": true, "fail_closed": true, "lists": null, "ranges": null}),
        );
        let (ok, text) = check_text(&[check], None);
        assert!(!ok);
        assert!(text.contains("no VPN list is loaded yet, and fail_closed refuses everyone"), "{text}");
    }

    #[test]
    fn local_allowed_and_banned_addresses() {
        let on = json!({"block_vpn": true, "fail_closed": true, "lists": {"ranges": 1}});
        let local = checked(json!({"local": true, "listed": false, "allowed": false, "refused": false}), on.clone());
        assert_eq!(check_text(&[local], None), (true, "That address is a local address: never refused (on Alpha).".to_owned()));
        let allowed = checked(json!({"local": false, "listed": true, "list": "C:\\Users\\Host\\lists\\good-list.txt", "allowed": true, "refused": false}), on);
        let (ok, text) = check_text(&[allowed], Some(4));
        assert!(!ok, "banned");
        assert!(text.starts_with("That address is banned on Huragok's list (case 4)"), "{text}");
        assert!(text.contains("on the VPN list (good-list.txt), but allowed through the VPN block: let in"), "never a path on the host's machine: {text}");
        assert!(!check_text(&[], None).0);
        assert!(check_text(&[Checked::failed("Alpha", "no answer")], None).1.contains("couldn't say (no answer)"));
    }

    #[test]
    fn a_lists_address_is_named_without_its_user_password_query_or_fragment() {
        // The audit of 7 December 2026, A16: a list fetched with a key in its address showed the key in /checkip's
        // answer and the VPN warnings
        let secret = "https://alice:hunter2@lists.example.net/vpn.txt?token=s3cr3t#top";
        assert_eq!(list_name(Some(secret)), "lists.example.net/vpn.txt");
        assert_eq!(list_name(Some("https://alice@lists.example.net?token=s3cr3t")), "lists.example.net");
        assert_eq!(list_name(Some("http://lists.example.net:8080/a/b.txt")), "lists.example.net:8080/a/b.txt");
        let listed = checked(json!({"address": "8.8.8.8", "list": secret, "listed": true, "refused": true}), json!({"block_vpn": true, "lists": {"ranges": 1}}));
        let (_, text) = check_text(&[listed], None);
        assert!(text.contains("(lists.example.net/vpn.txt)") && !text.contains("hunter2") && !text.contains("s3cr3t"), "{text}");
        // Report H's H8: what a server says went wrong with a list carries the address it asked, whole
        let problem = "error sending request for url (https://alice:hunter2@lists.example.net/vpn.txt?token=s3cr3t): timed out";
        assert_eq!(without_secrets(problem), "error sending request for url (https://lists.example.net/vpn.txt): timed out");
        assert_eq!(without_secrets("no list at ftp://bob:pw@host/x, try again."), "no list at ftp://host/x, try again.");
        assert_eq!(without_secrets("nothing secret here"), "nothing secret here");
        let failed = check_text(&[Checked::failed("Alpha", problem)], None).1;
        assert!(!failed.contains("hunter2") && !failed.contains("s3cr3t"), "{failed}");
    }
}
