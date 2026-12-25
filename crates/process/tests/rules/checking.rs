//! `dedicated check` before a restart (D41, P1): run on the folder's own file, in its folder, never as a server, for
//! the restarting server alone; its own ports, which it holds while it runs, don't count (0.10.15's check names them in
//! use: the hands-on takeover test, 24 December 2026).

use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::time::Duration;

use process::{CheckOf, Held};

use crate::harness::*;

#[test]
fn the_check_is_dedicated_check_on_its_own_file_never_a_run_and_never_a_server_flag() {
    let words: Vec<String> = process::check_command_line(&fake(), "dedicated.toml").iter().map(|w| w.to_string_lossy().into_owned()).collect();
    assert_eq!(&words[words.len() - 4..], ["dedicated", "check", "--config", "dedicated.toml"]);
    assert!(!words.iter().any(|w| w == "run" || w == "--server"), "{words:?}");
}

fn alpha(holds: Option<u16>) -> CheckOf {
    CheckOf { server: "Alpha".into(), holds: holds.map(|port| Held { game: port, rcon: port }) }
}

#[test]
fn a_file_it_can_start_with_passes_and_one_it_cant_says_what_it_found() {
    let folder = Folder::new("check");
    let of = alpha(Some(folder.port()));
    let passed = process::check(&fake(), folder.path(), "dedicated.toml", &of, Duration::from_secs(30));
    assert_eq!(passed.result, Ok(String::new()));
    std::fs::write(folder.path().join("fake_check_fails"), "Error: dedicated.toml: unknown field `restore_stat`, expected one of `name`, `port`").unwrap();
    let failed = process::check(&fake(), folder.path(), "dedicated.toml", &of, Duration::from_secs(30)).result.unwrap_err();
    assert!(failed.contains("unknown field `restore_stat`"), "{failed}");
    let missing = process::check(&folder.path().join("no-such-program.exe"), folder.path(), "dedicated.toml", &of, Duration::from_secs(5));
    assert!(missing.result.as_ref().is_err_and(|why| why.contains("couldn't be run")), "{missing:?}");
}

#[test]
fn a_running_servers_own_ports_named_in_use_dont_count_and_anything_else_still_does() {
    let folder = Folder::new("check-held");
    let port = folder.port();
    std::fs::write(
        folder.path().join("dedicated.toml"),
        format!("[rcon]\npassword = \"check-password-1\"\naddress = \"127.0.0.1\"\n\n[[server]]\nname = \"Alpha\"\nport = {port}\n"),
    )
    .unwrap();
    // Its ports, held as the running server holds them (on 127.0.0.1)
    let (_udp, _tcp) = (UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).unwrap(), TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());
    let check = |of: &CheckOf| process::check(&fake(), folder.path(), "dedicated.toml", of, Duration::from_secs(30));
    let read = check(&alpha(Some(port)));
    assert_eq!(read.result, Ok(format!("the ports it named in use (UDP {port}, RCON's TCP {port}) are this server's own, held while it runs")));
    assert!(read.unexpected.is_empty(), "{read:?}");
    // Its ports not known as its own: refused, as every restart of a running 0.10.15 server was
    let refused = check(&alpha(None)).result.unwrap_err();
    assert_eq!(refused, format!("Not ready: Alpha: UDP {port} is in use; Alpha: RCON's TCP {port} is in use"));
    // Another problem beside them: refused, said without its own ports
    std::fs::write(folder.path().join("fake_check_not_ready"), "Alpha: cannot read playlists/zq.playlist.json: No such file or directory (os error 2)\n").unwrap();
    let refused = check(&alpha(Some(port))).result.unwrap_err();
    assert_eq!(refused, "Not ready: Alpha: cannot read playlists/zq.playlist.json: No such file or directory (os error 2)");
}

#[test]
fn the_check_is_for_its_server_alone_and_a_running_stand_in_holds_its_game_port() {
    let folder = Folder::new("check-alone");
    let (alpha_port, bravo_port) = (folder.port(), free_port());
    std::fs::write(
        folder.path().join("dedicated.toml"),
        format!("[[server]]\nname = \"Alpha\"\nport = {alpha_port}\n\n[[server]]\nname = \"Bravo\"\nport = {bravo_port}\n"),
    )
    .unwrap();
    // Bravo running beside it: not Alpha's check's business, as with RECLAIMER_DEDICATED_ONLY (0.10.15: "Disabled")
    let bravo = UdpSocket::bind((Ipv4Addr::LOCALHOST, bravo_port)).unwrap();
    let check = || process::check(&fake(), folder.path(), "dedicated.toml", &alpha(Some(alpha_port)), Duration::from_secs(30));
    assert_eq!(check().result, Ok(String::new()));
    drop(bravo);
    // Alpha running: the stand-in holds its game port, so its check names it, and it doesn't count
    let backend = backend();
    let (mut server, _ends) = started(&backend, &folder);
    wait_for("its game port held", || process::udp_taken_on(Ipv4Addr::LOCALHOST, alpha_port));
    assert_eq!(check().result, Ok(format!("the ports it named in use (UDP {alpha_port}) are this server's own, held while it runs")));
    backend.end(&mut server, PATIENCE).unwrap();
    wait_for("its game port let go", || !process::udp_taken_on(Ipv4Addr::LOCALHOST, alpha_port));
}
