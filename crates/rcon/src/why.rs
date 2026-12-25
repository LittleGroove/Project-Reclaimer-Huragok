//! Why a server's console can't be reached, or a command came to nothing, by kind (P6; behaviour from ONI RCON's spec,
//! `design/oni-rcon/02`, "Failure explanations"): each kind has a few words for a server's row and a sentence saying
//! what it means and what to do, in Huragok's own words. The kind is told from the error itself (its I/O error kind,
//! its system's own error number, the WebSocket library's error), never from matching an explanation's words; only a
//! name lookup, which no error kind marks on every system, is told by its words as a last resort.

use std::fmt;
use std::io;

use tokio_tungstenite::tungstenite;
use tungstenite::error::ProtocolError;

/// Why the console can't be used, or what became of a command, by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    /// Its dedicated.toml has no `[rcon] password`: its console is off.
    NoPassword,
    /// Nothing listens on the console's port (refused).
    PortClosed,
    /// The console's address is a name this computer can't look up.
    NameLookup,
    /// No route to the console's address.
    Unreachable,
    /// Something took the connection and never answered, or nothing answered at all, in time.
    Silent,
    /// Something answered on the port, but not as Project Reclaimer's console does.
    WrongService,
    /// The address and port don't make a usable address.
    BadAddress,
    /// A connection that was up was cut, or the server closed it.
    LinkDropped,
    /// Signed in, then the console answered nothing (not even a ping) for 40 s.
    StoppedAnswering,
    /// The console refused the password.
    PasswordRefused,
    /// Too many wrong passwords from this computer: every tool here is locked out for a while.
    LockedOut,
    /// Every spot on the console is taken.
    Full,
    /// Not connected now: a command wasn't sent.
    NotConnected,
    /// A command was sent and no reply came: it may have run.
    NoReply,
    /// A command too long for one console message: not sent.
    TooLong,
    /// None of these: the error's own words say what.
    Other,
}

impl Why {
    /// Every kind.
    pub const ALL: [Why; 16] = [
        Why::NoPassword,
        Why::PortClosed,
        Why::NameLookup,
        Why::Unreachable,
        Why::Silent,
        Why::WrongService,
        Why::BadAddress,
        Why::LinkDropped,
        Why::StoppedAnswering,
        Why::PasswordRefused,
        Why::LockedOut,
        Why::Full,
        Why::NotConnected,
        Why::NoReply,
        Why::TooLong,
        Why::Other,
    ];

    /// A few words, for a server's row: `not connected: nothing answers on its port`.
    pub const fn short(self) -> &'static str {
        match self {
            Why::NoPassword => "no console password",
            Why::PortClosed => "nothing answers on its port",
            Why::NameLookup => "its address can't be looked up",
            Why::Unreachable => "no route to its address",
            Why::Silent => "no answer from its port",
            Why::WrongService => "something else answers on its port",
            Why::BadAddress => "its address isn't usable",
            Why::LinkDropped => "the connection was cut",
            Why::StoppedAnswering => "its console stopped answering",
            Why::PasswordRefused => "its password was refused",
            Why::LockedOut => "this computer is locked out",
            Why::Full => "every spot on its console is taken",
            Why::NotConnected => "not connected",
            Why::NoReply => "no reply, so it may have run",
            Why::TooLong => "too long for one console message",
            Why::Other => "the connection failed",
        }
    }

    /// What it means, and what to do about it.
    pub const fn advice(self) -> &'static str {
        match self {
            Why::NoPassword => {
                "Its dedicated.toml has no [rcon] password, so its console is off: set one (8 characters or more) and \
                 restart the server."
            }
            Why::PortClosed => {
                "Nothing listens on the console's port: the server is stopped or still starting, or its console is off. \
                 The console shares the game's port unless the server's [[server]] block sets rcon_port."
            }
            Why::NameLookup => {
                "The console's address ([rcon] address in its dedicated.toml) is a name this computer can't look up: \
                 check it for a typo."
            }
            Why::Unreachable => {
                "This computer has no route to the console's address: a network or VPN problem, or an address that \
                 isn't one of this computer's."
            }
            Why::Silent => {
                "Nothing answered in time: something took the connection and said nothing, or a firewall dropped it. \
                 Check the console's address and port."
            }
            Why::WrongService => {
                "A program answered on the console's port, but not as Project Reclaimer's console does: another \
                 program holds the port, or the console is set to another one."
            }
            Why::BadAddress => {
                "The console's address and port don't make a usable address: check [rcon] address and the server's \
                 port in its dedicated.toml."
            }
            Why::LinkDropped => {
                "The connection to its console ended: the server stopped, restarted or crashed, or the network cut it. \
                 Huragok signs in again by itself."
            }
            Why::StoppedAnswering => {
                "Its console answered nothing for 40 seconds, not even a ping, so Huragok let the connection go: the \
                 server may be frozen. Huragok signs in again by itself."
            }
            Why::PasswordRefused => {
                "The console refused the password in its dedicated.toml. Huragok tries it again only when that can't \
                 lock this computer out: five wrong passwords from one address lock every tool on it out."
            }
            Why::LockedOut => {
                "Too many wrong passwords came from this computer, so the console refuses every tool here, right \
                 password or not, until the lockout ends (about 10 minutes)."
            }
            Why::Full => {
                "Its console takes 4 tools at once and has 4: close one. The spot kept for the server's own machine, \
                 which Huragok uses when it can, is never taken by them."
            }
            Why::NotConnected => "Its console isn't connected now, so nothing was sent.",
            Why::NoReply => {
                "It was sent, and no reply came in time: it may have run, so it isn't sent again. A reply that comes \
                 late is still logged."
            }
            Why::TooLong => "It's longer than one console message takes (16 KiB), so it wasn't sent.",
            Why::Other => "The connection failed in a way Huragok doesn't know by kind: its own words say what.",
        }
    }

    /// What a server stopping, starting or restarting looks like: said calmly.
    pub const fn routine(self) -> bool {
        matches!(self, Why::PortClosed | Why::LinkDropped)
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.short())
    }
}

