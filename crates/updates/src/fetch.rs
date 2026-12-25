//! Asking GitHub (the Python version's `core/web.py` `fetch`): one way to fetch, with the same limits and the same
//! errors for every answer. Over https, as the Discord bot's web client (rustls, the system's certificates); plain
//! http only where the address says so (a fake GitHub on this computer, in tests).
//!
//! - An answer is taken whole or not at all: one cut short (fewer bytes than it promised, or than GitHub listed for
//!   the asset) is an error, and so is one larger than the limit, refused before it's read when it says so up front.
//! - GitHub's downloads answer with a redirect to where the file is kept: followed, a few at most, never from https
//!   down to http.
//! - A 404 is "nothing there" (no release yet), never an error.

use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

/// How long GitHub's API gets to answer.
pub const API_WAIT: Duration = Duration::from_secs(20);
/// How long a download gets.
pub const DOWNLOAD_WAIT: Duration = Duration::from_secs(600);
/// The most an API answer may be.
pub const MOST_ANSWER: u64 = 5_000_000;
/// The most a release's file may be: Huragok's program is about 30 MB (26 MB with the window, D10's as built).
pub const MOST_DOWNLOAD: u64 = 200_000_000;
/// Redirects followed at most.
const MOST_REDIRECTS: usize = 5;

type Web = Client<hyper_rustls::HttpsConnector<HttpConnector>, Empty<Bytes>>;

/// What came of asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The answer, whole.
    Body(Vec<u8>),
    /// A 404: nothing there.
    NotFound,
}

/// Asks GitHub. One per look; cheap to make.
#[derive(Clone)]
pub struct Fetcher {
    web: Web,
    agent: String,
}

impl std::fmt::Debug for Fetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetcher").field("agent", &self.agent).finish_non_exhaustive()
    }
}

impl Fetcher {
    /// A web client saying it's `huragok/<version>`. Must be made inside a tokio runtime.
    pub fn new(version: &str) -> Result<Fetcher, String> {
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .try_with_platform_verifier()
            .map_err(|error| format!("couldn't read this computer's certificates: {error}"))?
            .https_or_http()
            .enable_http1()
            .build();
        Ok(Fetcher { web: Client::builder(TokioExecutor::new()).build(https), agent: format!("huragok/{version}") })
    }

    /// GitHub's API: JSON, [`MOST_ANSWER`] at most.
    pub async fn api(&self, url: &str) -> Result<Fetched, String> {
        self.get(url, "application/vnd.github+json", MOST_ANSWER, None, API_WAIT).await
    }

    /// A release's file: [`MOST_DOWNLOAD`] at most, exactly `size` bytes when GitHub listed one.
    pub async fn download(&self, url: &str, size: Option<u64>) -> Result<Vec<u8>, String> {
        match self.get(url, "application/octet-stream", MOST_DOWNLOAD, size, DOWNLOAD_WAIT).await? {
            Fetched::Body(body) => Ok(body),
            Fetched::NotFound => Err(format!("GitHub answered 404 Not Found for {url}; nothing was changed")),
        }
    }

    /// One answer, whole, following redirects.
    pub async fn get(&self, url: &str, accept: &str, limit: u64, size: Option<u64>, wait: Duration) -> Result<Fetched, String> {
        let mut url = url.to_string();
        for _ in 0..=MOST_REDIRECTS {
            let request = http::Request::builder()
                .method(http::Method::GET)
                .uri(&url)
                .header(http::header::USER_AGENT, &self.agent)
                .header(http::header::ACCEPT, accept)
                .header("X-GitHub-Api-Version", "2022-11-28")
                .body(Empty::<Bytes>::new())
                .map_err(|error| format!("couldn't ask for {url}: {error}"))?;
            let response = match tokio::time::timeout(wait, self.web.request(request)).await {
                Ok(Ok(response)) => response,
                Ok(Err(error)) => return Err(format!("couldn't reach GitHub: {}", plain_error(&error))),
                Err(_) => return Err(format!("GitHub didn't answer within {} s", wait.as_secs())),
            };
            let status = response.status();
            if status.is_redirection() {
                let Some(next) = response.headers().get(http::header::LOCATION).and_then(|v| v.to_str().ok()) else {
                    return Err(format!("GitHub answered {status} with nowhere to go for {url}"));
                };
                let next = joined(&url, next);
                if url.starts_with("https://") && !next.starts_with("https://") {
                    return Err(format!("GitHub sent {url} on to {next}, which isn't https; nothing was changed"));
                }
                url = next;
                continue;
            }
            if status == http::StatusCode::NOT_FOUND {
                return Ok(Fetched::NotFound);
            }
            if !status.is_success() {
                return Err(format!("GitHub answered {status} for {url}"));
            }
            let promised = response
                .headers()
                .get(http::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            if promised.is_some_and(|promised| promised > limit) || size.is_some_and(|size| size > limit) {
                return Err(format!("{url} is larger than {} MB; nothing was changed", limit / 1_000_000));
            }
            let collected = tokio::time::timeout(wait, Limited::new(response.into_body(), limit as usize + 1).collect()).await;
            let body = match collected {
                Ok(Ok(body)) => body.to_bytes().to_vec(),
                Ok(Err(error)) if error.is::<http_body_util::LengthLimitError>() => {
                    return Err(format!("{url} is larger than {} MB; nothing was changed", limit / 1_000_000));
                }
                Ok(Err(_)) => return Err(format!("the download from {url} broke off; nothing was changed")),
                Err(_) => return Err(format!("the download from {url} took longer than {} s; nothing was changed", wait.as_secs())),
            };
            if body.len() as u64 > limit {
                return Err(format!("{url} is larger than {} MB; nothing was changed", limit / 1_000_000));
            }
            if let Some(expected) = size.or(promised)
                && body.len() as u64 != expected
            {
                return Err(format!("the download from {url} stopped after {} of {expected} bytes; nothing was changed", body.len()));
            }
            return Ok(Fetched::Body(body));
        }
        Err(format!("GitHub sent {url} on more than {MOST_REDIRECTS} times"))
    }
}

/// An error's own words and its cause's, as said.
fn plain_error(error: &dyn std::error::Error) -> String {
    let mut said = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let words = cause.to_string();
        if !said.contains(&words) {
            said.push_str(": ");
            said.push_str(&words);
        }
        source = cause.source();
    }
    said
}

/// A redirect's address, made whole against the one it came from.
fn joined(from: &str, location: &str) -> String {
    if location.starts_with("http://") || location.starts_with("https://") {
        return location.to_string();
    }
    let scheme_end = from.find("://").map_or(0, |at| at + 3);
    let host_end = from[scheme_end..].find('/').map_or(from.len(), |at| scheme_end + at);
    if location.starts_with('/') {
        format!("{}{location}", &from[..host_end])
    } else {
        let folder_end = from.rfind('/').filter(|at| *at >= host_end).map_or(from.len(), |at| at + 1);
        let base = &from[..folder_end];
        if base.ends_with('/') { format!("{base}{location}") } else { format!("{base}/{location}") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_is_made_whole_against_where_it_came_from() {
        assert_eq!(joined("https://github.com/a/b/c", "https://objects.example/x"), "https://objects.example/x");
        assert_eq!(joined("http://127.0.0.1:9/download/a", "/files/b"), "http://127.0.0.1:9/files/b");
        assert_eq!(joined("http://127.0.0.1:9/download/a", "b"), "http://127.0.0.1:9/download/b");
        assert_eq!(joined("http://127.0.0.1:9", "b"), "http://127.0.0.1:9/b");
    }
}
