//! The alert sound (picked 2026-12-03: the sound A, Two lamps; how it plays B, the system's own player,
//! no new crate). Windows plays it with its own PlaySound (winmm, from memory, without waiting: [`windows`]); a Mac
//! with `afplay`; Linux with `pw-play`, else `paplay`, else `aplay`, whichever is on the PATH, fed the WAV from a
//! file in the temporary folder. WAV alone, so it plays alike everywhere: the art store refuses any other sound.
//!
//! It never stands in the way: silent, and never an error, when no player is there or playing fails; one sound at a
//! time, never stacked (an alert while one plays makes no second); muted by `window.sound`. The window plays it as an
//! alert is raised (a crash, a FAULTED server, a server restarted again and again, a call for staff), once the boot
//! has ended if the alert came while it played.
//!
//! What's chosen and what's started go through [`Out`], so the tests play nothing: they hand in a stand-in.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[cfg(windows)]
mod windows;

/// How this computer plays a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    /// Windows' own PlaySound.
    Windows,
    /// A program on the PATH, fed a WAV file: its name, and what goes before the file.
    Program(&'static str, &'static [&'static str]),
    /// Nothing to play it with: silent.
    None,
}

/// The programs looked for, in order, on Linux and the other Unixes.
const LINUX: [(&str, &[&str]); 3] = [("pw-play", &[]), ("paplay", &[]), ("aplay", &["-q"])];

/// The player for system `os` (`std::env::consts::OS`'s word), `on_path` saying whether a program is there.
pub fn choose(os: &str, on_path: impl Fn(&str) -> bool) -> Player {
    match os {
        "windows" => Player::Windows,
        "macos" if on_path("afplay") => Player::Program("afplay", &[]),
        "macos" => Player::None,
        _ => LINUX.iter().find(|(name, _)| on_path(name)).map_or(Player::None, |(name, before)| Player::Program(name, before)),
    }
}

/// Whether a program called `name` is in one of the PATH's folders.
pub fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|folder| folder.join(name).is_file()))
}

/// How long a WAV plays, in seconds, from its header (2 s if it can't be read).
pub fn length(wav: &[u8]) -> f64 {
    let mut rate_bytes = None;
    let mut at = 12;
    while at + 8 <= wav.len() {
        let id = &wav[at..at + 4];
        let size = u32::from_le_bytes([wav[at + 4], wav[at + 5], wav[at + 6], wav[at + 7]]) as usize;
        let body = at + 8;
        if id == b"fmt " && body + 12 <= wav.len() {
            rate_bytes = Some(u32::from_le_bytes([wav[body + 8], wav[body + 9], wav[body + 10], wav[body + 11]]));
        }
        if id == b"data" {
            if let Some(rate) = rate_bytes.filter(|rate| *rate > 0) {
                return size.min(wav.len().saturating_sub(body)) as f64 / f64::from(rate);
            }
            break;
        }
        at = body + size + (size & 1);
    }
    2.0
}

/// Whether the bytes are a WAV (RIFF, WAVE): the one kind the window plays.
pub fn is_wav(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE")
}

/// What starts a sound: the system's player, or a test's stand-in.
pub trait Out {
    /// Starts `wav` playing with `player`, not waiting for it; why not, if it couldn't (said nowhere: a sound never
    /// stands in the way).
    fn start(&mut self, player: Player, wav: &[u8]) -> Result<(), String>;
}

/// The system's own player.
#[derive(Default)]
pub struct System {
    /// The program playing the last sound, reaped as the next one comes.
    child: Option<Child>,
    /// Where the sound's file goes for a player program: this Huragok's own data folder (only its owner's), so two
    /// Huragoks side by side never share it and no other account can put a file there.
    folder: Option<PathBuf>,
}

impl System {
    /// Its sound files in `folder` (the data folder).
    pub fn in_folder(folder: &Path) -> System {
        System { child: None, folder: Some(folder.to_path_buf()) }
    }
}

