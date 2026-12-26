# Releasing Huragok

How a Rust Huragok release is made, checked and published. The decisions behind it are in the design notes, which
stay in the local repository: D25 (one file per system), D3 (no code signing), D19 (the Mac's app), Q10 (the three
systems), and the release split of 24 December 2026 (`design/release-paths.md`; the steps for GitHub,
`design/github-split.md`).

> **Nothing is on GitHub yet.** No Rust code, tag or release is pushed until that's decided, each step with a yes at
> the time. The workflows are written and checked locally only (`tools/release-split/check_workflows.py` runs their
> steps against a fake `gh`). Read [Before the first release](#before-the-first-release) before pushing anything.

## Two release lines, one repository

Decided 24 December 2026: the Python Huragok and this one are **two release lines in the same GitHub repository,
`LittleGroove/Project-Reclaimer-Huragok`, that never update each other**, so a host who wants to stay on the Python
version can, for good.

| | The Python Huragok | The Rust Huragok (this source) |
|---|---|---|
| Versions | 0.7.x, patch numbers only, for good | 0.8.0 and up |
| Tags | `v0.7.3` | `rust-v0.8.0`, `rust-v0.8.0-beta.1` |
| GitHub's "Latest" | its newest full release, always | **never** |
| Release titles | "Huragok 0.7.3" | "Huragok 0.8.0 (Rust)" |
| Files | `huragok-<version>.zip` | one per system, and `SHA256SUMS.txt` ([below](#what-a-release-is)) |
| Branch | `python` | `rust`, made by `cargo xtask clean-tree` |
| Published by | its own steps, in its source (`gh release create`) | `.github/workflows/release.yml`, from a pushed tag |

The branch **`main`** holds only the explanation and documentation: one README for people choosing and running
Huragok ([The `main` branch](#the-main-branch)). It's the default branch.

**Why the tags, and why never "Latest":** what each version's updater asks GitHub (checked 24 December 2026 by running
each Python version's own updater, 0.5.0 to 0.7.2, against a fake GitHub: `tools/release-split/pick.py`, a local tool).

- **Every Python Huragok with `beta` off asks for `/releases/latest`,** and 0.4.x asks for nothing else. Python 0.5.0
  to 0.7.1 would take a Rust release found there if it were tagged `v0.8.x`, and with `beta` on they'd take a Rust
  beta tagged `v0.8.x` from the list. Only 0.7.2 leaves 0.8.0 and up alone, and copies already installed can't be
  changed. A `rust-v` release made "Latest" by mistake isn't taken, but 0.5.0 to 0.7.1 then refuse their own updates
  with an error every hour.
- **Every Python version passes a `rust-v` tag over:** it isn't a version number to them. With the Rust releases
  tagged `rust-v` and Python's newest full release "Latest", every version, beta on or off, keeps picking Python's.
- **The Rust Huragok never asks for `/releases/latest`.** It lists the releases, 100 a page, and takes the highest
  `rust-v` tag of 0.8.0 and up (`updates::github::own`): full releases only unless `beta` is on, and a beta published
  without GitHub's pre-release mark is still a beta to it. "Latest" means nothing to it, and a Python release
  published after a Rust one never hides it.

**Each line's workflows are its own.** A tag's push and a release's events run the workflows of the commit the tag
names: a `rust-v` tag runs this source's `release.yml` and `release-check.yml`, a `v0.7.x` tag the Python source's,
and neither ever sees the other line's releases. A push runs the workflows of the branch pushed (`main` has none).

### What never to do

- **A plain `v` tag on the Rust source** (`v0.8.0`): Python 0.5.0 to 0.7.1 take it as their own update.
  `tools/release-version.sh` refuses it before anything is built, `release.yml` doesn't start for it, and
  `release-check.yml` fails a release made from one by hand.
- **A Rust release as GitHub's "Latest"**, full or beta: never `--latest`, and never publish a Rust draft from its
  page with **Set as the latest release** ticked (GitHub ticks it there by default). `release.yml` and
  `release-check.yml` fail when a Rust release is the latest, naming the fix: the newest Python full release made the
  latest again, `gh release edit v0.7.<n> --latest`.
- **Taking "Latest" off the Python release that holds it** (deleting it, or making it a draft or a pre-release)
  without making another Python release the latest first: GitHub then picks the latest by itself, from the dates and
  the versions, and that may be a Rust release.
- **A Python tag of 0.8.0 or more** (`v0.8.0`, `v1.0.0`): those numbers are Rust's. Python 0.7.2 never takes one,
  and the Pythons before it would.
- **A Rust version below 0.8.0:** refused by `tools/release-version.sh`, `cargo xtask clean-tree --commit` and
  `release-check.yml`.
- **Merging one branch into another.** `python`, `rust` and `main` share no history (`rust` and `main` each start
  from their own first commit), and each holds a different thing.

## What a release is

A GitHub release of `LittleGroove/Project-Reclaimer-Huragok`, tagged `rust-v<version>` and titled "Huragok <version>
(Rust)", holding four files:

| System | File | What's inside |
|---|---|---|
| Windows x64 | `huragok-<version>-windows-x64.exe` | the program itself |
| macOS, Apple Silicon (11 or later) | `huragok-<version>-macos-arm64.zip` | `Huragok.app`, signed ad hoc |
| Linux x64 | `huragok-<version>-linux-x64.tar.gz` | `huragok`, its run bit kept |
| | `SHA256SUMS.txt` | each file's SHA-256, as `sha256sum` writes them |

- **The updater takes its own file by its name** (`updates::target`): the `.exe` on Windows, the `.zip` naming `macos`
  on the Mac, the `.tar.gz` on Linux, and a file naming another CPU never. It checks each download against the
  SHA-256 GitHub lists for it, so `SHA256SUMS.txt` is for people checking by hand.
- **Never GitHub's "Latest"**, a full release as much as a beta ([above](#two-release-lines-one-repository)): every
  release is published with `--latest=false`.
- **Every beta is a GitHub pre-release.** This is the rule. A Huragok with `beta` off is never offered a beta (its
  tag says so, whatever the mark), and the mark is what the Releases page, and anyone reading it, go by.
- **The version is the workspace's**: `[workspace.package] version` in `Cargo.toml`, which every crate takes and
  `huragok version` says, 0.8.0 or higher. The tag is `rust-v` and that version, exactly: `rust-v0.8.0-beta.1` for
  `0.8.0-beta.1`. A `-dev` version is never released.
- **The notes are the changelog's.** The release's notes are `docs/changelog.md`'s section for the version
  (`## 0.8.0-beta.1`). A beta with no section of its own takes its release's (`## 0.8.0`), headed as a beta's. Under
  them go a few lines saying it's the Rust Huragok, whose releases share the page with the Python version's and never
  update into them, the table of files, and how to open an unsigned one the first time (`tools/release-notes.sh`).
  Links to the docs point at the tag's own copies.

## Making a release

1. **The version.** Set `[workspace.package] version` in `Cargo.toml` (`0.8.0-beta.1`), then run any cargo command
   (`cargo check`) so `Cargo.lock` follows. Commit both.
2. **The changelog.** Make sure `docs/changelog.md` has a `## <version>` section (or, for a beta, its release's
   section). `bash tools/release-notes.sh 0.8.0-beta.1` prints the notes as they'll be published.
3. **The licences.** `cargo deny check licenses` must pass: every crate Huragok is built from, for the three systems,
   is under a licence that combines with the AGPL (`deny.toml` lists them and says why; cargo-deny is
   `cargo install --locked cargo-deny`). A crate it rejects is looked at before anything is allowed: what its licence
   asks, and whether another crate does the same job. CI runs it on every push too. Then `cargo xtask notice --check`:
   `NOTICE`'s list of the crates the program is compiled from, and the licence texts the program carries
   (`crates/lore/licences.zst`, [below](#the-crates-licence-texts-inside-the-program)), must be what `Cargo.lock` and
   the crates' own files say. When they aren't, `cargo xtask notice` writes them; commit both.
4. **The branch `rust`, pushed, and CI green there.** The clean tree made from that commit, committed on `rust` and
   pushed ([Publishing](#publishing-the-rust-branch)). Every push runs CI; wait for it to pass on all three systems.
5. **The tag,** on `rust`'s new commit, never on one of the local repository's own: annotated, made in UTC (a tag
   records its tagger's time zone), and pushed on its own:

   ```
   GIT_COMMITTER_DATE="$(date -u +%s) +0000" git tag -a rust-v0.8.0-beta.1 -m "Huragok 0.8.0-beta.1 (Rust)" rust
   git cat-file -p rust-v0.8.0-beta.1        # tagger LittleGroove <52116607+LittleGroove@users.noreply.github.com> ... +0000
   git push https://github.com/LittleGroove/Project-Reclaimer-Huragok.git rust-v0.8.0-beta.1
   ```

6. **The workflow does the rest** (`.github/workflows/release.yml`). Watch it with `gh run watch`.
7. **Check the release page.** It's titled "Huragok <version> (Rust)", and a beta says **Pre-release**. GitHub's
   latest hasn't moved, for a beta and a full release alike:
   `gh api repos/LittleGroove/Project-Reclaimer-Huragok/releases/latest --jq .tag_name` names the Python release it
   named before. The contributors are only LittleGroove.

Commits, tags and releases are the maintainer's alone: no AI attribution anywhere, in a commit, a tag, the notes or a file.

### What the workflow does

1. **The tag is `rust-v` and the program's version** (`tools/release-version.sh`): `rust-v` and `Cargo.toml`'s
   version, `X.Y.Z` or `X.Y.Z-beta.N` (`-rc.N`, `-alpha.N`), 0.8.0 or higher. A plain `v` tag is refused as the
   Python line's form (and the workflow starts only for `rust-v*` tags). Anything with a `-` is a pre-release, as the
   updater ranks it. The notes must exist. Any of these failing stops everything before a minute of building.
2. **CI's whole run** (`.github/workflows/ci.yml`, called as it is): clippy with `-D warnings` and the tests on
   Windows, Linux and macOS, and the three release files, each made on its own system (below).
3. **Publish.** The three files are checked to be exactly this version's three. `SHA256SUMS.txt` is written. The
   release is made as a **draft**, its files listed and compared, and only then published, with `--latest=false` (a
   beta as a pre-release too), so nobody is offered a release whose file isn't there yet, and it never becomes
   GitHub's latest (a draft published without `--latest=false` does). Then it's read back as the updaters read it:
   the pre-release mark, GitHub's SHA-256 of each file against the one made, and GitHub's latest, which must not be a
   Rust release. If one is, the run fails and names the Python release to make the latest again, by hand: which
   Python release is the latest is the Python line's to say, so the workflow doesn't move it.

If it fails on GitHub's side (a runner lost, an upload cut short), re-run the failed jobs: a draft it left is made
again, and a published release is never touched. If the code must change, that's a new commit and a new version: a
tag that was pushed is never moved.

**A release changed by hand** (published from a draft on its page, edited, its mark taken off) is checked by
`.github/workflows/release-check.yml`: a release of the Rust source that isn't tagged `rust-v`, or is below 0.8.0,
fails; a beta published without the pre-release mark is marked at once and the run fails so it's seen; a full release
marked as a pre-release fails; a Rust release that's GitHub's latest fails, naming the fix; and a published release
must hold this version's three files and the sums. `release.yml`'s own changes, made with GitHub's token, don't start
it. The Python source's `release-check.yml` checks the Python releases.

## Nothing private, published or built

Decided 2026-12-16, 2026-12-17 and 2026-12-22: nothing personal reaches GitHub or a program built to share (people's
names and emails, account and machine names, local paths, home-network addresses, hardware, who runs what), and AI
instruction files stay local. So the Rust source is published as the branch `rust`: **a fresh tree with no history**,
made from the local repository's main by a tool and scanned clean; the local repository and its history never leave
it.

```
cargo xtask scan <file or folder>...   # anything private in files, folders, programs, .zip and .tar.gz files
cargo xtask clean-tree                 # the published tree in target/clean-tree: made, scanned, built and tested
cargo xtask clean-tree --commit        # then committed on the local branch rust, no history but its own
cargo xtask clean-tree --check         # CI: every file of HEAD is one the rules let in
cargo xtask build                      # the program for release with no path of this computer's in it, scanned
```

**The scan** (`crates/xtask/src/scan.rs`) fails on drive paths but made-up examples', user folders (`\Users\<name>`,
`/home/<name>`), home-network and VPN addresses, email addresses but GitHub's no-reply form and the example domains,
three words about the live hosts, and the words of **the private list**: `private/scan.txt`, the names only this
workspace knows (its servers', machines' and folders'), never published. Text is read line by line, a program as
its runs of text (UTF-8 and UTF-16), an archive by what's inside. A short allow list lets made-up examples through,
each entry with its reason (`cargo xtask scan --rules` says them). **A hit is said by file, line and column and the
rule, never the text it matched**, so CI's public logs can't publish what it found. The scan's own source passes it:
what its tests plant is spelled with a `§` they take out.

**The clean tree** (`crates/xtask/src/clean.rs`) is made from a commit's own files (HEAD unless `--from` names one),
never the working tree's, by rules in order, the first that matches deciding:

- **in:** `crates/`, `Cargo.toml`, `Cargo.lock`, `.cargo/`, `.github/`, `.gitignore`, `LICENSE`, `NOTICE`,
  `README.md`, `docs/` (but `docs/main-branch/`), `deny.toml`, and `tools/release-*.sh` (release.yml's steps);
- **out:** `design/` (the private design notes), `private/`, every `CLAUDE.md` and `.claude/`, `docs/main-branch/`
  (the `main` branch's README, published as that branch: [below](#the-main-branch)), and the rest of `tools/` (local
  tools for this computer's own tests and probes);
- **a file no rule matches is refused** until a rule (in or out) is added: nothing new is published by default.

Then the tree is scanned (with the private list), and built and tested on its own (`cargo test --workspace --locked`
inside it, its build in `target/clean-tree-target`). Test fixtures are made-up data, and a test that reads a file of
this computer's (a probe server's log) finds it through `private/` or a variable, and passes empty elsewhere, so the
same tests pass in both trees.

**`--commit`** adds the tree as the next commit of the local branch `rust`, the published repository's branch for this
source: authored and committed by `LittleGroove <52116607+LittleGroove@users.noreply.github.com>`, its message
`Huragok <version>` and nothing else, its time the source commit's in UTC (a time zone says where someone lives). A
version below 0.8.0, the Python line's numbers, is refused before anything is written. It's written with git's
plumbing and a scratch index: no working tree is checked out or touched. The commit it was made from is kept in a
local note (`git notes --ref=clean-tree show rust`), which a branch's push doesn't carry. A `rust` holding any commit
the tool didn't make is refused. Nothing is pushed and no remote is added: that's a step taken by hand. To look at it:
`git log rust`, or `git worktree add <folder> rust` beside the repository. (Before 24 December 2026 the commits went
on a local branch `clean-main`; its trial commits are never published, and the tool no longer reads it.)

**A build on this computer** (`cargo xtask build`, and `cargo xtask package` without `--binary`) remaps every folder
the build reads or writes: Rust's paths with `--remap-path-prefix` (Cargo's home becomes `cargo`, rustup's `rustup`,
the workspace `huragok`, the target folder `target`), C's (libsqlite3-sys, zstd-sys and ring record their own source
paths through `__FILE__`) with MSVC's `/d1trimfile:` or clang's and gcc's `-ffile-prefix-map`, in `CFLAGS`. It links
the C runtime in on Windows. Then it shows the scan finds a planted path in the program's own bytes, and scans the
program with the private list and this computer's own name, user and folders added. A hit fails the build. CI's
builds run on GitHub's builders, whose folders are nobody's; their programs are scanned too
([CI](#ci-githubworkflowsciyml)).

## The files, by hand

`cargo xtask package` (`crates/xtask`) makes **this computer's** file in `target/dist`, with `SHA256SUMS.txt` beside
it:

```
cargo xtask package                    # builds the program for release first, in target/package
cargo xtask package --binary <program> # packs a program already built
cargo xtask sums [<folder>]            # SHA256SUMS.txt again, for this version's files in <folder>
```

- **It builds the program for release** in `target/package` (a folder of its own, so `target/release` isn't rebuilt
  each time), on Windows with the C runtime linked in (below), with no path of this computer's in it, and scans it
  ([above](#nothing-private-published-or-built)). A program named with `--binary` is scanned too.
- **It checks the program before packing it:** a program for this file's system and CPU (a PE for x64, a Mach-O for
  arm64, an ELF for x86-64); one that answers `huragok version` with the workspace's version when it runs here; on
  Windows, one carrying its version for Explorer and not needing `VCRUNTIME140.dll`.
- **It reads every file back with the updater's own code** before keeping it: `updates::target::asset_for` must take
  exactly this file for its system out of a release holding all three and the sums, and `updates::unpack::unpack`
  must take the same program out of it (on the Mac, the same `Info.plist` too).
- **The same program packs to the same bytes.** Archive times come from `SOURCE_DATE_EPOCH`, or the last commit's.
- **In WSL**, give cargo a target folder off the Windows drive and put the file on Linux's own disk, where the run
  bit is real: `CARGO_TARGET_DIR=/root/huragok-target cargo xtask package --out /root/huragok-dist`.
- **The Mac's app is made on a Mac**, where it's signed. Off a Mac, `--layout-test` lays out the app around any
  program (Linux's, say) as a structural test, unsigned, in `target/dist-layout-test`. That file is never a
  release's.

### The icon

The mark (picked 2 December 2026) is the Superintendent's happy face `[^_^]` in green lamps on a dark
street-sign board. Its look is set in one file, `crates/xtask/src/icon.rs`: the colours, a grid per size range
(square pixels at 16 to 32 px, bold lamps at 48 and 64, the whole lamp board from 128) and the rules that draw them.
`cargo xtask icon` draws every size (SVG, rasterised by resvg: pure Rust, nothing to install) and writes the files the
build carries, which are committed, so a build draws nothing:

| File | Sizes | Goes in |
|---|---|---|
| `crates/huragok/huragok.ico` | 16, 24, 32, 48, 64; 256 as a PNG | the exe (`build.rs`, beside the version resource) |
| `crates/mark/icons/Huragok.icns` | 16 to 1024, the Retina slots | the Mac's app, `Contents/Resources/Huragok.icns` |
| `crates/mark/icons/huragok-<size>.png` | 48, 64, 128, 256, 512 | Linux's desktop icons; the 256 is the window's |

```
cargo xtask icon                       # draws them again, writing each file that changed
cargo xtask icon --check               # writes nothing; fails when one isn't what the rules draw
cargo xtask icon --sheet <file.png>    # also every size at 1:1 on dark and light, the small ones enlarged
```

- **Changing the mark:** edit `icon.rs`, run `cargo xtask icon --sheet <file.png>`, look at the sheet, commit the
  files. A test fails while the committed files aren't what the rules draw.
- **Another system may round a level apart.** On one system the rules draw the same bytes; `--check` and the tests
  compare pixels, within 2 levels of 255, so the committed files pass on Windows, macOS and Linux alike.
- **The `mark` crate** holds the files as bytes for the programs: installing puts the `.icns` in the Mac's app and the
  PNGs in a Linux user's icon theme, and **an update writes them again** from the new version's own bytes as it first
  starts (`install::program::refresh_icons`, an installed program only, never a portable copy or the machine's
  icons), so a release with a changed mark needs no reinstall. Windows' is in the exe itself. Each system's program
  carries only its own. xtask is built with them in it, so a file deleted by mistake comes back from git, not from
  xtask.

### Each system's file

**Windows: the bare exe.**
- Explorer's **Properties, Details** say *Huragok* and the version (`crates/huragok/build.rs`, through `winresource`
  and the Windows SDK's `rc.exe`). The product version is the whole version (`0.8.0-beta.1`). The file version has
  four numbers (`0.8.0.0`): a pre-release has no number of its own there. The same resource holds the icon.
- **The C runtime is linked in** (`-C target-feature=+crt-static`). A fresh Windows may not have the Visual C++
  Redistributable's `VCRUNTIME140.dll`. `cargo xtask package` and CI build it this way. A plain
  `cargo build --release` doesn't, and `xtask` refuses its exe.
- Unsigned (D3): SmartScreen stops a downloaded copy once ("More info", then "Run anyway"). A copy the updater
  downloads isn't marked as downloaded, so it isn't stopped.

**macOS: `Huragok.app` in a `.zip`.**
- Laid out as installing lays out `~/Applications/Huragok.app`: `Contents/MacOS/huragok`, `Contents/Info.plist` and
  the icon, `Contents/Resources/Huragok.icns`. The plist is `install::program::info_plist`'s, the same one installing
  writes, so the downloaded app, the installed app and the app an update puts in all say the same: bundle id
  `io.github.littlegroove.huragok`, name, version, its icon (`CFBundleIconFile`), `LSMinimumSystemVersion` 11.0,
  `NSHighResolutionCapable`. CI builds with `MACOSX_DEPLOYMENT_TARGET=11.0` to match, and reads the icon back with
  `iconutil`.
- `LSUIElement` isn't set. The window is an ordinary app in the Dock while it's open. The service, started by launchd
  from the same program, opens no window, so it never shows there.
- **Signed ad hoc** (`codesign --force --sign -`), never with an identity (D3). Apple Silicon runs nothing unsigned.
  The linker signs the program alone, which leaves the app's `Info.plist` outside the seal, and macOS calls a
  downloaded app sealed that way "damaged", with no way to open it. Sealed ad hoc, it's refused at first as
  unnotarized, and the host can let it through (D19): from macOS 15, open it once, then **Open Anyway** in **System
  Settings, Privacy & Security** (Apple took the right-click way out in 15); up to macOS 14, right-click and **Open**;
  or `xattr -dr com.apple.quarantine Huragok.app`.
- The zip keeps Unix modes (the program `755`), is deflated and never zip64, which is what the updater reads.

**Linux: `huragok` in a `.tar.gz`.**
- One file, `huragok`, mode `755`, owned by user 0. `tar -xzf` gives a runnable `./huragok`.
- **Built on Ubuntu 22.04** in CI. The program needs the C library (glibc) of the machine it was built on, or newer:
  from 22.04 it runs on Ubuntu 22.04, Debian 12 and later. Building on `ubuntu-latest` would raise that floor.
- **Nothing but the C library is linked in.** The window's libraries (fontconfig, Wayland, X11) are opened only when
  the window opens, so the program runs on a server with no desktop. CI fails a build that links anything else.

## CI (`.github/workflows/ci.yml`)

On every push and pull request of a branch that holds it, and called by the release. The repository is shared
with the Python version: this file is on `rust` and the branches made from it; a push to `python` runs the
Python source's own CI, and `main` holds no workflow. GitHub offers **Run workflow** only for a workflow on the
default branch, `main`, so to run CI again by hand, re-run one of its runs.

- **tests and clippy** on `windows-latest`, `ubuntu-latest` and `macos-latest` (Apple Silicon):
  `cargo clippy --workspace --all-targets --locked -- -D warnings`, then `cargo test --workspace --exclude huragok
  --locked --no-fail-fast` and Huragok's end-to-end tests two at a time (`cargo test -p huragok --locked --no-fail-fast
  -- --test-threads=2`), also after clippy fails, so both are seen. All at once, the end-to-end tests (each copies the
  whole debug program and starts it) starved a Linux disk and six failed for time (2026-12-23).
- **release file** on Windows, macOS and Ubuntu 22.04: the program built for release, `cargo xtask package`, then the
  file looked at as a host gets it:
  - Windows: Explorer's details and the exe's own `huragok version`.
  - macOS: the zip unpacked by `ditto` (as Finder does), the plist through `plutil -lint`, the program arm64 and
    runnable, the seal checked by `codesign --verify --strict`, then the app quarantined as a browser would and
    assessed by Gatekeeper (refused, as an unnotarized app is: shown, not failed), and run again with the quarantine
    off.
  - Linux: the tarball unpacked by `tar`, mode `755`, `huragok version`, `ldd` and the newest glibc it needs.

  Each program is scanned before it's packed (`cargo xtask package` does it), and the file again as it's kept
  (`cargo xtask scan dist`, inside the `.zip` and the `.tar.gz`). Each file is kept as the run's artifact for 14 days.
- **nothing private** on Ubuntu: `cargo xtask clean-tree --check` (every file is one the rules let in, so no design
  note or instruction file was committed to the published tree), `cargo xtask scan .` (the whole tree),
  `cargo xtask notice --check` (NOTICE's list and the licence texts the program carries are what `Cargo.lock` says),
  and `cargo deny check licenses` (every crate's licence one `deny.toml` allows, through cargo-deny's own action,
  `EmbarkStudios/cargo-deny-action@v2`). A repository secret `HURAGOK_SCAN_PRIVATE`, if one is set, holds the
  private list's lines for the scan; without it the public rules alone apply.

`release.yml` runs CI as it is, then scans the three files once more as they're downloaded from CI's run, before
anything is attached to the release.

**The Mac rehearsal** (`.github/workflows/mac-rehearsal.yml`, on every push to `rust`, never called by `release.yml`)
rehearses a Mac host's switch on GitHub's Mac, for real on the runner: this commit's app built as the `package` job
builds it; the Python Huragok a Mac host has (its `v0.7.2` release in `~/huragok`, set up by its own `start.sh`, its
LaunchAgent written by its own code and loaded by launchd, two servers, ranks, a ban and a mute); the check kit's Mac
lines ([checking-before-the-switch.md](checking-before-the-switch.md)) exactly as written, downloaded as `curl` and as
a browser leave it; the switch as the guide says it (`install --autostart off`, `takeover --check`, `takeover`), then
at login and a sign-in as launchd makes it; `takeover --undo`; the switch again, then at boot (`sudo` in the terminal)
and a boot as launchd makes it; and last the takeover's own cases against real Python Huragoks
(`crates/huragok/tests/from_python.rs`, ignored in a plain `cargo test`; one that finds no Python fails there). The work is `.github/scripts/mac-rehearsal.sh`, a part a step; each part stops at its
first failing check with one line, `FAIL <check>: expected ...; found ...`, and the run's summary page lists every
check. Each step's outputs, reports and logs are kept as the run's artifacts for 14 days, whatever happened.
`REHEARSAL_MODE=sandbox` runs the same script on Linux (WSL) to check it, with `HOME` a folder of its own and the
system's tools written down. A Mac job GitHub never picked up ("not acquired by Runner") failed nothing: re-run it.

Settings that matter:
- **The toolchain is pinned**: `RUST_TOOLCHAIN` in `ci.yml` and `mac-rehearsal.yml` (1.100.0, this PC's). A newer
  clippy can fail `-D warnings`, so it's raised on purpose, in both files at once.
- **Line endings:** Windows runners turn LF into CRLF on checkout by default. The workflows turn that off first, so
  CI builds the files this PC builds.
- **Slow runners:** GitHub's runners are much slower than this PC, and macOS runners are sometimes short. A test
  waits for what it waits for, never a short sleep, and no test depends on the runner's free disk (lessons from the
  Python CI).

## Before the first release

- **Push only when it's decided,** each step with a yes at the time: the GitHub split
  ([Publishing](#publishing-the-rust-branch), step 5) and each release.
- **`tools/release-split/pick.py` again** (a local tool; how to run it is at its top), on every Python version,
  against the releases as they'll be published: every Python, beta on and off, must keep picking Python's own.
- **The two versions' workflows stay apart.** A tag's push and a release's events run the workflows of the tagged
  commit: a Rust tag runs these, a Python tag the Python version's (its `release-check.yml` never sees a Rust
  release, and this `release.yml` never runs for a Python tag).
- **`LICENSE`.** The AGPL's text since the licence switch, made for the first publication
  ([The licence switch](#the-licence-switch-at-the-first-publication)); the Python repository keeps the GPL's.
- **Python's own releases go on as before,** tagged `v0.7.x`, and a full one must become GitHub's latest. So its
  `gh release create` says `--latest` outright from now on, rather than leaving it to a default (gh's help calls its
  default "automatic based on date and version", and how GitHub ranks a `rust-v` tag there isn't known). Its publish
  steps are the Python source's (on `python`): never a tag of 0.8.0 or more, never a Rust program file.

## Publishing: the `rust` branch

The Rust source goes to GitHub as the branch `rust`, pushed from the local branch of the same name, which
`cargo xtask clean-tree --commit` makes. Nothing is pushed until the push is decided. Then, step by step:

1. **The source, ready:** on the local repository's main, everything committed, the version raised and its changelog
   section written ([Making a release](#making-a-release), steps 1-3); at the first publication, the licence switch
   done first, as its own commit ([below](#the-licence-switch-at-the-first-publication)).
2. **The clean tree, tested:** `cargo xtask clean-tree` writes it, scans it with the private list, and builds and tests
   it on its own. On Linux too (WSL), as CI will, in a copy of `target/clean-tree`: `cargo test --workspace --exclude
   huragok --locked`, then `cargo test -p huragok --locked -- --test-threads=2`.
3. **Committed:** `cargo xtask clean-tree --commit` (with `--no-test` when step 2 has just tested the same commit).
   `rust` gets one new commit, `Huragok <version>`. The first has no parent, so the published history starts at the
   release. The local `clean-main` (trial commits from before the split) is never pushed: once `rust` holds its first
   commit, delete it (`git branch -D clean-main`).
4. **Looked at, before anything leaves the computer:**
   - `git log --format='%an <%ae> | %cn <%ce> | %ad | %s' --date=iso-strict rust`: every commit authored and
     committed by `LittleGroove <52116607+LittleGroove@users.noreply.github.com>` alone, its time in UTC (`Z` or
     `+00:00`, as git says it), its message `Huragok <version>` and nothing else;
   - `git log --format=%B rust | grep -i -E 'co-authored|claude|anthropic|generated with'` prints nothing;
   - `git ls-tree -r --name-only rust | grep -E '(^|/)CLAUDE\.md$|(^|/)\.claude/|^design/|^private/|^docs/main-branch/'`
     prints nothing;
   - the scan of exactly what's pushed, its files alone (a worktree's `.git` file names this computer's folders):
     `mkdir ../huragok-publish && git archive rust | tar -x -C ../huragok-publish`, then
     `cargo xtask scan ../huragok-publish` from the repository, then the folder deleted;
   - `git notes --ref=clean-tree show rust` names the source commit it was made from (a local note: a branch's push
     doesn't carry it).
5. **Pushed by hand, with no remote added.** **The first time is the GitHub split:** `python` made on GitHub from the
   Python source's own commit (its history kept), `rust` pushed, then `main` replaced by its README once `python`
   holds everything `main` did. The commands in order, what to check after each and how to undo each are in the local
   repository (`design/github-split.md`). Every release after:

   ```
   git push https://github.com/LittleGroove/Project-Reclaimer-Huragok.git rust:rust
   ```

   Only `rust` goes, and `main`'s README when it changes ([below](#the-main-branch)): no other branch, no tag but a
   release's, no note.
6. **After the push:** GitHub's contributors list (the repository's page, or Insights › Contributors) shows
   LittleGroove alone, and CI (`ci.yml`) passes on `rust` on the three systems, its scan of the tree included.
7. **The release:** [Making a release](#making-a-release) from step 5, its tag on `rust`'s new commit.

## The `main` branch

`main` is the page GitHub shows first: one README for people choosing and running Huragok (the two versions, which
to choose, moving from one to the other and back, where each one's source, guide and releases are). It's kept in the
local repository as `docs/main-branch/README.md`, which the clean tree leaves out of `rust`, and published as the only
file of `main`, from a local branch `published-main`. Each commit there holds that README alone, authored and
committed by LittleGroove at the time of the source commit that last changed it, in UTC, its message `README`:

```
readme=$(git rev-parse main:docs/main-branch/README.md)    # as committed, never the working copy
tree=$(printf '100644 blob %s\tREADME.md\n' "$readme" | git mktree)
when="$(git log -1 --format=%ct main -- docs/main-branch/README.md) +0000"
parent=$(git rev-parse --verify --quiet refs/heads/published-main || true)    # none the first time
export GIT_AUTHOR_NAME=LittleGroove GIT_AUTHOR_EMAIL=52116607+LittleGroove@users.noreply.github.com GIT_AUTHOR_DATE="$when"
export GIT_COMMITTER_NAME=LittleGroove GIT_COMMITTER_EMAIL=52116607+LittleGroove@users.noreply.github.com GIT_COMMITTER_DATE="$when"
commit=$(git commit-tree "$tree" ${parent:+-p "$parent"} -m README)
git update-ref refs/heads/published-main "$commit" "${parent:-0000000000000000000000000000000000000000}"
```

Then the same looks as `rust`'s (its author, its message, `git ls-tree -r --name-only published-main` naming
`README.md` alone, and `cargo xtask scan --private private/scan.txt docs/main-branch`), and:

```
git push https://github.com/LittleGroove/Project-Reclaimer-Huragok.git published-main:main
```

The first push replaces the Python source's `main`, so it's made only as a step of the GitHub split, after `python`
holds everything `main` did (`design/github-split.md`). After that, each push is a fast-forward.

## The licence switch, at the first publication

**Done 24 December 2026**, for the first publication: decided that day, the switch is made before the `rust` branch's
first push (P44, Q14), so the Rust source is published under the AGPL from its first commit. Huragok's Rust build moved
from GPL-3.0-or-later to AGPL-3.0-or-later, with D29's two section 7 terms (README's D33). The Python version keeps its
own licence. What it costs and why: `design/oni-rcon/10` §3.

**Approved 4 December 2026**, to be done at the switch and not before: `NOTICE`'s words and the About
section's (`lore::credits`, E10's checkpoint; their DRAFT marks came off that day, and nothing else of them waits), the
exe's Company and Copyright below (step 3), `source.url`'s default the published address (step 5), and the one-line
pointer to the extra terms in each crate's main file (step 6). `git shortlog -sne` lists LittleGroove alone, so nobody
else's code needs their consent to move (`10` §3).

**The switch, as one commit** (the steps as they were made, kept as the record):

1. **`LICENSE`**: the GNU AGPL 3.0's text in place of the GPL's, word for word, from
   <https://www.gnu.org/licenses/agpl-3.0.txt> (it begins `GNU AFFERO GENERAL PUBLIC LICENSE`, `Version 3, 19 November
   2007`). Nothing added to it: the licence's own text may not be changed; the extra terms are `NOTICE`'s. The copy
   committed is 34,523 bytes, SHA-256 `0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0`, LF line
   ends (gnu.org's own). gnu.org didn't answer from the build PC that day, so it was taken from the Internet Archive's
   unaltered copy of that address (`https://web.archive.org/web/20260101053233id_/https://www.gnu.org/licenses/agpl-3.0.txt`,
   captured 1 January 2026), and checked against an older copy whose only differences are gnu.org's three links,
   since made `https`. A test holds `LICENSE` to the AGPL's first lines.
2. **The `license` field**: `[workspace.package] license = "AGPL-3.0-or-later"` in `Cargo.toml`. It is the only one:
   every crate takes it (`license.workspace = true`; `grep -L "license.workspace = true" crates/*/Cargo.toml` prints
   nothing). Three things follow it by themselves: `!source`'s and `/source`'s licence
   (`vergil::engine::staff::LICENCE`), the About section's licence line (`lore::credits::licence_line`, which names it
   in words) and the exe's `LegalCopyright` (step 3). Then `cargo check`: `Cargo.lock` doesn't hold the workspace's own
   licence, so it didn't change.
3. **`crates/huragok/build.rs`** (approved 4 December 2026): `CompanyName` stays `LittleGroove`; `LegalCopyright`
   becomes `© 2026 the Huragok contributors. AGPL-3.0-or-later, with the terms in NOTICE.`, built from the `license`
   field ([below](#the-exes-company-and-copyright-approved-4-december-2026)); and its doc saying what they are.
4. **`NOTICE`**: its first paragraph out (the one saying it's written for this switch); in section 1, the source's
   real address in place of the bracketed note; then `cargo xtask notice`, so its list of crates is current.
5. **`source.url`'s default (approved 4 December 2026):** the published address as the default, in
   `vergil::engine::settings` (`source_url`) and in `service::settings`' catalogue (`default`), so every Huragok
   offers its source from its first start (the AGPL's section 13) with nothing for its host to type. The setting
   stays, for a modified Huragok, whose source is elsewhere. The address is written once, `lore::credits::SOURCE`
   (`https://github.com/LittleGroove/Project-Reclaimer-Huragok/tree/rust`), which both read and NOTICE's section 1
   says (a test holds NOTICE to it).
6. **A pointer in the source files (approved 4 December 2026):** section 7 of the licence asks that the source files
   carry the extra terms or say where they are. One line at the top of each crate's `src/lib.rs` or `src/main.rs`:

   ```
   // Huragok: AGPL-3.0-or-later, with additional terms (section 7): see LICENSE and NOTICE at the source's root.
   ```

   A crate with both (`huragok`, `xtask`) has it in both. A test in `lore` holds every crate's root file to it, so a
   new crate gets it too.

7. **The docs**: README's "Licence and credits" (the note on the switch out, the licence as it now is); this file's
   "Before the first release" (`LICENSE`'s line) and this section (done); `docs/changelog.md`'s section for the
   release (Huragok's Rust build is AGPL-3.0-or-later with `NOTICE`'s terms; the Python version keeps the GPL);
   `docs/technical-reference.html`'s `lore` row; `design/oni-rcon/PROGRESS.md`'s E10 row.
8. **The checks**: `cargo deny check licenses`, `cargo xtask notice --check`, clippy and the tests on the three
   systems (Windows and Linux here; macOS is CI's, at the first push); the About section read through in the window,
   and `/source` once against the fake Discord (`discord`'s test of the staff commands, with the default address).

### The exe's Company and Copyright (approved 4 December 2026)

Explorer's **Properties, Details** shows `LegalCopyright` as **Copyright**. `CompanyName` isn't shown there on Windows
10 and 11, but Task Manager's **Startup apps** lists it as the **Publisher** (an unsigned program has no other), as
other tools do. Until the switch they were `LittleGroove` and the licence's id alone (`GPL-3.0-or-later`), which is
no copyright notice; since it, they're as below (`crates/huragok/build.rs`).

- **`CompanyName`: keep `LittleGroove`.** It names who publishes the official builds, as the repository
  (`LittleGroove/Project-Reclaimer-Huragok`) and the Mac's bundle id (`io.github.littlegroove.huragok`) do; a
  modified build names its own publisher (`NOTICE`, 7(c): never presented as the original).
- **`LegalCopyright`: `© 2026 the Huragok contributors. AGPL-3.0-or-later, with the terms in NOTICE.`**, built from the
  `license` field, so it can't fall behind:
  `format!("© 2026 the Huragok contributors. {}, with the terms in NOTICE.", env!("CARGO_PKG_LICENSE"))`. The copyright
  is NOTICE's and the About section's, and the licence is said with it. `©` is safe: winresource writes its resource
  script as UTF-8 (`#pragma code_page(65001)`); `(C)` is the plain-text alternative. A later year's work makes it
  `2026-2027`.

## The crates' licence texts, inside the program

Most crates Huragok is compiled from are under MIT, Apache-2.0 or BSD licences (`NOTICE`, section 6). Those ask for
their licence text and copyright notice to go *with* the program, not only with its source, and a release is a bare
exe, an app or a tarball with nothing beside it. So **the program carries them** (approved 3 December 2026),
and **`huragok licences`** prints them: every text once with the crates it belongs to, or `huragok licences <crate>`
one crate's. The About section and `NOTICE` say so.

- **Made by `cargo xtask notice`** (`crates/xtask/src/licences.rs`), with `NOTICE`'s list, from the same crates: each
  at each version `Cargo.lock` holds for the three systems (398 on 3 December, 372 by name), read from its own source
  as cargo keeps it (`cargo metadata` says where). Its licence files are those at its root whose names start with
  `LICENSE`, `LICENCE`, `COPYING`, `UNLICENSE`, `NOTICE`, `COPYRIGHT` or `AUTHORS`, and its `license-file`; egui's
  fonts' licences, kept in `fonts/`, are named in the code (`ELSEWHERE`).
- **A crate that ships no licence file** (egui's, objc2's, accesskit's, twilight's and a few more: 40 of the 398,
  whose repositories have the files but whose packages don't) gets **the standard text** of each licence it declares
  (`crates/xtask/licences/`: Apache-2.0 and MIT as most crates here ship them, BSL-1.0 and ISC), with a note naming
  its authors as its `Cargo.toml` does and where its source is. A licence with no standard text there stops the run,
  so a new one is read before it's added.
- **Each text once**: line ends, the spaces at lines' ends and blank lines at either end aside, identical texts are
  kept once (256 texts, 767 KB). The program carries them **compressed with zstd** (level 19) as
  `crates/lore/licences.zst`, **29.5 KB** (3 December 2026), committed: a build reads that file and nothing else, so
  building needs no network and no tool. `lore::licences` holds the form, written by xtask and read by the program.
- **Checked:** `cargo xtask notice --check` fails while the file isn't what `Cargo.lock` and the crates' files make,
  naming the crates that changed (step 3 above); a test fails while a crate in `NOTICE`'s list isn't carried, or a
  version carried isn't in `Cargo.lock`. **A new or updated dependency needs `cargo xtask notice`** before a release.

*Not taken:* a fourth release file (`THIRD-PARTY-LICENSES.html`), which the release workflow, `xtask` and the checks
that a release holds exactly three files and the sums would all have to allow; `cargo about generate` at build time
(a tool every build and CI would need, and its texts change with its version).

## Not yet

- **Code signing and notarization** (D3: too expensive). Every file is unsigned for Windows and signed only ad hoc on
  the Mac.
