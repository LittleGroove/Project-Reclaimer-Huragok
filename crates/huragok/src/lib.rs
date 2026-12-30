// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! The one Huragok program (04): the background service, the window, and the commands that talk to it over the local
//! connection.
//!
//! - `huragok` alone opens the window (`gui`) apart from the terminal, and `huragok gui` in it: either starts the
//!   service first if it isn't running, and closing the window leaves it running (D10).
//! - `huragok service` runs the service in the foreground: what starting by itself runs.
//! - `huragok status` and `huragok stop` ask the running service; they never start it.
//! - `huragok licences` prints the licence texts the program carries (`lore::licences`) and asks nothing of anyone.
//! - Every other command goes through the running service, starting it first if it isn't running (A4).
//!
//! `--data <folder>` picks the data folder (one Huragok per data folder) and `--servers <folder>` the servers folder,
//! over the defaults and the setting, for tests and test installs. Two hidden commands nobody types: `_ctrl-break <pid>`,
//! the helper the process backend runs to stop a server cleanly on Windows, and `_elevated`, the administrator's side
//! on Windows of taking off a task at boot an earlier copy made, with "Log on as a batch job" it gave taken back once
//! the user said yes (`install::account`), and of taking over a data folder another account made (`install::carried`,
//! once the user said yes).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod carried;
mod edit;
mod event_rules;
mod follow;
mod keep;
mod report;
mod selftest;
mod setup;
pub mod takeover;
mod update;

use install::Start;
use install::autostart::{Autostart, Os};
use install::layout::Layout;
use service::ipc::{self, Action, Request, Unanswered, When};
use service::places;
use service::say::printable;
use service::{DataFolder, Failure, Options};

/// Exit codes (the Python version's `common.py`): done.
pub const DONE: u8 = 0;
/// Failed.
pub const FAILED: u8 = 1;
/// The command line wasn't right.
pub const USAGE: u8 = 2;
/// Huragok is already running for this data folder.
pub const ALREADY_RUNNING: u8 = 4;
/// Huragok isn't running.
pub const NOT_RUNNING: u8 = 5;

/// How long a command waits for a service it started to answer.
pub const START_WAIT: Duration = Duration::from_secs(60);
/// How long `stop` waits for the service to let go of the data folder.
pub const STOP_WAIT: Duration = Duration::from_secs(60);

/// What `huragok` answers to, and what each does.
const COMMANDS: [(&str, &str); 52] = [
    ("(none)", "open the window apart from this terminal, starting Huragok in the background if it isn't running"),
    (
        "gui [--page servers|players|moderation|discord|huragok] [--server <name>]",
        "open the window here (--server: that server open, its console below); closing it leaves Huragok running",
    ),
    (
        "console",
        "Huragok in this terminal, full screen (over SSH too): the boot's check, then the window's pages; starting Huragok \
         in the background if it isn't running. q quits (Huragok keeps running), ? lists every key",
    ),
    ("service", "run Huragok in the foreground: what starting by itself runs"),
    ("status [--json]", "what each server is doing"),
    (
        "check [<server>] [--dismissed] [--json] | check dismiss <server> <warning> | check undismiss <server>",
        "what's wrong with each server's setup, and what to do about it (--dismissed: the dismissed ones too); dismiss \
         hides one until what it's about changes, undismiss shows a server's again",
    ),
    ("stop", "stop Huragok; the servers keep running"),
    (
        "logs --follow [--server <name>] [--part hrgk|supt|vrgl]",
        "the live log here, as the window's log panel shows it (one server's lines, one part's), until Ctrl+C; the last 20 first",
    ),
    ("server start <name>", "start one server (or all)"),
    ("server stop <name> [--now] [--reason <text>]", "stop one server; --now: no countdown for the players"),
    (
        "server restart <name> [--now|--after-game|--when-empty] [--reason <text>]",
        "restart one server, or all that are up. A restart now waits for the server's own `dedicated check` (2 minutes \
         at most) and says how it went: under way (exit 0), or not restarted and why, its settings refused or the check \
         out of time, the server left running (exit 1). With a countdown first, --after-game or --when-empty it's \
         answered at once, its check coming then",
    ),
    ("server cancel <name>", "call off a countdown or a planned restart"),
    ("players [server]", "who's on, on every server (or one): written Name 1a2b3c4d (#4) [Server], with their rank"),
    ("ban <player> [time | perm] [--reason <text>]", "ban them from every server; a time makes it a kick that long"),
    ("unban <player | ID | address> [--reason <text>] [--yes]", "lift a ban on every server; asks first (--yes says yes)"),
    ("kick <player> [time] [--reason <text>]", "off every server: the server's own kick, or kept off for the time given"),
    ("pardon <player> [--reason <text>] [--yes]", "let a kicked player back on every server; asks first (--yes says yes)"),
    ("mute <player> [time] [--reason <text>] [--kind voice|text] [--shadow]", "nobody hears their voice or reads their chat, on every server (as they join, for someone away); --kind silences only that; --shadow: they aren't told, and what they say looks sent to them"),
    ("unmute <player> [--reason <text>] [--yes]", "lift a mute, on every server; asks first (--yes says yes)"),
    (
        "say <server|all> <text> [--by <name>]",
        "a [Server] line everyone on the server reads (all: every server, 4 at a time), as the console's own say for the host (--by: for someone else); then how many took it",
    ),
    ("warn <player> [--reason <text>]", "a private warning, recorded (as they next join, for someone away)"),
    (
        "team <player> <red|blue|green|orange|purple|gold|brown|pink> [--by <name>]",
        "move a player to a team, wherever they're on (the game says in chat whether it went); on the ledger",
    ),
    ("shuffle <server> [--by <name>]", "deal the players on a server onto its teams again, at random, in even sizes; on the ledger"),
    ("balance <server> [--by <name>]", "even a server's teams once, as its team balance does but at once on a gap of 2 (no minute's hold), one player at a time from the biggest team, dead players first, never one of the rank balance.keep_rank or above (admins, unless changed) or anyone on the keep list (not Project Reclaimer's own balance, by skill); on the ledger"),
    (
        "vpn allow <player | ID | address | range> [--note <text>] | vpn revoke <player | ID | address | range> | vpn check <address>",
        "who may join through a VPN anyway, on every server (on the ledger); revoke asks first (--yes says yes); check: why an address can or can't join (which VPN list it's on, on each server, and Huragok's own bans)",
    ),
    (
        "commands [<command> <everyone|member|probationary|moderator|admin|faculty|host|off|default>]",
        "every command with who may use it (each its own, D45; one you haven't given a rank yet is faculty only); with a command and a rank, set it (default: its own again)",
    ),
    ("strikes <player> [--clear [--rule <list>]] [--reason <text>] [--yes]", "their strikes; --clear clears them, and lifts what Vergil gave, asking first (--yes says yes)"),
    (
        "rules [words <rule>] | rules add <name> --words <w, w> [--steps <steps>] [--names-too yes|no] | rules edit <rule> [--name <name>] [--words <w, w>] [--steps <steps>] [--names-too yes|no] | rules retire <rule> | rules move <rule> up|down",
        "Vergil's word rules: each strike's step in turn (--steps \"mute 1d, shadowmute 1d, kick 1h, ban\": the ladder climbs mute, shadow mute, kick, ban; \"5: ban\" starts one at strike 5; report: a ticket for the staff only); a rule with strikes is retired, never deleted. Taking anything off asks first (--yes says yes)",
    ),
    ("names [ban <name> [--note <text>] | lift <name>]", "banned names: whoever uses one is kicked as they join, until they change it"),
    (
        "messages add <text> --every <time> [--server <name>]",
        "an interval message, on every server or one, once a minute at most: added to the turns of its interval's timer rule (\"Interval messages, every N minutes\"), or a new one. Listed, changed and removed as event rules (event-rules)",
    ),
    (
        "event-rules [show <rule> [--json] | templates | add --template <key> [--name <name>] [--channel <#channel>] [--off] | add --file <rule.json> [--off] | add <name> --when <line> [--if <line>]… --then <line>… [--on-servers <names|all>] [--limits <line>] [--off] | edit <rule> [--name <name>] [--when <line>] [--if <line>|none]… [--then <line>]… [--on-servers <names|all>] [--limits <line>] [--channel <#channel>] [--file <rule.json>] | on <rule> | off <rule> | move <rule> up|down | remove <rule> | try <rule> [<server>] [--send] | marks | unmark <number>]",
        "Vergil's event rules: WHEN something happens on a server, ONLY IF every condition holds, THEN its steps (say, tell, post to Discord, show a panel whose buttons are labels only…). Made from a template (templates lists them; one that posts needs --channel), a file (show --json writes one) or lines (--when join, --if \"players 2-16\", --then \"say: Hi {player}\"), read back in words, turned on and off, moved and removed (asked first; --yes says yes). try: what each step would do on a server, nothing sent; --send then sends its THEN steps once, as a test run that never counts toward its limits. marks lists the rules' marks and counters; unmark <number> lifts a mark (asked first)",
    ),
    (
        "rank <player> <player|member|probationary|moderator|admin|faculty|host> [--yes]",
        "set a player's rank, on every server; giving faculty or the host (given and taken only here, on the host's own machine) asks an extra confirm, and taking a rank down asks first (--yes says yes)",
    ),
    ("note <player> [--text <text>] | note remove <number>", "staff's notes on a player; with no text, their rank, notes and flags"),
    ("flag <player> <flag> [--reason <why>] [--clear]", "a flag on a player (one of the Discord bot's: watch, trusted…), or taken off"),
    (
        "server set <server> autostart|daily_restart|priority|reclaimer_update|mod_update|team_balance [<value> | --clear]",
        "a server's own settings Huragok keeps (never its files; team_balance: Vergil evens its teams, off until on); --clear: Huragok's",
    ),
    ("settings", "Huragok's own few settings, each with what it means"),
    (
        "discord feed <server> <channel|off> | discord channel <key> <channel> | --clear | discord kind <kind> <channel>",
        "where the bot posts: a server's feed (none until its channel is picked), each kind of channel, each kind of message",
    ),
    (
        "discord [claim | token [--clear] | on | off] [--json]",
        "the Discord bot: where it stands, what's posted where, and the link that invites it asking for exactly what's on; claim: a code for /huragok claim in your Discord; token: the bot's token, pasted on the next line (kept as a secret, never shown), then the invite link; on, off",
    ),
    (
        "install [--portable [--folder <folder>]] [--program <folder>] [--servers-folder <folder>] [--data-folder <folder>] [--autostart boot|login|off] [--yes]",
        "put Huragok where programs go (or say where it is) and set it up: where the servers are, and whether it starts by itself (at login on Windows; at boot recommended on macOS and Linux); --portable runs it from a folder of its own instead (--folder, or the one it's in), everything inside it: the program, its data and its servers, each folder a Huragok of its own. From an installed or another portable copy the data comes along, and servers that were in Huragok's own folder too. A folder holding the Python Huragok is offered for taking over in place: its files archived in the folder, its servers left running where they are",
    ),
    (
        "uninstall [--program <folder>] [--remove-data | --keep-data] [--yes]",
        "take Huragok away (stopped first; the servers keep running); it asks before the data, and never deletes the servers folder",
    ),
    (
        "autostart [off|login|boot] [--show] [--yes]",
        "whether Huragok starts by itself: at login, or on macOS and Linux at boot (Windows has at login only); --show prints what it would write, writing nothing. On Windows, a task at boot an earlier copy made is taken off (Windows asks for an administrator), and \"Log on as a batch job\" it gave your account offered back (--yes says yes)",
    ),
    ("move-data <folder>", "move the data folder (Huragok stopped); where it was keeps a pointer, so it's always found"),
    ("move-servers <folder> [--as-is]", "move the servers folder (every server stopped); --as-is points at servers already in that folder, moving nothing"),
    (
        "takeover [<folder>] [--check] [--undo] [--merge | --set-aside] [--yes]",
        "take over from the Python Huragok (its folder, or the one found running here): its last export becomes this Huragok's database, it closes with its servers left running, its activity log comes into the history (marked as the Python version's), they're picked up, and its start at login goes off; --check shows what it would do, changing nothing; --undo gives the servers back to it. A database this Huragok has of its own is your choice, asked: --merge brings the export into it (a copy of it as it was kept first), --set-aside renames it beside and kept. Merging into one with Discord tickets of its own leaves the Python bot's Discord records out, unless --yes and then yes typed when asked bring them too. Each step is logged; a takeover stopped half way is finished by running it again",
    ),
    (
        "update [--check]",
        "install Huragok's new version from its GitHub releases (the servers keep running; one that doesn't start within 2 minutes is put back); --check only looks and says what's out",
    ),
    ("selftest", "check this install end to end on this machine (folders, database, connection, starting by itself, firewall, a hidden server started and stopped) and write a report to send"),
    (
        "report [-o <file>]",
        "one text file to send when something's wrong: the versions, the status, the warnings, the newest self-test, what `takeover --check` says and the events (never a secret, never a player's address); works when Huragok won't start",
    ),
    (
        "export [--parts players,moderation,ranks,discord,stats,settings] [--secret token|webhooks|standin-key]… [-o <file.db.zst or folder>]",
        "a copy of what Huragok keeps, to bring into another Huragok once: every part unless --parts names some; a secret only when named, each with its warning (the file goes in the data folder unless -o says where); works whether Huragok runs or not",
    ),
    (
        "import <file> [--check] [--parts <p,p>] [--yes]",
        "an export from another Huragok, added to this one's (it never wipes anything): --check shows what it would add and changes nothing; --parts takes only those; one that gives faculty or the host asks first; Discord's part comes only into a Huragok with no Discord tickets of its own, unless --yes and a second yes typed here",
    ),
    (
        "cleanup [remove <number>… | remove all] [--yes]",
        "what Huragok made and no longer needs (the previous version, old console logs, temporary files, exports and reports left in its folder, the Python bot's webhook addresses once the takeover is proven), each with its size; nothing goes unless you pick it",
    ),
    (
        "setting <key> [<value> | --clear]",
        "one of Huragok's own settings (stats.relay, restarts.warn_seconds…): shown, set (as JSON: true, 30, \"04:00\"), or back to its default; while Huragok runs it's in force at once (`huragok settings` says when, for the few that wait), otherwise as Huragok next starts. A key Huragok doesn't read is refused, naming the close ones",
    ),
    (
        "licences [<crate>]",
        "the licence texts and copyright notices of the crates by other people Huragok is built from, which it carries inside it: every text once with its crates, or one crate's; it never starts Huragok",
    ),
];