/// The WAV as a file a player program can open: `alert.wav` in `folder` (the data folder), written when its bytes aren't
/// the sound's already, never through a link. Before, it was a name every Huragok shared in the temporary folder, `/tmp`
/// on Linux, trusted by its length: another account could put its own file of that length there first, or a link that
/// made the window overwrite one of the host's files (the audit of 7 December 2026, G18 and H6). With no folder
/// (a window that isn't the program's), nothing is written.
fn file_for(wav: &[u8], folder: Option<&Path>) -> Result<PathBuf, String> {
    let folder = folder.ok_or("no folder of its own to put the sound in")?;
    let path = folder.join("alert.wav");
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_file() && std::fs::read(&path).is_ok_and(|now| now == wav) => return Ok(path),
        Ok(_) => std::fs::remove_file(&path).map_err(|error| error.to_string())?,
        Err(_) => {}
    }
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|error| error.to_string())?;
    std::io::Write::write_all(&mut file, wav).map_err(|error| error.to_string())?;
    Ok(path)
}

impl Out for System {
    fn start(&mut self, player: Player, wav: &[u8]) -> Result<(), String> {
        match player {
            Player::None => Err("nothing to play it with".into()),
            #[cfg(windows)]
            Player::Windows => windows::play(wav),
            #[cfg(not(windows))]
            Player::Windows => Err("PlaySound is Windows' own".into()),
            Player::Program(name, before) => {
                if let Some(child) = &mut self.child
                    && matches!(child.try_wait(), Ok(None))
                {
                    return Err("one is still playing".into());
                }
                let file = file_for(wav, self.folder.as_deref())?;
                let child = Command::new(name)
                    .args(before)
                    .arg(file)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|error| error.to_string())?;
                self.child = Some(child);
                Ok(())
            }
        }
    }
}

/// How a sound asked for went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Played {
    /// It's playing.
    Playing,
    /// Sounds are off (`window.sound`).
    Muted,
    /// One is playing still: never stacked.
    Busy,
    /// Nothing here plays sounds.
    NoPlayer,
    /// Its player couldn't start it: silent all the same.
    Failed,
}

/// The window's sounds: the player chosen, what starts it, and until when the last plays.
pub struct Sounds {
    player: Player,
    out: Box<dyn Out>,
    /// The window's clock until which the last sound plays.
    busy_until: f64,
}

impl Sounds {
    /// Sounds played by `player` through `out`.
    pub fn new(player: Player, out: Box<dyn Out>) -> Sounds {
        Sounds { player, out, busy_until: f64::NEG_INFINITY }
    }

    /// This computer's own player, as it's found now, its sound file (where a player program needs one) in `folder`,
    /// this Huragok's data folder.
    pub fn system_in(folder: &Path) -> Sounds {
        Sounds::new(choose(std::env::consts::OS, on_path), Box::new(System::in_folder(folder)))
    }

    /// No sound at all (a window that isn't the program's: the tests').
    pub fn silent() -> Sounds {
        Sounds::new(Player::None, Box::new(System::default()))
    }

    /// The player chosen.
    pub fn player(&self) -> Player {
        self.player
    }

