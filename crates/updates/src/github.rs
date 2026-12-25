//! GitHub's releases, read (the Python version's `latest_release` and `_release`): which release is offered, and what
//! it carries. Pure: the answers come in as JSON.
//!
//! - **This Huragok's own releases** ([`own`]): the repository is shared with the Python version (decided 24 December
//!   2026), so only `rust-v<version>` tags of 0.8.0 and up count, read from the list page by page, never from
//!   `/releases/latest` (the Python version's "Latest"). Without `beta`, full releases only; a beta published without
//!   GitHub's pre-release mark is still a beta. The highest version wins, drafts passed over.
//! - **Project Reclaimer's releases** ([`latest`], [`highest`]): without `beta`, `/releases/latest`, which never names a
//!   pre-release (a release whose tag is a beta, or that GitHub marks as one, is refused there with an error); with
//!   `beta`, the highest version of the newest 30, drafts and tags that aren't versions passed over.

use serde_json::Value;

use crate::version;

/// Huragok's own releases.
pub const HURAGOK: &str = "LittleGroove/Project-Reclaimer-Huragok";
/// Project Reclaimer's releases (the server program's own: Huragok never installs one, B4).
pub const RECLAIMER: &str = "ProjectReclaimer/project-reclaimer-releases";
/// GitHub's API, for real. Tests give a fake one on this computer.
pub const API: &str = "https://api.github.com";
/// How many releases are looked through with `beta`.
pub const LISTED: u32 = 30;

/// One file a release carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    /// Its name (`huragok.exe`).
    pub name: String,
    /// Where it's downloaded from.
    pub url: String,
    /// Its size in bytes, as GitHub lists it.
    pub size: Option<u64>,
    /// GitHub's SHA-256 of it (`sha256:…`), when GitHub gives one.
    pub digest: Option<String>,
}

/// A release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Its version (`0.8.0-beta.1`): the tag without its `v`.
    pub version: String,
    /// Its page on GitHub, with what changed.
    pub page: String,
    /// Its notes.
    pub notes: String,
    /// A pre-release on GitHub: offered only with `beta`.
    pub beta: bool,
    /// When it was published (seconds since 1970).
    pub published: Option<i64>,
    /// Its files.
    pub assets: Vec<Asset>,
}

