//! Versions, as the releases are tagged and the program calls itself (the Python version's `core/web.py`: its
//! `parse_version`, `version_key`, `same_version` and `is_prerelease`, whose tests are the spec).
//!
//! A pre-release comes before the release it leads up to, however it's written (`-beta.2`, `b2`, `.beta2`,
//! `-BETA-2`); a word that isn't known counts as the earliest kind; `+build` is never part of the order. So
//! `0.5.0-beta.1 < 0.5.0-beta.2 < 0.5.0-rc.1 < 0.5.0 < 0.5.1-beta.1`, and `0.8.0-dev` (a build of 0.8.0 before its
//! release) comes before every beta of 0.8.0.

use std::cmp::Ordering;

/// A full release comes after every pre-release of its numbers.
const FINAL: u8 = 4;

/// How a pre-release's word ranks among the others (PEP 440's and SemVer's names).
const PRE_RELEASES: [(&str, u8); 9] =
    [("dev", 0), ("a", 1), ("alpha", 1), ("b", 2), ("beta", 2), ("c", 3), ("pre", 3), ("preview", 3), ("rc", 3)];

/// A version's place in the order: its numbers, then what kind of release it is, then that kind's number.
#[derive(Clone, Debug)]
pub struct Key {
    numbers: Vec<u64>,
    stage: u8,
    step: u64,
}

impl Key {
    /// A pre-release (a beta), not a full release.
    pub fn is_prerelease(&self) -> bool {
        self.stage != FINAL
    }

    /// Its numbers, trailing zeros left off (`0.10.0` is `0.10`).
    fn plain(&self) -> &[u64] {
        let mut end = self.numbers.len();
        while end > 1 && self.numbers[end - 1] == 0 {
            end -= 1;
        }
        &self.numbers[..end]
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Key) -> Ordering {
        self.plain().cmp(other.plain()).then(self.stage.cmp(&other.stage)).then(self.step.cmp(&other.step))
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Key) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Equal as ordered: `0.10` is `0.10.0`.
impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Key {}

/// `v0.10.2` -> `[0, 10, 2]`, with the rest of the text after the numbers; `None` when it doesn't start with one.
fn numbers(text: &str) -> Option<(Vec<u64>, &str)> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let mut numbers = Vec::new();
    let mut rest = text;
    loop {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            break;
        }
        numbers.push(rest[..digits].parse::<u64>().ok()?);
        rest = &rest[digits..];
        match rest.strip_prefix('.') {
            Some(after) if after.starts_with(|c: char| c.is_ascii_digit()) => rest = after,
            _ => break,
        }
    }
    (!numbers.is_empty()).then_some((numbers, rest))
}

/// A version's numbers: `v0.10.2` -> `[0, 10, 2]`, `1.0.0-beta` -> `[1, 0, 0]`. An error says it isn't a version.
pub fn parse(text: &str) -> Result<Vec<u64>, String> {
    numbers(text).map(|(numbers, _)| numbers).ok_or_else(|| format!("'{text}' isn't a version number"))
}

/// A version's place in the order; an error says it isn't a version.
pub fn key(text: &str) -> Result<Key, String> {
    let (numbers, rest) = numbers(text).ok_or_else(|| format!("'{text}' isn't a version number"))?;
    let rest = rest.split('+').next().unwrap_or("").trim().to_lowercase();
    if rest.is_empty() {
        return Ok(Key { numbers, stage: FINAL, step: 0 });
    }
    // `[-._]?([a-z]+)[-._]?(\d*)`
    let mut rest = rest.as_str();
    rest = rest.strip_prefix(['-', '.', '_']).unwrap_or(rest);
    let letters = rest.bytes().take_while(u8::is_ascii_lowercase).count();
    if letters == 0 {
        return Ok(Key { numbers, stage: 0, step: 0 });
    }
    let word = &rest[..letters];
    let mut after = &rest[letters..];
    after = after.strip_prefix(['-', '.', '_']).unwrap_or(after);
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    let step = after[..digits].parse::<u64>().unwrap_or(0);
    let stage = PRE_RELEASES.iter().find(|(name, _)| *name == word).map_or(0, |(_, stage)| *stage);
    Ok(Key { numbers, stage, step })
}

/// Whether `text` is a pre-release (a beta); an error when it isn't a version.
pub fn is_prerelease(text: &str) -> Result<bool, String> {
    key(text).map(|key| key.is_prerelease())
}

