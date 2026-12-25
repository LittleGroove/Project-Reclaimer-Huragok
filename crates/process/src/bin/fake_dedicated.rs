//! The stand-in server for this crate's tests: all of it is `process::stand_in` (shared with the other crates whose
//! tests run servers). Never shipped: it's built only with the `stand-in` feature.

fn main() -> std::process::ExitCode {
    process::stand_in::main()
}