/// The help: the banner, who's who, the commands.
pub fn help() -> String {
    let mut out = String::new();
    for line in lore::BANNER {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&format!("\nHuragok {}  ·  {}\n\nWho's who:\n", env!("CARGO_PKG_VERSION"), lore::MOTTO));
    for (tag, name, does) in lore::who_is_who() {
        out.push_str(&format!("  {tag}  {name:<15} {does}\n"));
    }
    out.push_str("\nCommands:\n");
    for (command, does) in COMMANDS {
        out.push_str(&format!("  huragok {command}\n      {does}\n"));
    }
    out.push_str(
        "\nEvery command takes --data <folder> (the data folder: one Huragok each) and --servers <folder> (the servers\n\
         folder, over its setting). A server is named by its name, its folder, or #n; `all` is every server.\n",
    );
    out
}

/// The command line, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// `--data`.
    pub data: Option<PathBuf>,
    /// `--servers`.
    pub servers: Option<PathBuf>,
    /// `--json`.
    pub json: bool,
    /// `--dismissed`: `check` shows the dismissed warnings too.
    pub dismissed: bool,
    /// `--now`: no countdown for the players.
    pub now: bool,
    /// `--after-game`.
    pub after_game: bool,
    /// `--when-empty`.
    pub when_empty: bool,
    /// `--reason`.
    pub reason: Option<String>,
    /// `--clear`: strikes cleared.
    pub clear: bool,
    /// `--rule`: one word list's.
    pub rule: Option<String>,
    /// `--by`: who acts, in the record (`Host` unless given).
    pub by: Option<String>,
    /// `--words`: a word rule's words, comma-separated.
    pub rule_words: Option<String>,
    /// `--steps`: a word rule's steps (`mute 1d, shadowmute 1d, kick 1h, ban`).
    pub steps: Option<String>,
    /// `--names-too`: a word rule checks names too (yes or no).
    pub names_too: Option<String>,
    /// `--name`: a word rule's new name.
    pub name: Option<String>,
    /// `--note`: a banned name's note.
    pub note: Option<String>,
    /// `--every`: how often an interval message goes.
    pub every: Option<String>,
    /// `--when`: an event rule's WHEN, as a line (`every 30`).
    pub when: Option<String>,
    /// `--if`: an event rule's conditions, a line each (given again for each).
    pub if_lines: Vec<String>,
    /// `--then`: an event rule's steps, a line each, in order.
    pub then_lines: Vec<String>,
    /// `--limits`: an event rule's cooldown, most an hour and zone (`cooldown 30, per_hour 60, zone local`).
    pub limits: Option<String>,
    /// `--on-servers`: the servers an event rule runs on (`Alpha, Bravo` or `all`).
    pub on_servers: Option<String>,
    /// `--channel`: where an event rule's posts go (`#staff`, one the bot can post in).
    pub channel: Option<String>,
    /// `--template`: the template an event rule starts from.
    pub template: Option<String>,
    /// `--file`: an event rule as JSON.
    pub file: Option<String>,
    /// `--off`: an event rule added switched off.
    pub off: bool,
    /// `--send`: an event rule's dry run sent once.
    pub send: bool,
    /// `--text`: what a note says.
    pub text: Option<String>,
    /// `--kind`: what a mute silences (voice, text or all).
    pub kind: Option<String>,
    /// `--shadow`: a shadow mute (they aren't told).
    pub shadow: bool,
    /// `--page`: the window's page to open on.
    pub page: Option<String>,
    /// `--server`: the server the window opens.
    pub server: Option<String>,
    /// `--program`: the program's folder (install, uninstall, autostart), over D11's.
    pub program: Option<PathBuf>,
    /// `--folder`: `install --portable`'s folder, everything inside it.
    pub folder: Option<PathBuf>,
    /// `--data-folder`: install moves the data folder there.
    pub data_folder: Option<PathBuf>,
    /// `--servers-folder`: install's servers folder.
    pub servers_folder: Option<PathBuf>,
    /// `--autostart`: install's choice (off, login, boot).
    pub autostart: Option<String>,
    /// `--autostarted`: the service was started by the system's entry.
    pub autostarted: bool,
    /// `--show`: what would be written, writing nothing.
    pub show: bool,
    /// `--yes`: no questions; what isn't given is left as it is.
    pub yes: bool,
    /// `--remove-data`: uninstall removes the data folder, without asking.
    pub remove_data: bool,
    /// `--keep-data`: uninstall keeps it, without asking.
    pub keep_data: bool,
    /// `--as-is`: move-servers points at the servers already in a folder.
    pub as_is: bool,
    /// `--portable`: install runs it from a folder of its own, everything in it (D20; `--folder`, or the one it's in).
    pub portable: bool,
    /// `--after <pid>[@<birth>]` (hidden): a fresh copy started in place of that process (the keeper's, D19, or an
    /// update's), known by its number and its birth (a copy from before 24 December 2026 passes the number alone).
    pub after: Option<service::keeper::Before>,
    /// `--fresh-starts <t,t>` (hidden): the times of the fresh starts that led to this one.
    pub fresh_starts: Vec<i64>,
    /// `--parts`: an export's parts, comma-separated.
    pub parts: Option<String>,
    /// `--secret`: a secret an export holds (named once each, or comma-separated).
    pub secrets: Vec<String>,
    /// `-o`, `--output`: where an export or a report goes.
    pub output: Option<PathBuf>,
    /// `--check`: an import only says what it would add, a takeover what it would do.
    pub check: bool,
    /// `--undo`: `takeover` gives the servers back to the Python Huragok.
    pub undo: bool,
    /// `--merge` or `--set-aside`: what a takeover does with a database this Huragok has of its own (D49).
    pub choice: Option<::takeover::Choice>,
    /// `--follow`: `logs` keeps going, line by line, as they're written.
    pub follow: bool,
    /// `--part`: `logs`' one part (`hrgk`, `supt`, `vrgl`).
    pub part: Option<String>,
    /// `--help`: the help, whatever else is typed.
    pub help: bool,
    /// `--version`: the version, whatever else is typed.
    pub version: bool,
    /// Everything else, in order.
    pub words: Vec<String>,
}