fn text(data: &Value, key: &str) -> String {
    data.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// One release from GitHub's JSON.
pub fn release(data: &Value, repository: &str) -> Release {
    let tag = text(data, "tag_name");
    let page = Some(text(data, "html_url"))
        .filter(|page| !page.is_empty())
        .unwrap_or_else(|| format!("https://github.com/{repository}/releases"));
    let published = data
        .get("published_at")
        .and_then(Value::as_str)
        .and_then(|at| at.parse::<jiff::Timestamp>().ok())
        .map(|at| at.as_second());
    let assets = data
        .get("assets")
        .and_then(Value::as_array)
        .map(|assets| {
            assets
                .iter()
                .filter_map(|asset| {
                    let name = text(asset, "name");
                    let url = text(asset, "browser_download_url");
                    if name.is_empty() || url.is_empty() {
                        return None;
                    }
                    let size = asset.get("size").and_then(Value::as_u64).filter(|size| *size > 0);
                    let digest = Some(text(asset, "digest")).filter(|digest| !digest.is_empty());
                    Some(Asset { name, url, size, digest })
                })
                .collect()
        })
        .unwrap_or_default();
    Release {
        version: version::from_tag(&tag),
        page,
        notes: text(data, "body"),
        beta: data.get("prerelease").and_then(Value::as_bool).unwrap_or(false),
        published,
        assets,
    }
}

/// `/releases/latest`'s answer (`None`: a 404, no release yet): the newest full release. A tag that isn't a version
/// is an error, and so is a beta published as a full release: with `beta` off it's never offered.
pub fn latest(data: Option<&Value>, repository: &str) -> Result<Option<Release>, String> {
    let Some(data) = data.filter(|data| data.is_object()) else { return Ok(None) };
    let tag = text(data, "tag_name");
    let shown = if tag.is_empty() { "none".to_string() } else { tag.clone() };
    let prerelease = version::is_prerelease(&tag)
        .map_err(|_| format!("the newest release's tag ({shown}) isn't a version number"))?;
    if prerelease || data.get("prerelease").and_then(Value::as_bool) == Some(true) {
        return Err(format!(
            "the newest release, {shown}, is a beta published as a full release; with beta off it isn't offered (its \
             page on GitHub should say Pre-release)"
        ));
    }
    Ok(Some(release(data, repository)))
}

/// The newest releases' answer (`/releases?per_page=30`; `None`: a 404): the highest version among them, betas and
/// all, drafts and tags that aren't versions passed over. An error only when there are releases and none has a
/// version for a tag.
pub fn highest(data: Option<&Value>, repository: &str) -> Result<Option<Release>, String> {
    let published: Vec<&Value> = data
        .and_then(Value::as_array)
        .map(|list| list.iter().filter(|r| r.is_object() && r.get("draft").and_then(Value::as_bool) != Some(true)).collect())
        .unwrap_or_default();
    let best = published
        .iter()
        .filter_map(|data| version::key(&text(data, "tag_name")).ok().map(|key| (key, *data)))
        .max_by(|a, b| a.0.cmp(&b.0));
    match best {
        Some((_, data)) => Ok(Some(release(data, repository))),
        None if published.is_empty() => Ok(None),
        None => Err("none of the newest releases' tags is a version number".to_string()),
    }
}

/// How this Huragok's own releases are tagged: `rust-v<version>` (decided 24 December 2026). The Python Huragok shares
/// the repository and takes only `v0.7.x`; every Python version ever released passes a tag that isn't a version over
/// (and 0.7.2 anything from 0.8.0 on), so neither is ever offered the other's. Its releases are never GitHub's
/// "Latest" either: Python's ask for that.
pub const OWN_TAG: &str = "rust-v";
/// This Huragok's versions start here: below it, a release is the Python version's whatever its tag.
pub const OWN_FROM: [u64; 3] = [0, 8, 0];
/// How many releases one page of the list holds (GitHub's most).
pub const PER_PAGE: u32 = 100;
/// How many pages are read at most: past 1,000 of the Python version's releases, one of this Huragok's that old isn't
/// looked for.
pub const PAGES: u32 = 10;

/// The address of one page of `repository`'s releases, newest first.
pub fn page_address(api: &str, repository: &str, page: u32) -> String {
    format!("{}/repos/{repository}/releases?per_page={PER_PAGE}&page={page}", api.trim_end_matches('/'))
}

/// Whether a release (as GitHub lists it) is this Huragok's own: not a draft, tagged `rust-v`, and 0.8.0 or later (a
/// beta of 0.8.0 included). A Python release, whatever it's called, never is.
pub fn is_own(data: &Value) -> bool {
    if data.get("draft").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    let tag = text(data, "tag_name");
    let tagged = tag.get(..OWN_TAG.len()).is_some_and(|head| head.eq_ignore_ascii_case(OWN_TAG));
    tagged && version::parse(&version::from_tag(&tag)).is_ok_and(|numbers| numbers.as_slice() >= OWN_FROM.as_slice())
}

/// Whether a release is a beta: GitHub marks it a pre-release, or its tag names one (a beta published without the
/// mark is still one, and never offered with `beta` off).
fn is_beta(data: &Value) -> bool {
    data.get("prerelease").and_then(Value::as_bool) == Some(true)
        || version::is_prerelease(&version::from_tag(&text(data, "tag_name"))).unwrap_or(true)
}

/// The release offered from the pages read (`pages`, each GitHub's list): the highest version of this Huragok's own,
/// full releases only unless `beta`. `None`: none. One with no program for this computer is still offered, and said
/// so where it's offered ([`crate::target::asset_for`]), never installed.
pub fn own(pages: &[Value], repository: &str, beta: bool) -> Option<Release> {
    pages
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter(|data| data.is_object() && is_own(data) && (beta || !is_beta(data)))
        .filter_map(|data| version::key(&version::from_tag(&text(data, "tag_name"))).ok().map(|key| (key, data)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, data)| release(data, repository))
}

/// The address asked for the release offered: the latest, or with `beta` the newest [`LISTED`].
pub fn address(api: &str, repository: &str, beta: bool) -> String {
    let api = api.trim_end_matches('/');
    if beta {
        format!("{api}/repos/{repository}/releases?per_page={LISTED}")
    } else {
        format!("{api}/repos/{repository}/releases/latest")
    }
}

/// The first few lines of a release's notes, for the log and the window (headings left out).
pub fn summary(notes: &str, lines: usize) -> Vec<String> {
    let kept: Vec<String> = notes
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .map(str::to_string)
        .collect();
    let mut out: Vec<String> = kept.iter().take(lines).cloned().collect();
    if kept.len() > lines {
        out.push("…".to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(tag: &str) -> Value {
        json!({
            "tag_name": tag, "html_url": format!("https://github.com/x/y/releases/tag/{tag}"), "body": "",
            "assets": [{"name": "huragok.exe", "browser_download_url": format!("https://x/{tag}/huragok.exe")}]
        })
    }

    #[test]
    fn githubs_answer_is_read_with_its_assets_sizes_and_checksums() {
        // test_updates.py::test_reading_githubs_answer
        let answer = json!({
            "tag_name": "v1.2.3", "html_url": "https://github.com/x/y/releases/tag/v1.2.3", "body": "notes",
            "published_at": "2026-11-25T18:03:00Z",
            "assets": [
                {"name": "SHA256SUMS", "browser_download_url": "a"},
                {"name": "huragok.exe", "browser_download_url": "https://x/h.exe", "size": 42, "digest": "sha256:abc"},
                {"name": "no address"}
            ]
        });
        let found = latest(Some(&answer), "x/y").unwrap().unwrap();
        assert_eq!((found.version.as_str(), found.notes.as_str(), found.beta), ("1.2.3", "notes", false));
        assert_eq!(found.published, Some(1_795_629_780));
        assert_eq!(found.assets.len(), 2, "one with no address is left out");
        assert_eq!(found.assets[1], Asset { name: "huragok.exe".into(), url: "https://x/h.exe".into(), size: Some(42), digest: Some("sha256:abc".into()) });
        assert_eq!(latest(None, "x/y").unwrap(), None, "no release yet");
        let bare = latest(Some(&json!({"tag_name": "v1.0"})), "x/y").unwrap().unwrap();
        assert_eq!(bare.page, "https://github.com/x/y/releases");
    }

    #[test]
    fn beta_takes_the_newest_release_betas_and_all_and_only_then() {
        // test_updates.py::test_beta_takes_the_newest_release_betas_and_all_and_only_then
        let mut beta = one("v0.5.1-beta.2");
        beta["prerelease"] = json!(true);
        let mut draft = one("v0.6.0");
        draft["draft"] = json!(true);
        let mut earlier = one("v0.5.1-beta.1");
        earlier["prerelease"] = json!(true);
        let mut listed = vec![beta, draft, one("nightly"), one("v0.5.0"), earlier];
        let full = latest(Some(&one("v0.5.0")), "x/y").unwrap().unwrap();
        assert_eq!((full.version.as_str(), full.beta), ("0.5.0", false));
        let found = highest(Some(&Value::from(listed.clone())), "x/y").unwrap().unwrap();
        assert_eq!((found.version.as_str(), found.beta), ("0.5.1-beta.2", true), "the draft's higher version is passed over");
        assert_eq!(found.assets[0].url, "https://x/v0.5.1-beta.2/huragok.exe");
        listed.push(one("v0.5.1"));
        assert_eq!(highest(Some(&Value::from(listed)), "x/y").unwrap().unwrap().version, "0.5.1", "a full release passes its betas");
        let none = highest(Some(&json!([one("nightly")])), "x/y").unwrap_err();
        assert_eq!(none, "none of the newest releases' tags is a version number");
        assert_eq!(highest(Some(&json!([])), "x/y").unwrap(), None);
        assert_eq!(highest(None, "x/y").unwrap(), None);
    }

    #[test]
    fn a_beta_published_as_a_full_release_isnt_offered_with_beta_off() {
        // test_updates.py::test_a_beta_published_as_a_full_release_isnt_offered_with_beta_off
        let refused = latest(Some(&one("v0.5.1-beta.1")), "x/y").unwrap_err();
        assert!(refused.contains("v0.5.1-beta.1, is a beta published as a full release"), "{refused}");
        let mut marked = one("v0.5.1");
        marked["prerelease"] = json!(true);
        assert!(latest(Some(&marked), "x/y").unwrap_err().contains("is a beta published as a full release"), "GitHub's mark counts too");
    }

    #[test]
    fn a_release_tag_that_isnt_a_version_is_an_error_not_a_crash() {
        // test_updates.py::test_a_release_tag_that_isnt_a_version_is_an_error_not_a_crash
        let refused = latest(Some(&json!({"tag_name": "huragok-0.3.0", "assets": []})), "x/y").unwrap_err();
        assert_eq!(refused, "the newest release's tag (huragok-0.3.0) isn't a version number");
        assert!(latest(Some(&json!({"assets": []})), "x/y").unwrap_err().contains("(none)"));
    }

    #[test]
    fn the_address_asked_depends_on_beta() {
        assert_eq!(address("https://api.github.com/", HURAGOK, false), "https://api.github.com/repos/LittleGroove/Project-Reclaimer-Huragok/releases/latest");
        assert_eq!(address("http://127.0.0.1:9", "x/y", true), "http://127.0.0.1:9/repos/x/y/releases?per_page=30");
    }

    #[test]
    fn a_releases_notes_are_summed_up_without_headings() {
        let notes = "## What's new\n- Better things\n\n- More\n# Heading\n- a\n- b\n- c\n- d\n- e";
        let lines = summary(notes, 6);
        assert_eq!(lines, ["- Better things", "- More", "- a", "- b", "- c", "- d", "…"]);
    }
}
