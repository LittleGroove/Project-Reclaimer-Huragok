//! Asking GitHub for a release and getting its file, checked before anything changes: its size within the limit and
//! as listed, GitHub's SHA-256 where the API gives one, and the program inside for this system ([`crate::unpack`]).

use sha2::{Digest, Sha256};

use crate::fetch::{Fetched, Fetcher};
use crate::github::{self, Asset, Release};
use crate::target::Target;
use crate::unpack::{self, Unpacked};

/// The release offered from `repository` at `api` (GitHub's, or a fake one): the latest, or with `beta` the highest
/// version among the newest. `None`: none yet.
pub async fn look(fetcher: &Fetcher, api: &str, repository: &str, beta: bool) -> Result<Option<Release>, String> {
    let answer = fetcher.api(&github::address(api, repository, beta)).await?;
    let data = match answer {
        Fetched::NotFound => None,
        Fetched::Body(body) => Some(serde_json::from_slice(&body).map_err(|_| "GitHub's answer wasn't JSON".to_string())?),
    };
    if beta { github::highest(data.as_ref(), repository) } else { github::latest(data.as_ref(), repository) }
}

/// This Huragok's own release offered from `repository` at `api`: the highest `rust-v` version, full releases only
/// unless `beta` ([`github::own`]). Never GitHub's "latest", which is the Python version's: the list is read page by
/// page, newest first, until a page holds one to offer or the list ends (at most [`github::PAGES`]), so a run of Python
/// releases ahead of this one's never hides it. `None`: none yet.
pub async fn own(fetcher: &Fetcher, api: &str, repository: &str, beta: bool) -> Result<Option<Release>, String> {
    let mut pages = Vec::new();
    for page in 1..=github::PAGES {
        let body = match fetcher.api(&github::page_address(api, repository, page)).await? {
            Fetched::NotFound => break,
            Fetched::Body(body) => body,
        };
        let data: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "GitHub's answer wasn't JSON".to_string())?;
        let listed = data.as_array().map_or(0, Vec::len);
        pages.push(data);
        let found = github::own(&pages[pages.len() - 1..], repository, beta).is_some();
        if found || listed < github::PER_PAGE as usize {
            break;
        }
    }
    Ok(github::own(&pages, repository, beta))
}

/// Whether `bytes` are what GitHub's `digest` (`sha256:…`) says; true when it gives none.
pub fn matches(bytes: &[u8], digest: Option<&str>) -> bool {
    let Some(digest) = digest else { return true };
    let Some(expected) = digest.trim().to_lowercase().strip_prefix("sha256:").map(str::to_string) else { return true };
    let actual: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    actual == expected
}

/// `asset` downloaded and checked, and the program out of it for `target`.
pub async fn program(fetcher: &Fetcher, asset: &Asset, target: Target) -> Result<Unpacked, String> {
    let bytes = fetcher.download(&asset.url, asset.size).await?;
    if !matches(&bytes, asset.digest.as_deref()) {
        return Err(format!("{} doesn't match GitHub's checksum; nothing was changed", asset.name));
    }
    unpack::unpack(&asset.name, &bytes, target.system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checksum_is_githubs_sha256_and_none_given_passes() {
        let digest = "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(matches(b"hello", Some(digest)));
        assert!(matches(b"hello", Some(&digest.to_uppercase().replace("SHA256", "sha256"))));
        assert!(!matches(b"hello!", Some(digest)));
        assert!(matches(b"anything", None));
        assert!(matches(b"anything", Some("md5:abc")), "only GitHub's SHA-256 is checked");
    }
}