/// Reads the command line (options anywhere, `--name value` or `--name=value`).
pub fn parse(raw: &[String]) -> Result<Args, String> {
    let mut args = Args::default();
    let mut at = 0;
    while at < raw.len() {
        let word = raw[at].as_str();
        let (name, inline) = match word.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
            _ => (word, None),
        };
        let mut value = |what: &str| -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            at += 1;
            raw.get(at).cloned().ok_or_else(|| format!("{name} needs {what} after it"))
        };
        match name {
            "--data" => args.data = Some(PathBuf::from(value("a folder")?)),
            "--servers" => args.servers = Some(PathBuf::from(value("a folder")?)),
            "--reason" => args.reason = Some(value("the reason players read")?),
            "--rule" => args.rule = Some(value("a word list's name")?),
            "--by" => args.by = Some(value("who acts, as the record names them")?),
            "--words" => args.rule_words = Some(value("a rule's words, separated by commas")?),
            "--steps" => args.steps = Some(value("a rule's steps, like \"mute 1d, shadowmute 1d, kick 1h, ban\"")?),
            "--names-too" => args.names_too = Some(value("yes or no")?),
            "--name" => args.name = Some(value("a name")?),
            "--note" => args.note = Some(value("a note")?),
            "--every" => args.every = Some(value("a time, like 30m")?),
            "--when" => args.when = Some(value("a rule's WHEN, like \"every 30\" or join")?),
            "--if" => args.if_lines.push(value("a condition, like \"players 2-16\"")?),
            "--then" => args.then_lines.push(value("a step, like \"say: Hello {player}\"")?),
            "--limits" => args.limits = Some(value("limits, like \"cooldown 30, per_hour 60, zone local\"")?),
            "--on-servers" => args.on_servers = Some(value("servers, like \"Alpha, Bravo\", or all")?),
            "--channel" => args.channel = Some(value("a channel, like #staff")?),
            "--template" => args.template = Some(value("a template's key (`huragok event-rules templates` lists them)")?),
            "--file" => args.file = Some(value("a file")?),
            "--off" => args.off = true,
            "--send" => args.send = true,
            "--text" => args.text = Some(value("the words")?),
            "--kind" => args.kind = Some(value("what a mute silences: voice, text or all")?),
            "--shadow" => args.shadow = true,
            "--page" => args.page = Some(value("a page: servers, players, moderation, discord or huragok")?),
            "--server" => args.server = Some(value("a server's name")?),
            "--program" => args.program = Some(PathBuf::from(value("a folder")?)),
            "--folder" => args.folder = Some(PathBuf::from(value("a folder")?)),
            "--data-folder" => args.data_folder = Some(PathBuf::from(value("a folder")?)),
            "--servers-folder" => args.servers_folder = Some(PathBuf::from(value("a folder")?)),
            "--autostart" => args.autostart = Some(value("off, login or boot")?),
            "--autostarted" => args.autostarted = true,
            "--show" => args.show = true,
            "--yes" | "-y" => args.yes = true,
            "--remove-data" => args.remove_data = true,
            "--keep-data" => args.keep_data = true,
            "--as-is" => args.as_is = true,
            "--portable" => args.portable = true,
            "--undo" => args.undo = true,
            "--merge" => args.choice = Some(::takeover::Choice::Merge),
            "--set-aside" => args.choice = Some(::takeover::Choice::SetAside),
            "--after" => {
                let text = value("a process number")?;
                let before = service::keeper::Before::parse(&text);
                args.after = Some(before.ok_or_else(|| format!("--after takes a process number, and its birth after an @: not {text}"))?);
            }
            "--fresh-starts" => {
                let times = value("times")?;
                args.fresh_starts = times.split(',').filter(|t| !t.is_empty()).filter_map(|t| t.trim().parse().ok()).collect();
            }
            "--parts" => args.parts = Some(value("parts, separated by commas")?),
            "--secret" => args.secrets.push(value("a secret: token, webhooks or standin-key")?),
            "-o" | "--output" => args.output = Some(PathBuf::from(value("a file")?)),
            "--follow" | "-f" => args.follow = true,
            "--part" => args.part = Some(value("a part: hrgk, supt or vrgl")?),
            "--help" => args.help = true,
            "--version" => args.version = true,
            "--check" => args.check = true,
            "--clear" => args.clear = true,
            "--json" => args.json = true,
            "--dismissed" => args.dismissed = true,
            "--now" => args.now = true,
            "--after-game" => args.after_game = true,
            "--when-empty" => args.when_empty = true,
            other if other.starts_with("--") && other.len() > 2 => {
                return Err(format!("{other} isn't an option `huragok` knows (`huragok help` lists them)"));
            }
            _ => args.words.push(word.to_string()),
        }
        at += 1;
    }
    let restart = args.words.first().is_some_and(|w| w == "server") && args.words.get(1).is_some_and(|w| w == "restart");
    if [args.now && restart, args.after_game, args.when_empty].iter().filter(|on| **on).count() > 1 {
        return Err("--now, --after-game and --when-empty: pick one".into());
    }
    if args.remove_data && args.keep_data {
        return Err("--remove-data and --keep-data: pick one".into());
    }
    if args.folder.is_some() && !args.portable {
        return Err("--folder is the portable folder: `huragok install --portable --folder <folder>`".into());
    }
    if let Some(word) = &args.autostart
        && Start::parse(word).is_none()
    {
        return Err(format!("--autostart {word}: it's off, login or boot"));
    }
    Ok(args)
}

/// What's printed for `help` (`-h`, `--help`) and `version` (`-V`, `--version`), asked for anywhere on the line (the
/// options' reader takes `--help` and `--version` as its own): `None` for every other command.
pub fn quick(args: &Args) -> Option<String> {
    let first = args.words.first().map(String::as_str);
    if args.help || matches!(first, Some("help" | "-h")) {
        return Some(help());
    }
    if args.version || matches!(first, Some("version" | "-V")) {
        return Some(format!("huragok {}\n", env!("CARGO_PKG_VERSION")));
    }
    None
}

/// What `huragok licences [<crate>]` prints: the licence texts the program carries (`lore::licences`), all of them or
/// one crate's; else the exit code and why. Nothing of the service's or the data folder's is asked for.
pub fn licences_text(words: &[String]) -> Result<String, (u8, String)> {
    let carried = lore::licences::carried().map_err(|why| (FAILED, why))?;
    match words {
        [] => Ok(carried.all()),
        [name] => carried.one(name).ok_or_else(|| {
            let like = carried.like(name);
            let close = if like.is_empty() { String::new() } else { format!(" (close: {})", like.join(", ")) };
            (USAGE, format!("Huragok isn't built from a crate called '{name}'{close}; `huragok licences` prints them all"))
        }),
        _ => Err((USAGE, "huragok licences [<crate>]: one crate's name at most".to_owned())),
    }
}

/// `huragok licences [<crate>]`, printed (a pipe closed early, as `| more` quit, isn't an error).
fn licences(words: &[String]) -> u8 {
    use std::io::Write;
    match licences_text(words) {
        Ok(text) => {
            let _ = std::io::stdout().lock().write_all(text.as_bytes());
            DONE
        }
        Err((code, why)) => {
            eprintln!("{why}");
            code
        }
    }
}

/// The program's whole work: what `main` returns.
pub fn main(raw: Vec<OsString>) -> ExitCode {
    if raw.first().is_some_and(|first| first == process::HELPER) {
        // Hidden: Windows delivers Ctrl+Break only on a server's own console, so the process backend runs this
        // program again, attached to that console, to send it. Not in the help: nobody types it.
        return ExitCode::from(process::ctrl_break_main(raw.get(1).map(OsString::as_os_str)));
    }
    if raw.first().is_some_and(|first| first == install::account::ELEVATED) {
        // Hidden: run as an administrator (one UAC prompt) by `autostart` itself, or for a data folder another account
        // made (`carried`), for the steps that need one; it opens no database, and writes only the report it's given
        // (and, taking a folder over, that folder's owner and permissions)
        let words: Vec<String> = raw[1..].iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
        return ExitCode::from(install::account::elevated(&words, &mut Os));
    }
    let words: Vec<String> = raw.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
    let args = match parse(&words) {
        Ok(args) => args,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(USAGE);
        }
    };
    // The data folder as named, then where its pointer says the data is now (moved, 04)
    let start = start_of(&args);
    let data = DataFolder::new(&places::resolve(&start));
    if let Some(text) = quick(&args) {
        print!("{text}");
        return ExitCode::from(DONE);
    }
    // A pointer to a folder that isn't there: nothing runs on, or makes, an empty database in its place. `huragok`
    // alone opens the window apart, which says it; the licences touch no data folder; uninstall works without it. No
    // home folder to find the default one in, the same: never one guessed where this happens to run (I9)
    let command = args.words.first().map(String::as_str);
    let unplaced = args.data.is_none().then(|| places::unplaced(&start)).flatten().filter(|_| !matches!(command, None | Some("licences" | "licenses")));
    let pointing = places::pointer_problem(&start).filter(|_| !matches!(command, None | Some("licences" | "licenses" | "uninstall")));
    // A data folder this account may not open (a portable folder carried from another computer, made only its
    // account's there: H3): said, with the one command that gives it to this account, never a bare "access denied";
    // on Windows, with someone to answer, offered to be taken over behind the administrator's prompt after a full
    // warning (decided 24 December 2026), and the command carries on once it is
    let mut refused = places::refused(data.root()).filter(|_| !matches!(command, None | Some("licences" | "licenses")));
    let title = match (&unplaced, &refused) {
        (Some(_), _) => "Huragok: no home folder to find its data in",
        (None, Some(_)) if pointing.is_none() => "Huragok: its data folder is another account's",
        _ => "Huragok: its data folder isn't there",
    };
    if refused.is_some() && unplaced.is_none() && pointing.is_none() {
        if let Err(code) = carried::offer(&args, command, &data, title) {
            return ExitCode::from(code);
        }
        refused = None;
    }
    if let Some(why) = unplaced.or(pointing).or(refused) {
        eprintln!("{}", printable(&why));
        if command == Some("gui") {
            setup::refused_in_a_window(title, &why);
        }
        return ExitCode::from(FAILED);
    }
    let code = match args.words.first().map(String::as_str) {
        Some("service") => run_service(&args, &data),
        Some("status") => status(&data, args.json),
        Some("check") => check(&data, &args),
        Some("stop") => stop(&data),
        Some("server") => server(&data, &args),
        Some("players") => players(&data, &args),
        Some(verb @ ("ban" | "unban" | "kick" | "pardon" | "mute" | "unmute" | "warn")) => moderate(&data, &args, verb),
        Some("strikes") => strikes(&data, &args),
        Some("team") => team(&data, &args),
        Some("shuffle") => shuffle(&data, &args),
        Some("balance") => balance(&data, &args),
        Some("vpn") => vpn(&data, &args),
        Some("commands") => edit::commands(&data, &args),
        Some("say") => follow::say(&data, &args),
        Some("logs") => follow::logs(&data, &args),
        Some("rules") => edit::rules(&data, &args),
        Some("names") => edit::names(&data, &args),
        Some("messages") => event_rules::messages(&data, &args),
        Some("event-rules") => event_rules::event_rules(&data, &args),
        Some("rank") => edit::rank(&data, &args),
        Some("note") => edit::note(&data, &args),
        Some("flag") => edit::flag(&data, &args),
        Some("settings") => edit::settings(&data, &args),
        Some("discord") => discord(&data, &args),
        Some("gui") => {
            install::let_go_of_own_console(); // a console Windows opened for the window alone (before 11 24H2)
            window(&data, &args)
        }
        Some("console") => terminal_console(&data, &args),
        Some("install") => setup::install_command(&args, &start),
        Some("uninstall") => setup::uninstall_command(&args, &start, &data),
        Some("autostart") => setup::autostart_command(&args, &start),
        Some("move-data") => setup::move_data_command(&args, &start),
        Some("move-servers") => setup::move_servers_command(&args, &data),
        Some("setting") => setup::setting_command(&args, &data),
        Some("selftest") => selftest::selftest_command(&args, &start, &data),
        Some("update") => update::update_command(&data, &args),
        Some("takeover") => takeover::takeover_command(&args, &data),
        Some("report") => report::report_command(&args, &data),
        Some("export") => keep::export(&data, &args),
        Some("import") => keep::import(&data, &args),
        Some("cleanup") => keep::cleanup(&data, &args),
        Some("licences" | "licenses") => licences(&args.words[1..]),
        Some(other) => {
            eprintln!("`{other}` isn't a command `huragok` knows; `huragok help` lists them");
            USAGE
        }
        None => window_apart(&args),
    };
    ExitCode::from(code)
}