/// The kind of an I/O error: its kind where the standard library names one (which covers Linux's and macOS's socket
/// errors), else Windows' own error number for the socket errors it may leave unnamed, else, for a name lookup alone,
/// its words.
pub fn of_io(error: &io::Error) -> Why {
    use io::ErrorKind as K;
    match error.kind() {
        K::ConnectionRefused => return Why::PortClosed,
        K::TimedOut => return Why::Silent,
        K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof | K::NotConnected => return Why::LinkDropped,
        K::NetworkUnreachable | K::HostUnreachable | K::NetworkDown => return Why::Unreachable,
        K::AddrNotAvailable | K::InvalidInput => return Why::BadAddress,
        _ => {}
    }
    // Windows' socket errors (WSA…, above 10000, which no Unix error number reaches) and two of its own
    let code = error.raw_os_error().unwrap_or(0);
    match code {
        // WSAECONNREFUSED; ERROR_CONNECTION_REFUSED
        10061 => return Why::PortClosed,
        1225 if cfg!(windows) => return Why::PortClosed,
        // WSAHOST_NOT_FOUND, WSATRY_AGAIN, WSANO_DATA
        11001 | 11002 | 11004 => return Why::NameLookup,
        // WSAETIMEDOUT; ERROR_SEM_TIMEOUT ("the semaphore timeout period has expired")
        10060 => return Why::Silent,
        121 if cfg!(windows) => return Why::Silent,
        // WSAENETUNREACH, WSAEHOSTUNREACH, WSAENETDOWN
        10051 | 10065 | 10050 => return Why::Unreachable,
        // WSAECONNRESET, WSAECONNABORTED
        10054 | 10053 => return Why::LinkDropped,
        _ => {}
    }
    let words = error.to_string().to_lowercase();
    let lookup = ["lookup address", "no such host", "name or service not known", "nodename nor servname", "no address associated"];
    if lookup.iter().any(|said| words.contains(said)) { Why::NameLookup } else { Why::Other }
}

/// The kind of an error from the WebSocket library, opening a connection or using one.
pub fn of_websocket(error: &tungstenite::Error) -> Why {
    use tungstenite::Error as E;
    match error {
        E::Io(error) => of_io(error),
        E::ConnectionClosed | E::AlreadyClosed => Why::LinkDropped,
        // The other end went without saying so: a cut, not another program
        E::Protocol(ProtocolError::ResetWithoutClosingHandshake | ProtocolError::SendAfterClosing | ProtocolError::ReceivedAfterClosing) => {
            Why::LinkDropped
        }
        // It answered, but not as a WebSocket console does (an HTTP page, the handshake refused or garbled)
        E::Http(_) | E::HttpFormat(_) | E::Protocol(_) => Why::WrongService,
        E::Url(_) => Why::BadAddress,
        _ => Why::Other,
    }
}
