// Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
//! The one Huragok program (04): the background service, the window and the commands that talk to it (all of it in
//! the library, `huragok::main`, so its tests can reach it).

fn main() -> std::process::ExitCode {
    huragok::main(std::env::args_os().skip(1).collect())
}