fn run_service(args: &Args, data: &DataFolder) -> u8 {
    if args.autostarted {
        // A console Windows opened for the service alone (a scheduled task before 11 24H2) closes
        install::let_go_of_own_console();
    }
    // Kept well from inside (D19): a crash is written down where it can be read (started by the system there's no
    // terminal) and a fresh copy started; so is a loop stuck
    let mut keeper = service::keeper::Keeper::new(relaunch(args, data), args.fresh_starts.clone());
    test_hooks(&mut keeper, data);
    let options = Options {
        data: data.root().to_path_buf(),
        servers: args.servers.clone(),
        echo: !args.autostarted,
        autostarted: args.autostarted,
        keeper: Some(keeper),
        after: args.after,
        // Huragok's own updates (D25): GitHub, and this program when it's installed or portable
        updates: update::setup(args, data, own_program().ok().as_deref()),
    };
    let ran = service::run(options);
    linger_for_a_test();
    match ran {
        Ok(()) => DONE,
        // Started by the system while it already runs: nothing wrong (systemd and launchd would count it a crash)
        Err(Failure::AlreadyRunning) if args.autostarted => DONE,
        Err(Failure::LeftStopped) => DONE,
        // The servers are the Python Huragok's (D25): said, and a start by the system ends quietly (systemd and
        // launchd would start it again every few seconds for an error)
        // What the system keeps of a service's output (Task Scheduler, systemd, launchd) never names this computer or
        // its account (decided 24 December 2026)
        Err(Failure::Python(why)) => {
            eprintln!("{}", service::scrub::kept(&format!("Huragok didn't start: {why}"), &[]));
            if args.autostarted { DONE } else { FAILED }
        }
        Err(Failure::AlreadyRunning) => {
            eprintln!("Huragok is already running for this data folder");
            ALREADY_RUNNING
        }
        Err(Failure::Fatal(why)) => {
            eprintln!("{}", service::scrub::kept(&format!("Huragok couldn't start: {why}"), &[]));
            FAILED
        }
    }
}

/// How the keeper starts a fresh copy of this service: the same program and the same folders, detached and outside
/// this one's job (as a command starts the service), told which process it replaces and the fresh starts so far.
fn relaunch(args: &Args, data: &DataFolder) -> service::keeper::Relaunch {
    let (data, servers, autostarted) = (data.root().to_path_buf(), args.servers.clone(), args.autostarted);
    // Its path as it started: an update renames the running program aside (`.old`), and a fresh copy is the one in
    // its place
    let program = own_program();
    std::sync::Arc::new(move |times: &[i64]| {
        let program = program.as_ref().map_err(|error| std::io::Error::new(error.kind(), error.to_string()))?;
        let mut command = Command::new(program);
        command.arg("service").arg("--data").arg(&data);
        if let Some(servers) = &servers {
            command.arg("--servers").arg(servers);
        }
        if autostarted {
            command.arg("--autostarted");
        }
        let times: Vec<String> = times.iter().map(i64::to_string).collect();
        // Known by its number and its birth: a number given to another process before the fresh copy looks is never
        // waited on (decided 24 December 2026)
        command.arg("--after").arg(service::keeper::Before::this().to_string()).arg("--fresh-starts").arg(times.join(","));
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        process::keep_own_handles();
        detached(&mut command).map(|_| ())
    })
}

/// Test-only ways to make a service crash or go deaf, built only with the stand-in (never shipped):
/// `HURAGOK_TEST_PANIC_AFTER` (seconds after this copy first answers: a thread panics; only in a copy no fresh start
/// led to, unless `HURAGOK_TEST_PANIC_ALWAYS` is set too), `HURAGOK_TEST_PANIC_WHEN` (a file: a thread panics once the
/// test has made it, only in a copy no fresh start led to), `HURAGOK_TEST_DEAF` (its own asking never gets an answer)
/// or `HURAGOK_TEST_DEAF_WHEN` (a file: well without asking until the test has made it, then never an answer) with
/// `HURAGOK_TEST_STUCK_MS` (the limit, and a tenth of it between looks), `HURAGOK_TEST_END_WHEN` (a file: a copy that
/// has started a fresh one doesn't end until the test has made it, as a thread held in a disk's wait keeps a process
/// from ending; only in a copy no fresh start led to) and `HURAGOK_TEST_LOCK_WAIT_MS` (how long a fresh copy waits for
/// the data folder once the one before it has ended).
#[cfg(feature = "stand-in")]
fn test_hooks(keeper: &mut service::keeper::Keeper, data: &DataFolder) {
    let number = |name: &str| std::env::var(name).ok().and_then(|value| value.parse::<u64>().ok());
    if let Some(when) = std::env::var_os("HURAGOK_TEST_END_WHEN").map(PathBuf::from)
        && keeper.fresh_starts.is_empty()
    {
        let relaunch = keeper.relaunch.clone();
        keeper.relaunch = std::sync::Arc::new(move |times: &[i64]| {
            relaunch(times)?;
            while !when.exists() {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(())
        });
    }
    if let Some(ms) = number("HURAGOK_TEST_LOCK_WAIT_MS") {
        keeper.lock_wait = Duration::from_millis(ms);
    }
    if let Some(seconds) = number("HURAGOK_TEST_PANIC_AFTER")
        && (keeper.fresh_starts.is_empty() || std::env::var_os("HURAGOK_TEST_PANIC_ALWAYS").is_some())
    {
        // Counted from once this copy answers, never from its start: on a slow start the panic came before the keeper's
        // hook was set, ended only its thread, and the test waited for a fresh start that never came (K3, 23 December
        // 2026)
        let data = data.clone();
        std::thread::spawn(move || {
            let answers = || {
                ipc::ask(&data, &Request::Status, Duration::from_secs(1))
                    .ok()
                    .and_then(|reply| reply.status)
                    .is_some_and(|status| status.pid == std::process::id())
            };
            while !answers() {
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_secs(seconds));
            panic!("a test's panic, on a thread of its own");
        });
    }
    // When the test says, never by a clock: a panic so many seconds after the start could come before the test had seen
    // this copy running its server, on a slow start (a cold start on WSL took longer than the 6 s it was given), and
    // the test took the fresh copy for the first one and waited for yet another (the keeper's panic test, 23 December
    // 2026)
    if let Some(when) = std::env::var_os("HURAGOK_TEST_PANIC_WHEN").map(PathBuf::from)
        && keeper.fresh_starts.is_empty()
    {
        std::thread::spawn(move || {
            while !when.exists() {
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("a test's panic, on a thread of its own");
        });
    }
    if std::env::var_os("HURAGOK_TEST_DEAF").is_some() {
        keeper.probe = Some(std::sync::Arc::new(|_| false));
    }
    // Deaf when the test says, never by the machine's speed: well until then without asking, as a starved machine's
    // asking could go unanswered for the short limit a test sets (K3)
    if let Some(when) = std::env::var_os("HURAGOK_TEST_DEAF_WHEN").map(PathBuf::from) {
        keeper.probe = Some(std::sync::Arc::new(move |_| !when.exists()));
    }
    if let Some(ms) = number("HURAGOK_TEST_STUCK_MS") {
        keeper.stuck_after = Duration::from_millis(ms);
        keeper.look_every = Duration::from_millis((ms / 10).max(50));
    }
}

#[cfg(not(feature = "stand-in"))]
fn test_hooks(_keeper: &mut service::keeper::Keeper, _data: &DataFolder) {}

/// Test-only, built only with the stand-in: `HURAGOK_TEST_LINGER_MS` keeps the service's process alive that long after
/// it has let go of its data folder, as a process's own ending does (its threads, its files closing) between the lock
/// let go and the process gone. Its program's file is in use until then: Windows refuses to delete it ("Access is
/// denied"), which made an uninstall straight after a stop fail now and then (2026-12-23).
#[cfg(feature = "stand-in")]
fn linger_for_a_test() {
    if let Some(ms) = std::env::var("HURAGOK_TEST_LINGER_MS").ok().and_then(|value| value.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

#[cfg(not(feature = "stand-in"))]
fn linger_for_a_test() {}

/// Not running, said as `status` says it: the lock is trusted over a connection that doesn't answer.
fn not_running(data: &DataFolder, unanswered: &Unanswered) -> u8 {
    if service::lock::held(data) {
        eprintln!("Huragok is running for this data folder but isn't answering ({unanswered})");
        FAILED
    } else {
        eprintln!("Huragok isn't running (data folder {})", data.root().display());
        NOT_RUNNING
    }
}

fn status(data: &DataFolder, json: bool) -> u8 {
    let reply = match ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT) {
        Ok(reply) => reply,
        Err(unanswered) => return not_running(data, &unanswered),
    };
    if json {
        println!("{}", ipc::to_line(&reply));
        return DONE;
    }
    let Some(status) = reply.status else {
        eprintln!("{}", printable(&reply.message));
        return FAILED;
    };
    print!("{}", status_text(&status));
    DONE
}

/// `status` as text: the mood line, the service, a line per server, then what's left out.
pub fn status_text(status: &ipc::Status) -> String {
    let mut out = format!("{}\n", printable(&status.mood));
    out.push_str(&format!(
        "Huragok {} · process {} · data {} · servers {}\n",
        printable(&status.version),
        status.pid,
        printable(&status.data),
        printable(&status.servers_folder)
    ));
    if !status.rows.is_empty() {
        let width = status.rows.iter().map(|row| row.name.chars().count()).max().unwrap_or(6).max(6);
        out.push_str(&format!("\n  #  {:<width$}  {:<5}  {:<34}  {:<7}  DETAIL\n", "SERVER", "PORT", "STATUS", "PLAYERS"));
        for (index, row) in status.rows.iter().enumerate() {
            let players = row.players.map_or_else(|| "-".to_string(), |count| count.to_string());
            out.push_str(&format!(
                "  {:<2} {:<width$}  {:<5}  {:<34}  {:<7}  {}\n",
                index + 1,
                printable(&row.name),
                row.port,
                printable(&row.status),
                players,
                printable(&row.detail)
            ));
        }
    }
    for (index, row) in status.rows.iter().enumerate() {
        let wrong = row.raised.iter().filter(|w| !w.dismissed && w.wrong()).count() + row.warnings.len();
        if wrong > 0 {
            let what = if wrong == 1 { "1 thing".to_string() } else { format!("{wrong} things") };
            out.push_str(&format!("  ! #{} {}: {what} to look at (huragok check \"{}\")\n", index + 1, printable(&row.name), printable(&row.name)));
        }
    }
    for problem in &status.problems {
        out.push_str(&format!("  ! {}\n", printable(problem)));
    }
    out
}

/// The server rows a `check` names: every one, or the one named (its name or slug, any case, or `#n`).
fn checked_rows<'s>(status: &'s ipc::Status, server: Option<&str>) -> Result<Vec<&'s ipc::Row>, String> {
    let Some(name) = server.map(str::trim).filter(|name| !name.is_empty() && *name != "all") else {
        return Ok(status.rows.iter().collect());
    };
    let lower = name.to_lowercase();
    let by_number = lower.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()).and_then(|n| status.rows.get(n.wrapping_sub(1)));
    let found = by_number.or_else(|| status.rows.iter().find(|row| row.name.to_lowercase() == lower || row.slug == lower));
    found.map(|row| vec![row]).ok_or_else(|| format!("no server called '{name}'"))
}

