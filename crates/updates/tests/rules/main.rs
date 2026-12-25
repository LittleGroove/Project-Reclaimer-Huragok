//! The updater against a fake GitHub (`updates::fake`), over the network as it really asks: stable against beta, a
//! wrong checksum, a file too big or cut short, a release with no file for this computer. Ported from the Python
//! version's `updates/test_updates.py` where it still applies (PORTED.md).

mod github;
