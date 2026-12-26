//! Ports from the system's socket table, never a blocking connect. No test here goes near 49170-49199, the live
//! servers' ports.

use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::time::{Duration, Instant};

use process::{PortWatch, SocketTable, tcp_taken_on, udp_taken_on};

use crate::harness::wait_for;

const LIVE: std::ops::RangeInclusive<u16> = 49170..=49199;

/// A TCP listener on a port the system picks, never one of the live servers', and one whose number nothing has bound
/// for UDP either (a busy machine's other programs can hold the same number on the other protocol, which would read
/// as the test's own).
fn listener() -> TcpListener {
    loop {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        if !LIVE.contains(&port) && !udp_taken_on(Ipv4Addr::LOCALHOST, port) {
            return listener;
        }
    }
}

/// Waits until the system has let go of these ports. On Linux a socket closed here can live on for a moment: a
/// process another test is starting has a copy of every descriptor from its fork until its exec, close-on-exec ones
/// too. So "closed" is a condition to wait on, never an instant.
fn released(tcp: &[u16], udp: &[u16]) {
    wait_for("the system to let go of the ports", || match SocketTable::read() {
        Ok(table) => !tcp.iter().any(|&port| table.listens(port)) && !udp.iter().any(|&port| table.binds(port)),
        Err(_) => !tcp.iter().any(|&port| tcp_taken_on(Ipv4Addr::LOCALHOST, port)) && !udp.iter().any(|&port| udp_taken_on(Ipv4Addr::LOCALHOST, port)),
    });
}

/// A bound UDP socket on a port the system picks, never one of the live servers', and one nothing listens on for TCP.
fn bound() -> UdpSocket {
    loop {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        if !LIVE.contains(&port) && !tcp_taken_on(Ipv4Addr::LOCALHOST, port) {
            return socket;
        }
    }
}

#[test]
fn the_socket_table_shows_a_listening_tcp_port_and_a_bound_udp_port_until_they_close() {
    let Ok(_) = SocketTable::read() else {
        if cfg!(any(windows, target_os = "linux")) {
            panic!("Windows and Linux read their tables");
        }
        return; // macOS: ports are tried with a bind instead (below)
    };
    let tcp = listener();
    let udp = bound();
    let (tcp_port, udp_port) = (tcp.local_addr().unwrap().port(), udp.local_addr().unwrap().port());
    let table = SocketTable::read().unwrap();
    assert!(table.listens(tcp_port) && table.binds(udp_port));
    drop((tcp, udp));
    released(&[tcp_port], &[udp_port]); // the table reads them gone
}

#[test]
fn where_the_table_cant_be_read_a_bind_answers_at_once() {
    let tcp = listener();
    let udp = bound();
    let (tcp_port, udp_port) = (tcp.local_addr().unwrap().port(), udp.local_addr().unwrap().port());
    let asked = Instant::now();
    assert!(tcp_taken_on(Ipv4Addr::LOCALHOST, tcp_port) && udp_taken_on(Ipv4Addr::LOCALHOST, udp_port));
    assert!(asked.elapsed() < Duration::from_secs(1), "a bind answers at once: {:?}", asked.elapsed());
    drop((tcp, udp));
    wait_for("the ports to bind again", || !tcp_taken_on(Ipv4Addr::LOCALHOST, tcp_port) && !udp_taken_on(Ipv4Addr::LOCALHOST, udp_port));
}