/// `check` as text: each server's warnings that are about its setup (refused first, each with what to do and its id
/// for `dismiss`), what else is wrong with it, and the folders left out. With it, whether anything is wrong (not only
/// worth knowing).
pub fn check_text(status: &ipc::Status, rows: &[&ipc::Row], dismissed: bool) -> (String, bool) {
    let mut out = String::new();
    let mut wrong = false;
    let mut hidden = 0;
    for row in rows {
        let shown: Vec<&ipc::Warned> = row.raised.iter().filter(|w| w.check && (dismissed || !w.dismissed)).collect();
        hidden += row.raised.iter().filter(|w| w.check && w.dismissed && !dismissed).count();
        if shown.is_empty() && row.warnings.is_empty() {
            out.push_str(&format!("{}: nothing to look at\n", printable(&row.name)));
            continue;
        }
        out.push_str(&format!("{}\n", printable(&row.name)));
        for warning in shown {
            let mark = warnings::Kind::from_key(&warning.kind).map_or("i", warnings::Kind::mark);
            let dismissed = if warning.dismissed { " (dismissed)" } else { "" };
            out.push_str(&format!("  {mark} {}{dismissed}: {}\n", warning.word(), printable(&warning.text)));
            if !warning.fix.is_empty() {
                out.push_str(&format!("      {}\n", printable(&warning.fix)));
            }
            out.push_str(&format!("      [{}]\n", printable(&warning.id)));
            wrong |= warning.wrong() && !warning.dismissed;
        }
        for other in &row.warnings {
            out.push_str(&format!("  ! {}\n", printable(other)));
            wrong = true;
        }
    }
    if rows.len() == status.rows.len() {
        for problem in &status.problems {
            out.push_str(&format!("! {}\n", printable(problem)));
            wrong = true;
        }
    }
    if hidden > 0 {
        out.push_str(&format!("({hidden} dismissed: huragok check --dismissed shows them)\n"));
    }
    if status.rows.is_empty() {
        out.push_str(&format!("no servers yet in {}\n", printable(&status.servers_folder)));
    }
    (out, wrong)
}

/// `huragok check`: what's wrong with each server's setup; `check dismiss` and `check undismiss`. Through the running
/// service (started first when it isn't running, A4). Exits 1 when something is wrong.
fn check(data: &DataFolder, args: &Args) -> u8 {
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{why}");
        return FAILED;
    }
    let request = match args.words.get(1).map(String::as_str) {
        Some("dismiss") => match (args.words.get(2), args.words.get(3)) {
            (Some(server), Some(warning)) => Some(Request::Dismiss { server: server.clone(), warning: warning.clone() }),
            _ => {
                eprintln!("huragok check dismiss <server> <warning>: the warning's id, as `huragok check` shows it in [brackets]");
                return USAGE;
            }
        },
        Some("undismiss") => match args.words.get(2) {
            Some(server) => Some(Request::Undismiss { server: server.clone() }),
            None => {
                eprintln!("huragok check undismiss <server>");
                return USAGE;
            }
        },
        _ => None,
    };
    if let Some(request) = request {
        return match ipc::ask(data, &request, ipc::ANSWER_WAIT) {
            Ok(reply) if reply.ok => {
                println!("{}", printable(&reply.message));
                DONE
            }
            Ok(reply) => {
                eprintln!("{}", printable(&reply.message));
                FAILED
            }
            Err(unanswered) => {
                eprintln!("{unanswered}");
                FAILED
            }
        };
    }
    let status = match ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT) {
        Ok(reply) => match reply.status {
            Some(status) => status,
            None => {
                eprintln!("{}", printable(&reply.message));
                return FAILED;
            }
        },
        Err(unanswered) => {
            eprintln!("{unanswered}");
            return FAILED;
        }
    };
    let server = args.words.get(1..).map(|w| w.join(" "));
    let rows = match checked_rows(&status, server.as_deref()) {
        Ok(rows) => rows,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    let (text, wrong) = check_text(&status, &rows, args.dismissed);
    if args.json {
        let shown: Vec<serde_json::Value> = rows
            .iter()
            .map(|row| serde_json::json!({"server": row.name, "warnings": row.raised.iter().filter(|w| w.check).collect::<Vec<_>>(), "other": row.warnings}))
            .collect();
        println!("{}", serde_json::Value::Array(shown));
    } else {
        print!("{text}");
    }
    // 1 when something is wrong, with --json too, so a script can tell (the audit of 7 December 2026, G15)
    if wrong { FAILED } else { DONE }
}

fn stop(data: &DataFolder) -> u8 {
    let running = service_process(data);
    let reply = match ipc::ask(data, &Request::Stop, ipc::ANSWER_WAIT) {
        Ok(reply) => reply,
        Err(unanswered) => return not_running(data, &unanswered),
    };
    println!("{}", printable(&reply.message));
    if let Err(why) = wait_stopped(data, running) {
        eprintln!("{why}");
        return FAILED;
    }
    println!("Huragok has stopped");
    DONE
}

/// The service's own process, known by its number and its birth, asked before it's told to stop; `None` when it
/// doesn't answer.
pub(crate) fn service_process(data: &DataFolder) -> Option<process::Process> {
    let pid = ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT).ok()?.status?.pid;
    process::ProcessTable::of(&[pid]).process(pid)
}