/// One version however each is spelled (a release's tag `v0.5.1-beta.1`, the program's `0.5.1b1`); two that aren't
/// versions are the same only as the same text.
pub fn same(one: &str, other: &str) -> bool {
    match (key(one), key(other)) {
        (Ok(a), Ok(b)) => a == b,
        _ => one.trim() == other.trim(),
    }
}

/// `release` is newer than `current`; false when either isn't a version.
pub fn newer(release: &str, current: &str) -> bool {
    matches!((key(release), key(current)), (Ok(a), Ok(b)) if a > b)
}

/// A tag as the version it names: `v0.8.0-beta.1` -> `0.8.0-beta.1`, and this Huragok's own `rust-v0.8.0` -> `0.8.0`.
pub fn from_tag(tag: &str) -> String {
    let tag = tag.trim();
    let tag = match tag.get(..5) {
        Some(head) if head.eq_ignore_ascii_case("rust-") => &tag[5..],
        _ => tag,
    };
    tag.strip_prefix(['v', 'V']).unwrap_or(tag).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_names_its_version_this_ones_rust_v_too() {
        assert_eq!(from_tag("v0.8.0-beta.1"), "0.8.0-beta.1");
        assert_eq!(from_tag("rust-v0.8.0"), "0.8.0");
        assert_eq!(from_tag(" Rust-V1.2.3 "), "1.2.3");
        assert_eq!(from_tag("0.7.2"), "0.7.2");
        assert_eq!(from_tag("rusty"), "rusty", "not a prefix it knows: left as it is");
    }

    #[test]
    fn versions_are_numbers_not_text() {
        // test_updates.py::test_versions
        assert_eq!(parse("v0.10.2").unwrap(), [0, 10, 2]);
        assert_eq!(parse("1.2").unwrap(), [1, 2]);
        assert_eq!(parse("1.0.0-beta").unwrap(), [1, 0, 0]);
        assert!(newer("99.0.0", "0.1.0") && !newer("0.1.0", "0.1.0"));
        assert!(!newer("0.9.0", "0.10.0"), "numbers, not text");
        assert!(parse("latest").is_err() && key("huragok-0.3.0").is_err());
    }

    #[test]
    fn a_beta_comes_before_its_release_however_its_written() {
        // test_updates.py::test_a_beta_comes_before_its_release_however_its_written
        let order = [
            "0.4.9", "0.5.0-dev", "0.5.0a1", "0.5.0-beta.1", "0.5.0b2", "0.5.0-beta.10", "v0.5.0-rc.1", "0.5.0",
            "0.5.1-beta.1", "0.5.1", "0.10.0-beta",
        ];
        let mut sorted = order.to_vec();
        sorted.sort_by_key(|v| key(v).unwrap());
        assert_eq!(sorted, order);
        assert!(same("0.5.0-beta.2", "0.5.0b2") && same("0.5.0b2", "0.5.0.beta2") && same("0.5.0.beta2", "0.5.0-BETA-2"));
        assert!(same("0.5.0+build.7", "0.5.0"), "build data never orders");
        assert!(is_prerelease("0.5.1-beta.1").unwrap() && is_prerelease("0.5.1b1").unwrap());
        assert!(!is_prerelease("v0.5.1").unwrap());
        assert!(newer("0.5.0", "0.5.0-beta.3"), "a beta tester gets the full release");
        assert!(!newer("0.5.0", "0.5.1-beta.1"), "and isn't taken back to it by beta off");
        assert!(!newer("0.5.0-beta.3", "0.5.0"));
    }

    #[test]
    fn this_builds_dev_version_comes_before_every_beta_and_trailing_zeros_dont_count() {
        assert!(newer("0.8.0-beta.1", "0.8.0-dev"));
        assert!(newer("0.8.0", "0.8.0-dev"));
        assert!(newer("0.8.0-dev", "0.7.9"));
        assert!(same("0.10", "0.10.0") && !newer("0.10.0", "0.10"));
        assert_eq!(from_tag("v0.8.0-beta.1"), "0.8.0-beta.1");
        assert_eq!(from_tag(" 1.0 "), "1.0");
    }

    #[test]
    fn two_that_arent_versions_are_the_same_only_as_the_same_text() {
        assert!(same("nightly", "nightly") && !same("nightly", "nightly2"));
        assert!(!newer("nightly", "0.1.0") && !newer("0.1.0", "nightly"));
    }
}