    /// Plays `wav` at `now` (the window's clock) if sounds are `on`, nothing plays still, and there's a player.
    pub fn play(&mut self, wav: &[u8], on: bool, now: f64) -> Played {
        if !on {
            return Played::Muted;
        }
        if now < self.busy_until {
            return Played::Busy;
        }
        if self.player == Player::None {
            return Played::NoPlayer;
        }
        match self.out.start(self.player, wav) {
            Ok(()) => {
                self.busy_until = now + length(wav);
                Played::Playing
            }
            Err(_) => Played::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn each_system_gets_its_own_player_and_none_when_nothing_is_there() {
        let has = |names: &'static [&'static str]| move |name: &str| names.contains(&name);
        assert_eq!(choose("windows", has(&[])), Player::Windows, "PlaySound is always there");
        assert_eq!(choose("macos", has(&["afplay"])), Player::Program("afplay", &[]));
        assert_eq!(choose("macos", has(&[])), Player::None);
        assert_eq!(choose("linux", has(&["aplay", "paplay", "pw-play"])), Player::Program("pw-play", &[]), "PipeWire's first");
        assert_eq!(choose("linux", has(&["aplay", "paplay"])), Player::Program("paplay", &[]));
        assert_eq!(choose("linux", has(&["aplay"])), Player::Program("aplay", &["-q"]));
        assert_eq!(choose("freebsd", has(&["paplay"])), Player::Program("paplay", &[]));
        assert_eq!(choose("linux", has(&[])), Player::None);
        assert!(!on_path("huragok-no-such-player"));
    }

    /// G18 and H6: the sound's file is the data folder's own, its bytes compared (never its length), never written
    /// through a link.
    #[test]
    fn the_sound_file_is_the_data_folders_own_its_bytes_compared_and_never_written_through_a_link() {
        let folder = std::env::temp_dir().join(format!("huragok-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let wav = crate::theme::ALERT_SOUND.bytes;
        let path = file_for(wav, Some(&folder)).unwrap();
        assert_eq!(path, folder.join("alert.wav"));
        assert_eq!(std::fs::read(&path).unwrap(), wav);
        // Another file of the same length is replaced by the sound's own bytes
        std::fs::write(&path, vec![b'x'; wav.len()]).unwrap();
        file_for(wav, Some(&folder)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), wav);
        #[cfg(unix)]
        {
            let theirs = folder.join("someone-elses.txt");
            std::fs::write(&theirs, b"keep me").unwrap();
            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&theirs, &path).unwrap();
            file_for(wav, Some(&folder)).unwrap();
            assert_eq!(std::fs::read(&theirs).unwrap(), b"keep me", "never written through a link");
            assert_eq!(std::fs::read(&path).unwrap(), wav);
        }
        assert!(file_for(wav, None).is_err(), "no folder of its own: nothing written anywhere");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn two_lamps_is_a_wav_of_its_own_length() {
        let wav = crate::theme::ALERT_SOUND.bytes;
        assert!(is_wav(wav) && !is_wav(b"OggS\0\0\0\0\0\0\0\0"));
        assert!((length(wav) - 1.26).abs() < 0.01, "{}", length(wav));
        assert_eq!(length(b"RIFF\0\0\0\0WAVE"), 2.0, "a header that can't be read: 2 s");
    }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<Vec<Player>>>, bool);

    impl Out for Fake {
        fn start(&mut self, player: Player, _wav: &[u8]) -> Result<(), String> {
            if self.1 {
                return Err("it failed".into());
            }
            self.0.borrow_mut().push(player);
            Ok(())
        }
    }

    #[test]
    fn muted_by_window_sound_never_stacked_and_silent_when_nothing_can_play_it() {
        let wav = crate::theme::ALERT_SOUND.bytes;
        let fake = Fake::default();
        let mut sounds = Sounds::new(Player::Program("paplay", &[]), Box::new(fake.clone()));
        assert_eq!(sounds.play(wav, false, 1.0), Played::Muted);
        assert_eq!(sounds.play(wav, true, 1.0), Played::Playing);
        assert_eq!(sounds.play(wav, true, 1.5), Played::Busy, "one at a time");
        assert_eq!(sounds.play(wav, true, 2.3), Played::Playing, "once it has played");
        assert_eq!(fake.0.borrow().len(), 2);
        let mut none = Sounds::new(Player::None, Box::new(Fake::default()));
        assert_eq!(none.play(wav, true, 1.0), Played::NoPlayer);
        let mut failing = Sounds::new(Player::Windows, Box::new(Fake(Rc::default(), true)));
        assert_eq!(failing.play(wav, true, 1.0), Played::Failed);
        assert_eq!(failing.play(wav, true, 1.1), Played::Failed, "a failure holds nothing up");
        assert_eq!(Sounds::silent().player(), Player::None);
    }

    /// Plays Two lamps once on this computer, with its own player (run by hand: `cargo test -p gui --lib sound --
    /// --ignored`): the player found, and whether it started.
    #[test]
    #[ignore]
    fn plays_two_lamps_on_this_computer() {
        let player = choose(std::env::consts::OS, on_path);
        let started = System::in_folder(&std::env::temp_dir()).start(player, crate::theme::ALERT_SOUND.bytes);
        eprintln!("{player:?}: {started:?}");
        assert!(player == Player::None || started.is_ok(), "{started:?}");
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
}