/// Waits, up to [`STOP_WAIT`] in all, until a Huragok told to stop has let go of its data folder and its process (when
/// known) has ended. The process ends after the lock is let go (its threads, its files closing), and the program it
/// runs from is in use until then: an uninstall that deleted it as soon as the lock was free got "Access is denied" on
/// Windows now and then (2026-12-23).
pub(crate) fn wait_stopped(data: &DataFolder, running: Option<process::Process>) -> Result<(), String> {
    let deadline = Instant::now() + STOP_WAIT;
    while service::lock::held(data) {
        if Instant::now() >= deadline {
            return Err(format!("Huragok said it's closing, but it still holds its data folder after {} s", STOP_WAIT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if let Some(running) = running {
        while process::is_running(running) {
            if Instant::now() >= deadline {
                return Err(format!(
                    "Huragok has let go of its data folder, but its process ({}) still hasn't ended after {} s",
                    running.pid,
                    STOP_WAIT.as_secs()
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

fn server(data: &DataFolder, args: &Args) -> u8 {
    if args.words.get(1).is_some_and(|word| word == "set") {
        return edit::server_set(data, args);
    }
    let (Some(action), Some(name)) = (args.words.get(1), args.words.get(2)) else {
        eprintln!("huragok server <start|stop|restart|cancel> <name> | server set <name> <setting> <value>");
        return USAGE;
    };
    let action = match action.as_str() {
        "start" => Action::Start,
        "stop" => Action::Stop,
        "restart" => Action::Restart,
        "cancel" => Action::Cancel,
        other => {
            eprintln!("`server {other}`: it's start, stop, restart or cancel");
            return USAGE;
        }
    };
    if args.words.len() > 3 {
        eprintln!("one server at a time (or `all`); put a reason in --reason \"...\"");
        return USAGE;
    }
    let when = if args.after_game {
        When::AfterGame
    } else if args.when_empty {
        When::WhenEmpty
    } else {
        When::Now
    };
    if when != When::Now && action != Action::Restart {
        eprintln!("--after-game and --when-empty are for a restart");
        return USAGE;
    }
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{why}");
        return FAILED;
    }
    let request = Request::Server {
        action,
        server: name.clone(),
        when,
        immediate: args.now,
        reason: args.reason.clone().unwrap_or_default(),
    };
    // A restart now is answered once its `dedicated check` is over (decided 24 December 2026), so it's waited on for
    // that check's limit and a margin; never forever
    let wait = if request.waits_for_check() { ipc::RESTART_WAIT } else { ipc::ANSWER_WAIT };
    match ipc::ask(data, &request, wait) {
        Ok(reply) => {
            let (lines, code) = server_said(&request, &reply);
            for line in lines {
                println!("{line}");
            }
            code
        }
        Err(unanswered) => {
            eprintln!("{unanswered}");
            if request.waits_for_check() {
                eprintln!("{UNSURE}");
            }
            FAILED
        }
    }
}

/// Said when a restart now's outcome couldn't be waited for: where to find it.
const UNSURE: &str = "How the restart went (its `dedicated check`, then the restart) is in the server's row and Huragok's log: \
                      `huragok status`, `huragok logs --follow`.";

/// What `huragok server ...` prints, a line each, and its exit code, from the service's reply. A restart now's
/// answers are each server's `dedicated check` outcome (decided 24 December 2026: "it'll matter in logs to see what
/// actually happens"); a Huragok older than this command (mid-update) answered before the check, and that's said, so
/// a log never takes its answer for the outcome.
fn server_said(request: &Request, reply: &ipc::Reply) -> (Vec<String>, u8) {
    let mut lines = Vec::new();
    if reply.answers.is_empty() {
        lines.push(printable(&reply.message));
    }
    for answer in &reply.answers {
        lines.push(format!("{}: {}", printable(&answer.server), printable(&answer.message)));
    }
    if request.waits_for_check() && !reply.waited && !reply.answers.is_empty() {
        lines.push(format!("The Huragok running is older than this command, so it answered before `dedicated check` finished. {UNSURE}"));
    }
    (lines, if reply.ok { DONE } else { FAILED })
}

/// One of Vergil's requests: the service started first when it isn't running (A4), its answer printed.
fn ask_vergil(data: &DataFolder, args: &Args, request: Request) -> u8 {
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{why}");
        return FAILED;
    }
    match ipc::ask(data, &request, ipc::ANSWER_WAIT) {
        Ok(reply) => {
            // Line by line: control characters from players never reach the terminal
            for line in reply.message.lines() {
                if reply.ok { println!("{}", printable(line)) } else { eprintln!("{}", printable(line)) }
            }
            if reply.ok { DONE } else { FAILED }
        }
        Err(unanswered) => {
            eprintln!("{unanswered}");
            FAILED
        }
    }
}

/// Whether a word is a time a moderation command takes last: `30m`, `7d`, `perm`.
fn is_time_word(word: &str) -> bool {
    let lower = word.to_lowercase();
    if ["perm", "permanent", "forever"].contains(&lower.as_str()) {
        return true;
    }
    let mut chars = lower.chars();
    matches!(chars.next_back(), Some('s' | 'm' | 'h' | 'd' | 'w')) && !chars.as_str().is_empty() && chars.all(|c| c.is_ascii_digit())
}

fn players(data: &DataFolder, args: &Args) -> u8 {
    let server = args.words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
    ask_vergil(data, args, Request::Players { server })
}

/// `ban`, `unban`, `kick`, `pardon`, `mute`, `unmute`, `warn`: the player's words, then a time last (for the ones
/// that take one).
fn moderate(data: &DataFolder, args: &Args, verb: &str) -> u8 {
    let mut words: Vec<String> = args.words[1..].to_vec();
    if words.is_empty() {
        eprintln!("huragok {verb} <player>: their name, player ID, or its first 8 characters");
        return USAGE;
    }
    let timed = matches!(verb, "ban" | "kick" | "mute");
    let time = if timed && words.len() > 1 && words.last().is_some_and(|w| is_time_word(w)) { words.pop() } else { None };
    // A lift asks first, as the guide says anything that removes or lifts does; --yes says yes (decided 22
    // December 2026; the audit of 7 December 2026, G3)
    let question = match verb {
        "unban" => Some(format!("Unban {}? The ban is lifted on every server.", words.join(" "))),
        "unmute" => Some(format!("Unmute {}? Their mute is lifted on every server.", words.join(" "))),
        "pardon" => Some(format!("Pardon {}? Their kick is lifted on every server, so they may join again.", words.join(" "))),
        _ => None,
    };
    if let Some(question) = question
        && !edit::sure(args, &question)
    {
        return FAILED;
    }
    let request = Request::Moderate {
        what: verb.to_string(),
        player: words.join(" "),
        time,
        reason: args.reason.clone().unwrap_or_default(),
        by: args.by.clone().unwrap_or_default(),
        kind: if verb == "mute" { args.kind.clone().unwrap_or_default() } else { String::new() },
        shadow: verb == "mute" && args.shadow,
    };
    ask_vergil(data, args, request)
}

/// `huragok vpn allow <target> [--note]`, `vpn revoke <target>`, `vpn check <address>` (P12, P13).
fn vpn(data: &DataFolder, args: &Args) -> u8 {
    let target = args.words.get(2..).map(|w| w.join(" ")).unwrap_or_default();
    let by = args.by.clone().unwrap_or_default();
    let request = match (args.words.get(1).map(String::as_str), target.trim().is_empty()) {
        (Some("allow"), false) => Request::Vpn { allow: true, target, note: args.note.clone().unwrap_or_default(), by },
        (Some("revoke"), false) => {
            if !edit::sure(args, &format!("Take {target}'s way through the VPN block back? On every server, a VPN keeps them out again.")) {
                return FAILED;
            }
            Request::Vpn { allow: false, target, note: String::new(), by }
        }
        (Some("check"), false) => {
            if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
                eprintln!("{why}");
                return FAILED;
            }
            // Every server is asked: their consoles' own wait, and a little more
            return match ipc::ask(data, &Request::CheckIp { ip: target, by }, Duration::from_secs(30)) {
                Ok(reply) => {
                    for line in reply.message.lines() {
                        if reply.ok { println!("{}", printable(line)) } else { eprintln!("{}", printable(line)) }
                    }
                    if reply.ok { DONE } else { FAILED }
                }
                Err(unanswered) => {
                    eprintln!("{unanswered}");
                    FAILED
                }
            };
        }
        _ => {
            eprintln!("huragok vpn allow <player | ID | address | range> [--note <text>] | vpn revoke <…> | vpn check <address>");
            return USAGE;
        }
    };
    ask_vergil(data, args, request)
}

/// `huragok team <player> <team>`: the team is the last word.
fn team(data: &DataFolder, args: &Args) -> u8 {
    if args.words.len() < 3 {
        eprintln!("huragok team <player> <{}>", vergil::command::TEAMS.join("|"));
        return USAGE;
    }
    let team = args.words[args.words.len() - 1].clone();
    let player = args.words[1..args.words.len() - 1].join(" ");
    ask_vergil(data, args, Request::Team { player, team, by: args.by.clone().unwrap_or_default() })
}

/// `huragok shuffle <server>`.
fn shuffle(data: &DataFolder, args: &Args) -> u8 {
    let server = args.words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
    if server.trim().is_empty() {
        eprintln!("huragok shuffle <server>");
        return USAGE;
    }
    ask_vergil(data, args, Request::Shuffle { server, by: args.by.clone().unwrap_or_default() })
}

/// `huragok balance <server>`: team balance run once there (C2).
fn balance(data: &DataFolder, args: &Args) -> u8 {
    let server = args.words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
    if server.trim().is_empty() {
        eprintln!("huragok balance <server>");
        return USAGE;
    }
    ask_vergil(data, args, Request::Balance { server, by: args.by.clone().unwrap_or_default() })
}

fn strikes(data: &DataFolder, args: &Args) -> u8 {
    let player = args.words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
    if player.trim().is_empty() {
        eprintln!("huragok strikes <player> [--clear [--rule <list>]]");
        return USAGE;
    }
    if args.rule.is_some() && !args.clear {
        eprintln!("--rule goes with --clear");
        return USAGE;
    }
    if args.clear {
        let lists = args.rule.as_deref().map_or_else(|| "on every word rule".to_string(), |rule| format!("on the {rule} rule"));
        let question = format!(
            "Clear {player}'s strikes {lists}? Their ladder starts again from its first step, and the mutes and kicks Vergil gave for them are lifted on every server. Nothing puts them back."
        );
        if !edit::sure(args, &question) {
            return FAILED;
        }
    }
    let request = Request::Strikes { player, clear: args.clear, rule: args.rule.clone(), reason: args.reason.clone().unwrap_or_default() };
    ask_vergil(data, args, request)
}

/// `huragok discord`: the bot's view, a claim code, its token, on or off.
fn discord(data: &DataFolder, args: &Args) -> u8 {
    if let Some(code) = edit::discord(data, args) {
        return code;
    }
    let request = match args.words.get(1).map(String::as_str) {
        None => Request::Discord,
        Some("claim") => Request::DiscordClaim,
        Some("on") => Request::DiscordSwitch { on: true },
        Some("off") => Request::DiscordSwitch { on: false },
        Some("token") if args.clear => Request::DiscordToken { token: ipc::Secret(String::new()) },
        Some("token") => {
            if args.words.len() > 2 {
                // Never on the command line: it would stay in the shell's history and the process list
                eprintln!("the token is never typed on the command line: run `huragok discord token` and paste it on the next line");
                return USAGE;
            }
            match read_token() {
                Some(token) => Request::DiscordToken { token: ipc::Secret(token) },
                None => {
                    eprintln!("no token came: paste it on the line after `huragok discord token`");
                    return USAGE;
                }
            }
        }
        Some(other) => {
            eprintln!("huragok discord {other}: it's claim, token, on, off, feed, channel or kind (or nothing, to see the bot)");
            return USAGE;
        }
    };
    if let Err(why) = ensure_running(data, &crate::start_of(args), args.servers.as_deref()) {
        eprintln!("{why}");
        return FAILED;
    }
    let reply = match ipc::ask(data, &request, ipc::ANSWER_WAIT) {
        Ok(reply) => reply,
        Err(unanswered) => {
            eprintln!("{unanswered}");
            return FAILED;
        }
    };
    if let Some(view) = &reply.discord {
        if args.json {
            println!("{}", serde_json::to_string_pretty(view).unwrap_or_default());
        } else {
            print!("{}", discord_lines(view));
        }
        return DONE;
    }
    for line in reply.message.lines() {
        if reply.ok { println!("{}", printable(line)) } else { eprintln!("{}", printable(line)) }
    }
    if reply.ok { DONE } else { FAILED }
}

/// The token from the next line of input (a prompt first when it's a terminal). Never echoed back by Huragok, nor by
/// the terminal: what's pasted isn't shown (the audit of 7 December 2026, G16: it sat on the screen and in the
/// scrollback, on a stream for anyone watching).
fn read_token() -> Option<String> {
    use std::io::{BufRead, IsTerminal, Write};
    let terminal = std::io::stdin().is_terminal();
    if terminal {
        eprintln!("{}", gui::BOT_OF_ITS_OWN);
        eprint!("The bot's token (from the Discord Developer Portal, the Bot page; it isn't shown as it's pasted): ");
        let _ = std::io::stderr().flush();
    }
    let typing = terminal.then(install::unechoed);
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    if typing.is_some_and(|typing| typing.hidden()) {
        eprintln!(); // the Enter that ended it wasn't shown either
    }
    read.ok()?;
    let token = line.trim().to_string();
    (!token.is_empty()).then_some(token)
}

/// The bot's view as lines, as the window's Discord page shows it.
pub fn discord_lines(view: &ipc::DiscordView) -> String {
    let mut out = String::new();
    let state = if view.mode != "bot" {
        "The bot is off (`huragok discord on` switches it on).".to_string()
    } else if view.online {
        format!("Online as {} in {}", view.bot, view.guild)
    } else {
        format!("Not online: {}", view.phase)
    };
    out.push_str(&format!("{}
", printable(&state)));
    if let Some(slow) = &view.slow {
        out.push_str(&format!("Discord asked it to wait: {}
", printable(slow)));
    }
    for problem in &view.problems {
        out.push_str(&format!("! {}
", printable(problem)));
    }
    for refused in &view.blocked {
        out.push_str(&format!("Discord refused: {}
", printable(refused)));
    }
    let guild = match (view.guild_id.is_empty(), view.guild.is_empty()) {
        (true, _) => "none picked yet: `huragok discord claim`, then /huragok claim in the Discord it's for".to_string(),
        (false, true) => view.guild_id.clone(),
        (false, false) => format!("{} ({})", view.guild, view.guild_id),
    };
    out.push_str(&format!("Its Discord: {}
", printable(&guild)));
    out.push_str(&format!("Token: {}
", if view.has_token { "kept" } else { "not set (`huragok discord token`)" }));
    if !view.invite.is_empty() {
        // D27: asking for exactly what the features turned on need
        out.push_str(&format!("Invite it (asking for exactly what's on): {}
", printable(&view.invite)));
    }
    out.push_str(&format!("Logins today: {} · waiting to go: {}
", view.logins_today, view.waiting));
    out.push_str("Channels:
");
    for channel in &view.channels {
        let place = if !channel.name.is_empty() {
            format!("#{}", channel.name)
        } else if channel.id.is_empty() {
            "not set".to_string()
        } else {
            format!("{} (not found)", channel.id)
        };
        let mut line = format!("  {:<14} {}", channel.key, place);
        if !channel.set && !channel.id.is_empty() {
            line.push_str(" (falls back)");
        }
        if let Some(why) = &channel.blocked {
            line.push_str(&format!(" refused: {why}"));
        }
        out.push_str(&format!("{}
", printable(&line)));
        if !channel.kinds.is_empty() {
            out.push_str(&format!("      {}
", printable(&channel.kinds.join(", "))));
        }
    }
    if !view.feeds.is_empty() {
        out.push_str("Server feeds:
");
        for (server, id, name) in &view.feeds {
            let place = if name.is_empty() { id.clone() } else { format!("#{name}") };
            out.push_str(&format!("  {} {}
", printable(server), printable(&place)));
        }
    }
    out
}

/// The page `--page` names (the Servers page without one).
fn page_of(args: &Args) -> Result<lore::Page, String> {
    match &args.page {
        None => Ok(lore::Page::Servers),
        Some(name) => gui::page_named(name)
            .ok_or_else(|| format!("--page {name}: it's servers, players, moderation, discord or huragok")),
    }
}

/// `huragok console`: Huragok in this terminal (D39, L3), full screen, onto this data folder's own service (started if
/// it isn't running, as the window does); it returns once it's quit, and Huragok keeps running.
fn terminal_console(data: &DataFolder, args: &Args) -> u8 {
    let (folder, start, servers) = (data.clone(), start_of(args), args.servers.clone());
    let starter: console::link::Starter = Arc::new(move || ensure_running(&folder, &start, servers.as_deref()));
    match console::run(console::Options { data: data.clone(), starter }) {
        Ok(()) => DONE,
        Err(why) => {
            eprintln!("{}", printable(&why));
            FAILED
        }
    }
}

/// `huragok gui`: the window, here; it returns once the window is closed, and Huragok keeps running.
fn window(data: &DataFolder, args: &Args) -> u8 {
    let page = match page_of(args) {
        Ok(page) => page,
        Err(why) => {
            eprintln!("{why}");
            return USAGE;
        }
    };
    // The first launch (D20): installed as a program, or portable from here, asked before anything is made
    let (mut data, mut start) = (data.clone(), start_of(args));
    if args.data.is_none() && args.servers.is_none() {
        match setup::first_launch() {
            Ok(Some(chosen)) => {
                start = chosen.root().to_path_buf();
                data = chosen;
            }
            Ok(None) => {}
            Err(code) => return code,
        }
    }
    let data = &data;
    // A takeover from the Python Huragok stopped half way (D25): finished or undone first, as the host says
    if service::handover::in_progress(data) {
        setup::interrupted_takeover(data);
    }
    let (folder, named, servers) = (data.clone(), start.clone(), args.servers.clone());
    let starter: gui::link::Starter = Arc::new(move || ensure_running(&folder, &named, servers.as_deref()));
    // The self-test and a report run with the folder as named too (K2)
    match gui::run(gui::Options { data: data.clone(), named: start, page, starter, server: args.server.clone() }) {
        Ok(gui::Opened::Closed) => DONE,
        Ok(gui::Opened::AlreadyOpen) => {
            println!("Huragok's window is already open for this data folder: it comes forward");
            DONE
        }
        Err(why) => {
            eprintln!("{why}");
            FAILED
        }
    }
}

/// `huragok` alone: the window, apart from this terminal (or the console Windows opens for a double click, which
/// closes at once), so closing either never touches the other.
fn window_apart(args: &Args) -> u8 {
    if let Err(why) = page_of(args) {
        eprintln!("{why}");
        return USAGE;
    }
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(error) => {
            eprintln!("couldn't find its own program: {error}");
            return FAILED;
        }
    };
    let mut command = Command::new(program);
    command.args(window_arguments(args));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    process::keep_own_handles();
    match detached(&mut command) {
        Ok(_) => {
            println!("Huragok's window is opening (`huragok help` lists the commands)");
            DONE
        }
        Err(error) => {
            eprintln!("couldn't open the window: {error}");
            FAILED
        }
    }
}

/// What `huragok` alone passes to the window it opens apart. The data folder only when the host named one: the
/// window asks the first launch's question (D20) only when nobody did, and a folder passed on here, worked out from
/// the defaults, made a double-clicked first start skip it and quietly use AppData (found on a test PC, 2 December
/// 2026). The window works the same folder out for itself. The folder as named, never where its pointer leads: the
/// window starts Huragok, and runs its self-test, through the entry named after it, as `huragok autostart --data`
/// names it (K2, 23 December 2026: after `huragok move-data` they looked for one named after the moved-to folder).
fn window_arguments(args: &Args) -> Vec<std::ffi::OsString> {
    let mut out: Vec<std::ffi::OsString> = vec!["gui".into()];
    if let Some(named) = &args.data {
        out.push("--data".into());
        out.push(named.into());
    }
    if let Some(servers) = &args.servers {
        out.push("--servers".into());
        out.push(servers.into());
    }
    if let Some(page) = &args.page {
        out.push("--page".into());
        out.push(page.into());
    }
    if let Some(server) = &args.server {
        out.push("--server".into());
        out.push(server.into());
    }
    out
}

/// The data folder as named: `--data`, else the one this program's place gives (a portable copy's, or the default).
/// The data is where its pointer leads (`places::resolve`); an entry for starting by itself is named after this one.
pub(crate) fn start_of(args: &Args) -> PathBuf {
    args.data.clone().unwrap_or_else(|| install::setup::start_folder(std::env::current_exe().ok().as_deref()))
}

/// A4: commands go through the running service, which they start if it isn't running, then wait for it to answer.
/// `start` is the data folder as named ([`start_of`]), which its entry for starting by itself is named after.
pub fn ensure_running(data: &DataFolder, start: &Path, servers: Option<&Path>) -> Result<(), String> {
    match ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT) {
        Ok(_) => return Ok(()),
        Err(Unanswered::NoAnswer(why)) => return Err(format!("Huragok is running but didn't answer ({why})")),
        Err(older @ Unanswered::Older) => return Err(older.to_string()),
        Err(Unanswered::NotRunning) => {}
    }
    // Through its entry for starting by itself, if it has one, so the system keeps it up (a crash started again)
    let mut child = if servers.is_none() && start_through_entry(data, start) {
        None
    } else {
        Some(start_service(data, servers).map_err(|error| format!("couldn't start Huragok: {error}"))?)
    };
    let deadline = Instant::now() + START_WAIT;
    loop {
        if ipc::ask(data, &Request::Status, ipc::ANSWER_WAIT).is_ok() {
            return Ok(());
        }
        if let Some(Ok(Some(exit))) = child.as_mut().map(Child::try_wait)
            && exit.code() != Some(i32::from(ALREADY_RUNNING))
        {
            // (Another command starting it at the same moment won: that one is waited for)
            let lines = data.startup_lines(6);
            let said = if lines.is_empty() { String::new() } else { format!(":\n  {}", lines.join("\n  ")) };
            return Err(format!("Huragok couldn't start ({exit}){said}"));
        }
        if Instant::now() >= deadline {
            return Err(format!("Huragok didn't answer within {} s of starting", START_WAIT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The data folder as an entry names it: the default one when `data` is where the default's pointer leads, else the
/// folder as named (`start`), as `huragok autostart --data` names its entry. Named after where its pointer leads, the
/// commands for a data folder moved with `huragok move-data` found no entry and started the service directly, outside
/// the system's care (the window's fixer's N1, 23 December 2026).
fn entry_start(data: &DataFolder, start: &Path) -> (PathBuf, bool) {
    let default = places::default_data();
    if places::same_place(&places::plain(&places::resolve(&default)), data.root()) {
        (default, true)
    } else {
        (start.to_path_buf(), false)
    }
}

/// Starts the service through this data folder's entry for starting by itself, if it has one: whether it asked. An
/// entry at boot that won't start is said: started here instead, Huragok and its servers would stop as this user
/// signs out (D18). (On Windows an entry at boot is only ever an earlier copy's: said with how to take it off.)
fn start_through_entry(data: &DataFolder, start: &Path) -> bool {
    let layout = Layout::here();
    let (start, default) = entry_start(data, start);
    let program = install::setup::program_for(&layout, data.root());
    let entry = Autostart::new(&layout, &program, &start, default, &|name| std::env::var(name).ok());
    // The system's tools: a build with the stand-in only writes down what it would run when a test says so
    // (`HURAGOK_TEST_SYSTEM_TOOLS`), as the takeover's harness does
    let mut os = takeover::tools();
    let kind = entry.state(&mut os);
    if kind == Start::Off {
        return false;
    }
    // The host is starting it: the stop they made before never holds this start back (D19, stop means stop and
    // start means start)
    if data.database().exists()
        && let Ok(mut store) = service::store::Store::open(data, false)
    {
        store.set_stopped_by_host(None);
    }
    match entry.start_now(&mut os) {
        Ok(()) => true,
        Err(why) => {
            if kind == Start::Boot && !Start::Boot.offered(layout.system) {
                eprintln!(
                    "Huragok couldn't be started through its task at boot ({why}): it's started in this session instead. {}",
                    install::autostart::earlier_boot_task(&entry.names.task)
                );
            } else if kind == Start::Boot {
                eprintln!(
                    "Huragok couldn't be started through its entry at boot ({why}): it's started in this session instead, \
                     so it and its servers stop if you sign out (`huragok stop`, then `huragok` again, starts it through its entry)"
                );
            }
            false
        }
    }
}

/// This program's own file, a link followed to the program it names. On the Mac `current_exe` is the path it was
/// started by, so `huragok` typed through D27's `~/.local/bin` link is the link: a service started from it, and the
/// updater it runs, took the link for the program (the pre-release audit's should-fix 5, 4 December 2026). Linux's
/// is the program already (`/proc/self/exe`), and Windows' has no such link.
pub(crate) fn own_program() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(|program| places::plain(&program))
}

/// Starts `huragok service` for this data folder in the background: detached, no window, nothing to read or write,
/// outliving the command (on Windows outside the command's job when Windows allows it; elsewhere a process group of
/// its own).
pub fn start_service(data: &DataFolder, servers: Option<&Path>) -> std::io::Result<Child> {
    // A portable copy's data folder: its own program, wherever this runs from (the first start copies itself into the
    // portable folder and starts from there)
    let program = match install::setup::portable_program_of(data.root(), install::entry::System::this()) {
        Some(program) => program,
        None => own_program()?,
    };
    let mut command = Command::new(program);
    command.arg("service").arg("--data").arg(data.root());
    if let Some(servers) = servers {
        command.arg("--servers").arg(servers);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Windows would hand it this command's own output (a pipe, say), held open for as long as Huragok runs
    process::keep_own_handles();
    detached(&mut command)
}

#[cfg(windows)]
fn detached(command: &mut Command) -> std::io::Result<Child> {
    use std::os::windows::process::CommandExt;
    // Windows' process creation flags (winbase.h): no console of its own, its own group, outside the job.
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const ACCESS_DENIED: i32 = 5;
    let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    match command.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        Err(error) if error.raw_os_error() == Some(ACCESS_DENIED) => command.creation_flags(flags).spawn(),
        other => other,
    }
}

#[cfg(unix)]
fn detached(command: &mut Command) -> std::io::Result<Child> {
    use std::os::unix::process::CommandExt;
    // An update's or an install's program is started moments after it's written: waited out while busy (ETXTBSY)
    process::spawn_when_free(command.process_group(0))
}

#[cfg(not(any(windows, unix)))]
fn detached(command: &mut Command) -> std::io::Result<Child> {
    command.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn a_restart_now_says_each_checks_outcome_and_an_older_huragoks_early_answer_says_it_couldnt_wait() {
        // Decided 24 December 2026: a restart now's answer is its `dedicated check`'s outcome, its exit code too
        let restart = |when| Request::Server { action: Action::Restart, server: "all".into(), when, immediate: false, reason: String::new() };
        let answer = |server: &str, ok, message: &str| ipc::Answer { server: server.into(), ok, message: message.into() };
        let passed = "`dedicated check` found nothing wrong in its settings: restarting now";
        let refused = "not restarted (manual restart): `dedicated check` found a problem in its dedicated.toml or what it names: bad key. It was left running as it was";
        let waited = ipc::Reply {
            ok: false,
            answers: vec![answer("Alpha", true, passed), answer("Bravo", false, refused)],
            waited: true,
            ..ipc::Reply::default()
        };
        let (lines, code) = server_said(&restart(When::Now), &waited);
        assert_eq!(lines, [format!("Alpha: {passed}"), format!("Bravo: {refused}")]);
        assert_eq!(code, FAILED, "one refused: exit 1");
        // An older Huragok (mid-update) answers before the check, without saying it waited: said, never taken for the outcome
        let early = ipc::Reply { ok: true, answers: vec![answer("Alpha", true, "restarting now, once `dedicated check` finds nothing wrong")], ..ipc::Reply::default() };
        let (lines, code) = server_said(&restart(When::Now), &early);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].starts_with("The Huragok running is older than this command, so it answered before `dedicated check` finished."), "{lines:?}");
        assert_eq!(code, DONE, "as its answer says");
        // After the game nothing is waited for, so nothing more is said
        let (lines, _) = server_said(&restart(When::AfterGame), &early);
        assert_eq!(lines.len(), 1, "{lines:?}");
        // A refusal before any server (no such name) is said as it is
        let (lines, code) = server_said(&restart(When::Now), &ipc::Reply::no("no server called 'Nobody'"));
        assert_eq!((lines, code), (vec!["no server called 'Nobody'".to_string()], FAILED));
    }

    #[test]
    fn a_double_clicked_first_start_leaves_the_data_folder_to_the_window_so_it_asks() {
        // Found on a test PC, 2 December 2026: the folder worked out from the defaults was passed on, and the
        // window took it for the host's choice, skipped the first launch's question (D20) and used AppData
        let plain = parse(&[]).unwrap();
        let passed: Vec<String> = window_arguments(&plain).iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(passed, ["gui"], "no --data unless the host named one: {passed:?}");
        let named = parse(&words("--data C:/somewhere/Huragok --page players")).unwrap();
        let passed: Vec<String> = window_arguments(&named).iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(passed[..3], ["gui", "--data", "C:/somewhere/Huragok"]);
        assert!(passed.contains(&"players".to_string()));
    }

    /// `huragok --data X` for a data folder moved with `huragok move-data`: the window is given X as named, never where
    /// its pointer leads, so it starts Huragok, and runs its self-test, through the entry named after X, as `huragok
    /// autostart --data X` names it (K2, 23 December 2026: it was given the moved-to folder, and looked for an entry
    /// named after that one).
    #[test]
    fn the_window_is_given_a_moved_data_folder_as_named() {
        let root = std::env::temp_dir().join(format!("huragok-window-arguments-{}", std::process::id()));
        let (named, moved) = (root.join("named"), root.join("moved"));
        std::fs::create_dir_all(&named).unwrap();
        std::fs::create_dir_all(&moved).unwrap();
        std::fs::write(named.join(places::POINTER), format!("# Huragok's data moved here\n{}\n", moved.display())).unwrap();
        assert!(places::same_place(&places::resolve(&named), &moved), "the pointer leads to the moved-to folder");
        let args = parse(&["--data".to_string(), named.to_string_lossy().into_owned()]).unwrap();
        let passed = window_arguments(&args);
        assert_eq!(passed, [std::ffi::OsString::from("gui"), "--data".into(), named.clone().into_os_string()], "as named");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_help_wears_the_lore() {
        let text = help();
        assert!(text.contains(lore::BANNER[0]));
        assert!(text.contains("Feet first into hell."));
        assert!(text.contains("SUPT  Superintendent"));
        assert!(text.contains("huragok stop"));
        assert!(text.contains("huragok server restart"));
        assert!(!text.contains(process::HELPER)); // hidden
    }

    fn status_with_warnings() -> ipc::Status {
        let warned = |id: &str, kind: &str, check: bool, dismissed: bool| ipc::Warned {
            id: id.into(),
            kind: kind.into(),
            text: format!("{id} is wrong"),
            fix: if kind == "info" { String::new() } else { format!("Put {id} right.") },
            since: 0,
            dismissed,
            check,
        };
        let alpha = ipc::Row {
            name: "Alpha".into(),
            slug: "alpha".into(),
            raised: vec![
                warned("plays-reload-refused", "refused", true, false),
                warned("crash-loop", "seen", false, false),
                warned("no-console", "check", true, true),
                warned("stats-relay-off", "info", true, false),
            ],
            ..ipc::Row::default()
        };
        let bravo = ipc::Row { name: "Bravo".into(), slug: "bravo".into(), ..ipc::Row::default() };
        ipc::Status { rows: vec![alpha, bravo], servers_folder: "/servers".into(), ..ipc::Status::default() }
    }

    #[test]
    fn check_shows_each_servers_setup_with_what_to_do_and_says_when_something_is_wrong() {
        let status = status_with_warnings();
        let every: Vec<&ipc::Row> = checked_rows(&status, None).unwrap();
        let (text, wrong) = check_text(&status, &every, false);
        assert!(wrong, "a refused file is something wrong");
        assert!(text.contains("Alpha\n  ✗ Refused: plays-reload-refused is wrong\n      Put plays-reload-refused right.\n      [plays-reload-refused]"), "{text}");
        assert!(text.contains("  i Info: stats-relay-off is wrong\n      [stats-relay-off]"), "{text}");
        assert!(!text.contains("crash-loop"), "what it said while it played is the window's, not check's: {text}");
        assert!(!text.contains("no-console is wrong") && text.contains("(1 dismissed: huragok check --dismissed shows them)"), "{text}");
        assert!(text.contains("Bravo: nothing to look at"));
        let (all, _) = check_text(&status, &every, true);
        assert!(all.contains("? Check (dismissed): no-console is wrong"), "{all}");
        // One server, by its name in any case, its slug or #n; one it doesn't have is said
        assert_eq!(checked_rows(&status, Some("BRAVO")).unwrap()[0].name, "Bravo");
        assert_eq!(checked_rows(&status, Some("#1")).unwrap()[0].name, "Alpha");
        assert!(checked_rows(&status, Some("Charlie")).is_err());
        let bravo = checked_rows(&status, Some("bravo")).unwrap();
        assert_eq!(check_text(&status, &bravo, false), ("Bravo: nothing to look at\n".to_string(), false));
        // `status` points at it
        assert!(status_text(&status).contains("! #1 Alpha: 2 things to look at (huragok check \"Alpha\")"), "{}", status_text(&status));
        assert!(help().contains("huragok check [<server>]"));
        assert!(parse(&words("check Alpha --dismissed")).unwrap().dismissed);
    }

    #[test]
    fn a_moderation_commands_time_is_its_last_word_and_its_reason_an_option() {
        let args = parse(&words("ban Nate Hill 7d --reason cheating --by Alice")).unwrap();
        assert_eq!(args.words, ["ban", "Nate", "Hill", "7d"]);
        assert_eq!((args.reason.as_deref(), args.by.as_deref()), (Some("cheating"), Some("Alice")));
        assert!(is_time_word("7d") && is_time_word("perm") && is_time_word("30M"));
        assert!(!is_time_word("7") && !is_time_word("days") && !is_time_word("d"));
        let args = parse(&words("strikes Bravo --clear --rule slurs")).unwrap();
        assert!(args.clear && args.rule.as_deref() == Some("slurs"));
        assert!(help().contains("huragok ban <player>"));
    }

    #[test]
    fn options_go_anywhere_and_take_their_values_either_way() {
        let args = parse(&words("--data D server restart Alpha --after-game --reason=an_update --servers S")).unwrap();
        assert_eq!(args.data, Some(PathBuf::from("D")));
        assert_eq!(args.servers, Some(PathBuf::from("S")));
        assert!(args.after_game && !args.now);
        assert_eq!(args.reason.as_deref(), Some("an_update"));
        assert_eq!(args.words, ["server", "restart", "Alpha"]);
        assert!(parse(&words("status --frobnicate")).is_err());
        assert!(parse(&words("server stop Alpha --reason")).is_err(), "a reason needs its words");
        assert!(parse(&words("server restart Alpha --after-game --when-empty")).is_err(), "one when");
        assert!(parse(&words("server stop Alpha --now")).is_ok(), "--now is a stop's own");
    }

    #[test]
    fn help_and_version_answer_as_words_and_as_options_anywhere() {
        // The options' reader refused --help and --version as options it didn't know (exit 2) before the dispatch saw
        // them (2 December 2026)
        let version = format!("huragok {}\n", env!("CARGO_PKG_VERSION"));
        for line in ["--version", "version", "-V", "status --version", "--data D --version"] {
            let args = parse(&words(line)).unwrap_or_else(|why| panic!("{line}: {why}"));
            assert_eq!(quick(&args), Some(version.clone()), "{line}");
        }
        for line in ["--help", "help", "-h", "ban --help"] {
            let args = parse(&words(line)).unwrap_or_else(|why| panic!("{line}: {why}"));
            assert!(quick(&args).is_some_and(|text| text.contains("Commands:")), "{line}");
        }
        assert_eq!(quick(&parse(&words("status")).unwrap()), None);
        assert!(parse(&words("--versions")).is_err(), "only the options it knows");
        // `setting` says what it does now: in force at once while Huragok runs
        assert!(help().contains("while Huragok runs it's in force at once") && !help().contains("read as Huragok starts"));
    }

    /// The guide's "Every command" is `huragok help` word for word, after its banner and who's who (the audit of 7
    /// December 2026, I8: the two disagreed on a server's own keys, `server set` naming four of six).
    #[test]
    fn the_guides_every_command_is_this_help_word_for_word() {
        let guide = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide.md")).unwrap().replace("\r\n", "\n");
        let section = &guide[guide.find("## Every command").expect("its section")..];
        let block = &section[section.find("```\n").expect("its block") + 4..];
        let block = &block[..block.find("\n```").expect("its end")];
        let help = help();
        let commands = &help[help.find("Commands:").expect("the commands")..];
        assert_eq!(block.trim_end(), commands.trim_end());
        for key in service::settings::SERVER_SHOWN.iter().map(|shown| shown.key) {
            assert!(commands.lines().any(|line| line.contains("huragok server set") && line.contains(key)), "server set names {key}");
        }
    }

    #[test]
    fn licences_prints_every_text_or_one_crates_and_names_the_close_ones() {
        let all = licences_text(&[]).unwrap();
        assert!(all.starts_with("Huragok's program is compiled from ") && all.contains("\nText 1 of "), "{}", &all[..400]);
        assert!(all.contains("Apache License") && all.contains("Permission is hereby granted"));
        let serde = licences_text(&words("serde")).unwrap();
        assert!(serde.starts_with("serde 1.") && serde.contains("---- its LICENSE-MIT (text "), "{serde}");
        // A crate that ships none has the standard texts, with who wrote it
        let egui = licences_text(&words("egui")).unwrap();
        assert!(egui.contains("It ships no licence file for") && egui.contains("the standard MIT text"), "{egui}");
        let (code, why) = licences_text(&words("serde-jsonn")).unwrap_err();
        assert_eq!(code, USAGE);
        assert!(why.contains("isn't built from a crate called 'serde-jsonn'"), "{why}");
        assert_eq!(licences_text(&words("serde_json tokio")).unwrap_err().0, USAGE);
        assert!(help().contains("huragok licences [<crate>]"));
    }

    #[test]
    fn the_window_opens_on_the_page_named() {
        let args = parse(&words("gui --page Players")).unwrap();
        assert_eq!(page_of(&args), Ok(lore::Page::Players));
        assert_eq!(page_of(&parse(&words("gui")).unwrap()), Ok(lore::Page::Servers));
        assert!(page_of(&parse(&words("gui --page frobs")).unwrap()).is_err());
        for page in lore::Page::ALL {
            assert_eq!(gui::page_named(gui::page_word(page)), Some(page));
        }
        assert!(help().contains("huragok gui"));
    }
}