#[test]
fn the_port_watch_reads_the_table_at_most_once_a_second_for_every_server() {
    let tcp = listener();
    let udp = bound();
    let (tcp_port, udp_port) = (tcp.local_addr().unwrap().port(), udp.local_addr().unwrap().port());
    let mut watch = PortWatch::new();
    let start = Instant::now();
    let ports = watch.ports(Some(tcp_port), Some(udp_port), start);
    assert!(ports.rcon && ports.game);
    let swapped = watch.ports(Some(udp_port), Some(tcp_port), start);
    // The table is the whole computer's: with other suites running beside this one, another program may hold the
    // other protocol under the same number (it failed so, now and then, under load). Only when nobody does is the
    // swapped look's answer this test's to judge
    let others = SocketTable::read().map(|table| table.listens(udp_port) || table.binds(tcp_port)).unwrap_or(true);
    if watch.reads_the_table() && !others {
        assert!(!swapped.rcon && !swapped.game, "a UDP port isn't a console's, nor a TCP one a game's");
    }
    drop((tcp, udp));
    released(&[tcp_port], &[udp_port]);
    let cached = watch.ports(Some(tcp_port), Some(udp_port), start + Duration::from_millis(500));
    assert!(cached.rcon && cached.game, "within a second: the same look");
    let fresh = watch.ports(Some(tcp_port), Some(udp_port), start + PortWatch::LOOK_EVERY);
    assert!(!fresh.rcon && !fresh.game);
    assert_eq!(watch.ports(None, None, start + PortWatch::LOOK_EVERY), superintendent::Ports::default());
}

#[test]
fn checking_stopped_servers_ports_never_waits_on_a_connect() {
    // A connect to a closed port takes Windows two seconds to refuse: three stopped servers once stalled everything.
    let closed: Vec<u16> = (0..3).map(|_| listener().local_addr().unwrap().port()).collect(); // each closed again
    released(&closed, &closed);
    let mut watch = PortWatch::new();
    let start = Instant::now();
    for (step, port) in closed.iter().enumerate() {
        let ports = watch.ports(Some(*port), Some(*port), start + PortWatch::LOOK_EVERY * u32::try_from(step).unwrap());
        assert!(!ports.rcon && !ports.game);
    }
    assert!(start.elapsed() < Duration::from_secs(2), "took {:?}", start.elapsed());
}

/// A game's port held on IPv6 (Project Reclaimer binds `::` unless told otherwise, IPv4 and IPv6 at once) is taken on a
/// Mac, where no table can be read: the bind is tried on IPv6's loopback too, and only "in use" counts (a computer
/// without IPv6 refuses it for another reason). The holder here is on `::1`, never on every address.
#[test]
fn a_game_port_held_on_ipv6_is_taken_where_the_table_cant_be_read() {
    let Ok(holder) = UdpSocket::bind((std::net::Ipv6Addr::LOCALHOST, 0)) else {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "skipped: no IPv6 loopback here");
        return;
    };
    let port = holder.local_addr().unwrap().port();
    if LIVE.contains(&port) {
        return;
    }
    assert!(process::udp_taken_on_v6_loopback(port), "held on ::1");
    if cfg!(target_os = "macos") {
        assert!(process::udp_taken(port), "a Mac reads no table: the bind says");
    }
    drop(holder);
    wait_for("the port to bind again on ::1", || !process::udp_taken_on_v6_loopback(port));
}

#[cfg(unix)]
#[test]
fn a_console_on_the_loopback_alone_is_taken_and_a_port_its_closed_connections_wait_on_is_free() {
    // macOS reads no table: BSD let the bind on every address share a port with a console listening on 127.0.0.1, as
    // the servers' template has it, so every running server's console port looked free; and that bind listened on
    // every address, which a Mac's firewall asks about (audit 2026-12-07, E8 and H7). Linux and macOS now bind without
    // listening, on every address and on the loopback.
    let console = listener();
    let port = console.local_addr().unwrap().port();
    assert!(process::tcp_taken(port), "a console on 127.0.0.1 alone holds its port");
    // A connection the console closed first waits out its close on the console's own address and port: free all the
    // same, as the server binds it again
    let client = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    let (accepted, _) = console.accept().unwrap();
    drop(accepted);
    drop(client);
    drop(console);
    released(&[port], &[]);
    assert!(!process::tcp_taken(port), "closed: free, its closed connection or not");
}
