//! What's listening on this PC, from the system's own table of sockets: never a blocking connect. Asked by
//! connecting, each stopped server held the loop for the two seconds Windows takes to refuse a connect to a closed
//! port, and three stopped servers stalled everything (the Python version's `ports.py`). The table answers for every
//! server at once in about a millisecond.
//!
//! - **Windows:** its TCP and UDP tables (`GetExtendedTcpTable`, `GetExtendedUdpTable`).
//! - **Linux:** `/proc/net/tcp`, `tcp6`, `udp` and `udp6`.
//! - **macOS**, and wherever the table can't be read: the port is tried with a bind, which answers at once. macOS shows
//!   other users' sockets only to root. On Linux and macOS a TCP port is bound without listening, on every address and
//!   on the loopback, and a UDP port on macOS on the loopback alone: nothing listens on every address (a Mac's firewall
//!   asks about a program that does), and BSD lets a bind on every address share a port with a console on 127.0.0.1
//!   (audit 2026-12-07, E8 and H7).

use std::collections::{HashMap, HashSet};
use std::io;
#[cfg(not(unix))]
use std::net::TcpListener;
use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
use std::time::{Duration, Instant};

use superintendent::Ports;

/// The ports something on this PC listens on (TCP) or has bound (UDP), whatever address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SocketTable {
    tcp: HashSet<u16>,
    udp: HashSet<u16>,
}

impl SocketTable {
    /// Reads the system's table. An error where it can't be read (macOS, a `/proc` that isn't there).
    pub fn read() -> io::Result<SocketTable> {
        read_table()
    }

    /// Something listens on this TCP port (a server's console).
    pub fn listens(&self, port: u16) -> bool {
        self.tcp.contains(&port)
    }

    /// Something has bound this UDP port (a server's game).
    pub fn binds(&self, port: u16) -> bool {
        self.udp.contains(&port)
    }
}

#[cfg(windows)]
fn read_table() -> io::Result<SocketTable> {
    use netstat2::{AddressFamilyFlags, ProtocolFlags, ProtocolSocketInfo, TcpState, get_sockets_info};
    let sockets = get_sockets_info(AddressFamilyFlags::IPV4 | AddressFamilyFlags::IPV6, ProtocolFlags::TCP | ProtocolFlags::UDP)
        .map_err(io::Error::other)?;
    let mut table = SocketTable::default();
    for socket in sockets {
        match socket.protocol_socket_info {
            ProtocolSocketInfo::Tcp(tcp) if tcp.state == TcpState::Listen => {
                table.tcp.insert(tcp.local_port);
            }
            ProtocolSocketInfo::Tcp(_) => {}
            ProtocolSocketInfo::Udp(udp) => {
                table.udp.insert(udp.local_port);
            }
        }
    }
    Ok(table)
}

#[cfg(target_os = "linux")]
fn read_table() -> io::Result<SocketTable> {
    let mut table = SocketTable::default();
    for (file, tcp) in [("tcp", true), ("tcp6", true), ("udp", false), ("udp6", false)] {
        match std::fs::read_to_string(format!("/proc/net/{file}")) {
            Ok(text) => (if tcp { &mut table.tcp } else { &mut table.udp }).extend(proc_net_ports(&text, tcp)),
            Err(error) if file.ends_with('6') && error.kind() == io::ErrorKind::NotFound => {} // no IPv6 here
            Err(error) => return Err(error),
        }
    }
    Ok(table)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn read_table() -> io::Result<SocketTable> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "this system shows other users' sockets only to root"))
}

/// The ports in one of Linux's `/proc/net` tables: TCP's listening ones (state `0A`), or every UDP one.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn proc_net_ports(text: &str, tcp: bool) -> Vec<u16> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let local = fields.nth(1)?;
            let state = fields.nth(1)?;
            if tcp && state != "0A" {
                return None;
            }
            u16::from_str_radix(local.rsplit_once(':')?.1, 16).ok()
        })
        .collect()
}

/// Something has this TCP port: binding it fails. Answers at once (a connect to a closed port takes Windows two
/// seconds to refuse). For where the table can't be read. On Linux and macOS, on every address and on the loopback:
/// BSD's rules let a bind on every address share a port with a console listening on 127.0.0.1 alone, as the servers'
/// own template has it, so on a Mac every running server's console port looked free (audit 2026-12-07, E8).
pub fn tcp_taken(port: u16) -> bool {
    #[cfg(unix)]
    {
        tcp_taken_on(Ipv4Addr::UNSPECIFIED, port) || tcp_taken_on(Ipv4Addr::LOCALHOST, port)
    }
    #[cfg(not(unix))]
    {
        tcp_taken_on(Ipv4Addr::UNSPECIFIED, port)
    }
}

/// Something has this UDP port: binding it fails. Answers at once. For where the table can't be read. On macOS the bind
/// is on the loopback, which a game's socket on every address (or on the loopback) refuses as well, so nothing binds
/// every address there: a Mac's firewall asks about a program that does (audit 2026-12-07, H7). There it's tried on
/// IPv6's loopback too ([`udp_taken_on_v6_loopback`]): a socket on every IPv6 address (`::`, the program's own default
/// `bind_address`, IPv4 and IPv6 at once), or on IPv6's alone, refuses that whatever the system does with IPv4.
pub fn udp_taken(port: u16) -> bool {
    if cfg!(target_os = "macos") {
        return udp_taken_on(Ipv4Addr::LOCALHOST, port) || udp_taken_on_v6_loopback(port);
    }
    udp_taken_on(Ipv4Addr::UNSPECIFIED, port)
}

