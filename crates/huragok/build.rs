//! What goes inside `huragok.exe` on Windows, into the `huragok` program alone:
//!
//! - **`huragok.manifest`**, by the MSVC linker's own `/MANIFEST:EMBED` (no resource compiler needed): from Windows 11
//!   24H2, a double-clicked Huragok or one started by Task Scheduler opens no console window, while one typed in a
//!   terminal prints there as before.
//! - **Its version resource**, by `winresource` (through the Windows SDK's `rc.exe`): Explorer's Properties and Task
//!   Manager say "Huragok" and its version. The product version is the whole version (`0.8.0-beta.1`); the file
//!   version's four numbers are `0.8.0.0` (a pre-release has no number of its own there). `cargo xtask package`
//!   refuses an exe without it (docs/releasing.md).
//! - **Its icon**, `huragok.ico` beside this file, in the same resource: Explorer, the Start menu shortcut and the
//!   taskbar show the mark. 16, 24, 32, 48 and 64 px, and 256 px as a PNG; drawn by `cargo xtask icon`
//!   (`crates/xtask/src/icon.rs`) and committed, never edited by hand. The window's own icon is eframe's, apart.
//! - **Its Company and Copyright** (approved 4 December 2026, set at the licence switch: docs/releasing.md). The
//!   company is `LittleGroove`, who publishes the official builds (Task Manager's Startup apps shows it as the
//!   publisher); a modified build names its own (NOTICE, 7(c)). The copyright is NOTICE's, with the licence said
//!   beside it from the workspace's `license` field, so it can't fall behind: `© 2026 the Huragok contributors.
//!   AGPL-3.0-or-later, with the terms in NOTICE.` (Explorer's Copyright). winresource writes its resource script as
//!   UTF-8, so the `©` is kept.

fn main() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = folder.join("huragok.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rerun-if-changed={}", folder.join("huragok.ico").display());
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if windows && msvc {
        println!("cargo:rustc-link-arg-bin=huragok=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=huragok=/MANIFESTINPUT:{}", manifest.display());
    }
    if windows {
        version_resource();
    }
}

/// Explorer's details for `huragok.exe`: its name, its version (winresource takes it from the package), what it is,
/// who publishes it and its copyright with its licence; and its icon (the path is this crate's own folder's: rc.exe is
/// told to look there).
fn version_resource() {
    let copyright = format!("© 2026 the Huragok contributors. {}, with the terms in NOTICE.", env!("CARGO_PKG_LICENSE"));
    let mut resource = winresource::WindowsResource::new();
    resource
        .set("ProductName", "Huragok")
        .set("FileDescription", "Huragok")
        .set("InternalName", "huragok")
        .set("OriginalFilename", "huragok.exe")
        .set("CompanyName", "LittleGroove")
        .set("LegalCopyright", &copyright)
        .set_icon("huragok.ico");
    if let Err(error) = resource.compile_for("huragok") {
        panic!("couldn't put the version resource and icon in huragok.exe ({error}): they're made by the Windows SDK's rc.exe");
    }
}