/// Something has this UDP port on IPv6's loopback (`::1`) or on every IPv6 address: binding `::1` is refused as in use.
/// Only that counts: a computer without IPv6 refuses it for another reason, which says nothing of the port.
pub fn udp_taken_on_v6_loopback(port: u16) -> bool {
    matches!(UdpSocket::bind((Ipv6Addr::LOCALHOST, port)), Err(error) if error.kind() == io::ErrorKind::AddrInUse)
}

/// [`tcp_taken`] on one address. Tests ask on 127.0.0.1: a program listening on every address makes Windows' firewall
/// ask the person at the screen to allow it, and every build of a test is a new program to it. On Linux and macOS
/// the port is bound and never listened on (H7), as a server would bind it (`SO_REUSEADDR`: a port whose closed
/// connections are still waiting out their close is free); elsewhere a listener is made and dropped at once.
pub fn tcp_taken_on(address: Ipv4Addr, port: u16) -> bool {
    #[cfg(unix)]
    {
        use rustix::net::{AddressFamily, SocketType, bind, socket, sockopt};
        let Ok(socket) = socket(AddressFamily::INET, SocketType::STREAM, None) else { return false };
        let _ = rustix::io::fcntl_setfd(&socket, rustix::io::FdFlags::CLOEXEC);
        if sockopt::set_socket_reuseaddr(&socket, true).is_err() {
            return false;
        }
        bind(&socket, &std::net::SocketAddrV4::new(address, port)).is_err()
    }
    #[cfg(not(unix))]
    {
        TcpListener::bind((address, port)).is_err()
    }
}

/// [`udp_taken`] on one address (see [`tcp_taken_on`]).
pub fn udp_taken_on(address: Ipv4Addr, port: u16) -> bool {
    UdpSocket::bind((address, port)).is_err()
}

/// Whether servers' ports are taken, for the managers' every tick, never holding anything up: the table read at most
/// once every [`PortWatch::LOOK_EVERY`] for every server at once; where it can't be read, each port tried with a bind, at most
/// as often.
#[derive(Debug, Default)]
pub struct PortWatch {
    table: Option<SocketTable>,
    looked: Option<Instant>,
    tried: HashMap<(bool, u16), (Instant, bool)>,
}

impl PortWatch {
    /// How often the table is read: once for every server.
    pub const LOOK_EVERY: Duration = Duration::from_secs(1);

    /// A watch that hasn't looked yet.
    pub fn new() -> PortWatch {
        PortWatch::default()
    }

    /// What's listening on a server's console port (TCP) and has bound its game port (UDP). A port that isn't known
    /// (`None`) is never taken.
    pub fn ports(&mut self, rcon: Option<u16>, game: Option<u16>, now: Instant) -> Ports {
        if self.looked.is_none_or(|looked| now.duration_since(looked) >= PortWatch::LOOK_EVERY) {
            self.looked = Some(now);
            self.table = SocketTable::read().ok();
            self.tried.retain(|_, (when, _)| now.duration_since(*when) < PortWatch::LOOK_EVERY);
        }
        Ports {
            rcon: rcon.is_some_and(|port| self.taken(true, port, now)),
            game: game.is_some_and(|port| self.taken(false, port, now)),
        }
    }

    /// The table could be read at the last look (else ports are tried with a bind).
    pub fn reads_the_table(&self) -> bool {
        self.table.is_some()
    }

    fn taken(&mut self, tcp: bool, port: u16, now: Instant) -> bool {
        if let Some(table) = &self.table {
            return if tcp { table.listens(port) } else { table.binds(port) };
        }
        let (_, taken) = *self
            .tried
            .entry((tcp, port))
            .or_insert_with(|| (now, if tcp { tcp_taken(port) } else { udp_taken(port) }));
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linuxs_tables_give_listening_tcp_ports_and_every_bound_udp_port() {
        let tcp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
                   \x20  0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 1 1\n\
                   \x20  1: 0100007F:B5C4 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 2 1\n";
        assert_eq!(proc_net_ports(tcp, true), [8080]); // the connection's own port isn't listening
        let tcp6 = "  sl  local_address                         remote_address                        st\n\
                    \x20  0: 00000000000000000000000000000000:BFE0 00000000000000000000000000000000:0000 0A 0 0 0\n";
        assert_eq!(proc_net_ports(tcp6, true), [49120]);
        let udp = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode ref pointer drops\n\
                   \x20 12: 00000000:B5F8 00000000:0000 07 00000000:00000000 00:00000000 00000000  1000        0 3 2 0 0\n\
                   \x20 13: 0100007F:0035 0A000001:0035 01 00000000:00000000 00:00000000 00000000     0        0 4 2 0 0\n";
        assert_eq!(proc_net_ports(udp, false), [46584, 53]);
        assert!(proc_net_ports("header only\n", true).is_empty());
        assert!(proc_net_ports("header\n   0: garbage\n", false).is_empty());
    }
}
