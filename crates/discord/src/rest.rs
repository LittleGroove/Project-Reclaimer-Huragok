//! Discord's web API, as the bot asks it: a [`Call`] (one request, the API version always named), and what came of it
//! as an [`Outcome`], judged the way the Python version's `rest.py` learned to judge it:
//!
//! - **Every request names the API version** (twilight's client puts `/api/v10/` on every path). Without one,
//!   `retry_after` comes back in milliseconds: 1.6 seconds was read as 27 minutes.
//! - **A 429's `retry_after` is in seconds**, to the millisecond; then `Retry-After`; then 5 s. It holds the whole bot
//!   when Discord says it's global, or when its answer can't be read (a Cloudflare page in front of Discord).
//! - **A page that isn't Discord's** (Cloudflare's, a cut-off body) or a 5xx is "unreachable", never a refusal: it
//!   says nothing about what the bot may do.
//! - **A 401 with the token** means the token's bad; without it (an interaction's answer), it's that request's.
//! - A token, or an interaction's token, never goes into what's said: a [`Call`] is described by its `what`.

use serde_json::{Value, json};

/// A file sent with a post (D21: a game's kill feed and its theater film). Its bytes are shared, so a call kept for
/// another try costs nothing more. Discord gives it back as an attachment whose address expires: only the message's
/// channel and ID are ever kept, never that address.
#[derive(Clone, PartialEq, Eq)]
pub struct File {
    /// Its name as Discord shows it.
    pub name: String,
    /// What's in it.
    pub bytes: bytes::Bytes,
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({} bytes)", self.name, self.bytes.len())
    }
}

impl File {
    /// A file called `name`.
    pub fn new(name: &str, bytes: impl Into<bytes::Bytes>) -> File {
        // A name is one word of a form's header: no quotes, no line breaks, no folders
        let name: String = name.chars().map(|c| if c == '"' || c == '/' || c == '\\' || c.is_control() { '_' } else { c }).collect();
        File { name: if name.trim().is_empty() { "file".to_owned() } else { name }, bytes: bytes.into() }
    }

    /// Its size in bytes.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Nothing in it.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// How a request asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Method {
    /// Read.
    Get,
    /// Make.
    Post,
    /// Change.
    Patch,
    /// Put in place.
    Put,
    /// Take away.
    Delete,
}

impl Method {
    /// Its word.
    pub const fn word(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Patch => "PATCH",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
        }
    }
}

/// One request to Discord.
#[derive(Clone, PartialEq)]
pub struct Call {
    /// How.
    pub method: Method,
    /// Where, after `/api/v10/`: `channels/123/messages`. May hold an interaction's token: never said.
    pub path: String,
    /// What's sent, as JSON.
    pub body: Option<Value>,
    /// Why, for the Discord's audit log.
    pub reason: Option<String>,
    /// Sent with the bot's token (an interaction's answer and its follow-ups needn't be).
    pub auth: bool,
    /// Files sent with it (then the body goes as `payload_json` in a multipart form).
    pub files: Vec<File>,
    /// A download from Discord's own store of files (a clip sent with /report): `path` is its whole address there,
    /// and its bytes come back as [`Outcome::Fetched`].
    pub fetch: bool,
}

impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // An interaction's path has its token in it: only its start is shown
        let shown: String = self.path.split('/').map(|part| if part.len() > 40 { "…" } else { part }).collect::<Vec<_>>().join("/");
        write!(f, "{} {shown}", self.method.word())
    }
}

/// What's sent to Discord, every text in it as it may be sent: never naming this computer or its account (decided
/// 24 December 2026: `process::private`), whatever part of Huragok wrote it.
pub fn hidden(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(process::private::hide(text).into_owned()),
        Value::Array(items) => Value::Array(items.iter().map(hidden).collect()),
        Value::Object(fields) => Value::Object(fields.iter().map(|(name, value)| (name.clone(), hidden(value))).collect()),
        other => other.clone(),
    }
}

impl Call {
    /// A request with the bot's token.
    pub fn new(method: Method, path: impl Into<String>, body: Option<Value>) -> Call {
        Call { method, path: path.into(), body, reason: None, auth: true, files: Vec::new(), fetch: false }
    }

    /// A file Discord keeps (an attachment's `url`), downloaded: never with the bot's token, and only from Discord's
    /// own addresses (see [`is_discords_file`]).
    pub fn fetch(url: &str) -> Call {
        Call { method: Method::Get, path: url.to_owned(), body: None, reason: None, auth: false, files: Vec::new(), fetch: true }
    }

    /// With these files attached (see [`crate::Bot::attach`] for what fits).
    pub fn with_files(mut self, files: Vec<File>) -> Call {
        self.files = files;
        self
    }

    /// The multipart form a call with files is sent as: its content type, and its bytes. The body is `payload_json`
    /// with an `attachments` list naming each file, and each file is `files[n]`, as Discord's API takes them.
    pub fn multipart(&self, boundary: &str) -> (String, Vec<u8>) {
        let mut payload = self.body.as_ref().map(hidden).unwrap_or_else(|| json!({}));
        // An interaction's answer names its files in its message (`data`), as Discord reads one
        let answer = payload.get("type").is_some() && payload.get("data").is_some_and(Value::is_object);
        let named = if answer { &mut payload["data"] } else { &mut payload };
        if let Some(object) = named.as_object_mut() {
            let listed: Vec<Value> = self.files.iter().enumerate().map(|(n, f)| json!({"id": n, "filename": f.name})).collect();
            object.insert("attachments".to_owned(), Value::Array(listed));
        }
        let mut out = Vec::new();
        out.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n").as_bytes());
        out.extend_from_slice(payload.to_string().as_bytes());
        out.extend_from_slice(b"\r\n");
        for (n, file) in self.files.iter().enumerate() {
            out.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"files[{n}]\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n", file.name).as_bytes(),
            );
            out.extend_from_slice(&file.bytes);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={boundary}"), out)
    }

    /// A read.
    pub fn get(path: impl Into<String>) -> Call {
        Call::new(Method::Get, path, None)
    }

    /// With a reason for the audit log.
    pub fn because(mut self, reason: &str) -> Call {
        self.reason = Some(reason.chars().take(400).collect());
        self
    }

    /// Without the bot's token.
    pub fn without_token(mut self) -> Call {
        self.auth = false;
        self
    }
}

/// What came of a request.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It was done.
    Done {
        /// Discord's status.
        status: u16,
        /// What came back (`Null` for nothing).
        data: Value,
        /// Requests left in this rate limit.
        remaining: Option<i64>,
        /// Seconds until it fills again.
        reset_after: Option<f64>,
    },
    /// 429: nothing may be sent into this until `retry_after` is over.
    SlowDown {
        /// Seconds.
        retry_after: f64,
        /// The whole bot (or this computer, by address), not one channel.
        everything: bool,
    },
    /// No answer, or Discord's own trouble (5xx, a page that isn't Discord's): worth trying again later.
    Unreachable(String),
    /// Discord understood and won't: asking again won't help.
    Refused {
        /// 400, 403, 404…
        status: u16,
        /// Discord's own code (50001 Missing Access, 30046 too many edits…).
        code: i64,
        /// Discord's words.
        text: String,
    },
    /// 401 with the token: it isn't, or is no longer, a bot's.
    BadToken(String),
    /// A download's bytes (a [`Call::fetch`]).
    Fetched(Vec<u8>),
}

/// Whether an address is one of Discord's own stores of files: the only places a download goes.
pub fn is_discords_file(url: &str) -> bool {
    ["https://cdn.discordapp.com/", "https://media.discordapp.net/"].iter().any(|start| url.starts_with(start))
}

impl Outcome {
    /// Whether it was done.
    pub fn ok(&self) -> bool {
        matches!(self, Outcome::Done { .. } | Outcome::Fetched(_))
    }

    /// What came back, if it was done.
    pub fn data(&self) -> Option<&Value> {
        match self {
            Outcome::Done { data, .. } => Some(data),
            _ => None,
        }
    }

    /// Discord's code for a refusal (0 for anything else).
    pub fn code(&self) -> i64 {
        match self {
            Outcome::Refused { code, .. } => *code,
            _ => 0,
        }
    }

    /// The status of a refusal (0 for anything else).
    pub fn status(&self) -> u16 {
        match self {
            Outcome::Refused { status, .. } => *status,
            Outcome::BadToken(_) => 401,
            _ => 0,
        }
    }

    /// In the host's words.
    pub fn said(&self) -> String {
        match self {
            Outcome::Done { status, .. } => format!("done ({status})"),
            Outcome::SlowDown { retry_after, everything } => {
                format!("Discord asked Huragok to slow down for {retry_after:.1} s{}", if *everything { " (everything)" } else { "" })
            }
            Outcome::Unreachable(why) => why.clone(),
            Outcome::Refused { text, .. } => text.clone(),
            Outcome::BadToken(why) => format!("Discord refused the token: {why}"),
            Outcome::Fetched(bytes) => format!("downloaded ({} bytes)", bytes.len()),
        }
    }
}

/// Discord's codes the bot answers on purpose.
pub mod codes {
    /// The message is gone.
    pub const UNKNOWN_MESSAGE: i64 = 10008;
    /// The interaction is gone (answered too late: Discord gives 3 seconds).
    pub const UNKNOWN_INTERACTION: i64 = 10062;
    /// The bot can't see it.
    pub const MISSING_ACCESS: i64 = 50001;
    /// Someone else's message.
    pub const NOT_YOURS: i64 = 50005;
    /// They don't take DMs from here.
    pub const NO_DMS: i64 = 50007;
    /// The bot's role lacks a permission.
    pub const MISSING_PERMISSIONS: i64 = 50013;
    /// A long-lived message edited too often: "try again later".
    pub const TOO_MANY_EDITS: i64 = 30046;
    /// Already answered.
    pub const ALREADY_ANSWERED: i64 = 40060;
    /// A thread exists for this message already.
    pub const THREAD_ALREADY: i64 = 160004;
}

/// What a status and a body mean, as the Python version's `rest.send` judged them. `token`: the bot's token was sent.
/// `header`: an answer's header by its name (lower case), when it can be read.
pub fn judge(status: u16, body: &[u8], token: bool, header: &dyn Fn(&str) -> Option<String>) -> Outcome {
    let number = |text: Option<String>| text.and_then(|t| t.trim().parse::<f64>().ok()).filter(|n| n.is_finite());
    if (200..300).contains(&status) {
        let data = if body.iter().all(u8::is_ascii_whitespace) {
            Value::Null
        } else {
            match serde_json::from_slice::<Value>(body) {
                Ok(data) => data,
                Err(_) => return Outcome::Unreachable("Discord's answer couldn't be read".to_owned()),
            }
        };
        return Outcome::Done {
            status,
            data,
            remaining: number(header("x-ratelimit-remaining")).map(|n| n as i64),
            reset_after: number(header("x-ratelimit-reset-after")),
        };
    }
    let parsed: Option<serde_json::Map<String, Value>> = serde_json::from_slice::<Value>(body).ok().and_then(|v| v.as_object().cloned());
    let text = parsed
        .as_ref()
        .and_then(|p| p.get("message").and_then(Value::as_str))
        .map_or_else(|| format!("Discord answered {status}"), |m| format!("{m} ({status})"));
    let code = parsed.as_ref().and_then(|p| p.get("code")).and_then(Value::as_i64).unwrap_or(0);
    if status == 401 && token {
        return Outcome::BadToken(text);
    }
    if status == 429 {
        let retry_after = parsed
            .as_ref()
            .and_then(|p| p.get("retry_after"))
            .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .filter(|n| n.is_finite() && *n >= 0.0)
            .or_else(|| number(header("retry-after")))
            .unwrap_or(5.0);
        let global = parsed.as_ref().and_then(|p| p.get("global")).and_then(Value::as_bool).unwrap_or(false);
        let scope = header("x-ratelimit-scope").unwrap_or_default();
        return Outcome::SlowDown { retry_after, everything: global || scope == "global" || parsed.is_none() };
    }
    let discords = body.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{');
    if status >= 500 || !discords {
        return Outcome::Unreachable(format!("Discord is having trouble: {text}"));
    }
    Outcome::Refused { status, code, text }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn a_post_with_files_is_the_form_discord_takes_its_body_first_then_each_file_whole() {
        let call = Call::new(Method::Post, "channels/1/messages", Some(json!({"content": "Game over"})))
            .with_files(vec![File::new("kills.txt", b"a\r\n--x\r\nb".to_vec()), File::new("../film \"1\".film", vec![0u8, 255, 13, 10])]);
        let (kind, bytes) = call.multipart("x");
        assert_eq!(kind, "multipart/form-data; boundary=x");
        let text = String::from_utf8_lossy(&bytes).into_owned();
        assert!(text.starts_with("--x\r\nContent-Disposition: form-data; name=\"payload_json\""), "{text}");
        assert!(text.contains(r#""attachments":[{"filename":"kills.txt","id":0},{"filename":".._film _1_.film","id":1}]"#), "{text}");
        assert!(text.contains("name=\"files[1]\"; filename=\".._film _1_.film\""), "a name can't break out of its header: {text}");
        assert!(bytes.windows(4).any(|w| w == [0u8, 255, 13, 10]), "the bytes go as they are");
        assert!(text.ends_with("--x--\r\n"));
        assert_eq!(format!("{call:?}"), "POST channels/1/messages", "files never in what's said");
        // An interaction's answer names them in its message
        let answer = Call::new(Method::Post, "interactions/1/t/callback", Some(json!({"type": 4, "data": {"content": "It's long"}}))).with_files(vec![File::new("answer.txt", b"a".to_vec())]);
        let text = String::from_utf8_lossy(&answer.multipart("x").1).into_owned();
        assert!(text.contains(r#""data":{"attachments":[{"filename":"answer.txt","id":0}],"content":"It's long"}"#), "{text}");
    }

    #[test]
    fn a_slow_down_is_in_seconds_and_holds_everything_only_when_discord_says_so() {
        let one = judge(429, br#"{"message": "You are being rate limited.", "retry_after": 1.648, "global": false}"#, true, &none);
        assert_eq!(one, Outcome::SlowDown { retry_after: 1.648, everything: false }, "1.6 s, never 27 minutes");
        let all = judge(429, br#"{"retry_after": 2, "global": true}"#, true, &none);
        assert_eq!(all, Outcome::SlowDown { retry_after: 2.0, everything: true });
        let header = |name: &str| (name == "retry-after").then(|| "3".to_owned());
        let page = judge(429, b"<html>1015</html>", true, &header);
        assert_eq!(page, Outcome::SlowDown { retry_after: 3.0, everything: true }, "an answer that can't be read is about everything");
    }

    #[test]
    fn a_page_that_isnt_discords_or_its_own_trouble_is_unreachable_never_a_refusal() {
        assert!(matches!(judge(502, b"<html>Bad gateway</html>", true, &none), Outcome::Unreachable(_)));
        assert!(matches!(judge(403, b"<html>Cloudflare</html>", true, &none), Outcome::Unreachable(_)));
        assert!(matches!(judge(500, br#"{"message": "x", "code": 0}"#, true, &none), Outcome::Unreachable(_)));
        assert!(matches!(judge(200, b"{cut off", true, &none), Outcome::Unreachable(_)));
    }

    #[test]
    fn a_download_goes_only_to_discords_own_files_and_never_with_the_token() {
        assert!(is_discords_file("https://cdn.discordapp.com/attachments/1/2/clip.mp4?ex=1"));
        assert!(is_discords_file("https://media.discordapp.net/attachments/1/2/shot.png"));
        for elsewhere in ["http://cdn.discordapp.com/attachments/1/2/clip.mp4", "https://cdn.discordapp.com.example.net/clip.mp4", "https://example.net/clip.mp4", "file:///etc/passwd", ""] {
            assert!(!is_discords_file(elsewhere), "{elsewhere}");
        }
        let call = Call::fetch("https://cdn.discordapp.com/attachments/1/2/clip.mp4");
        assert!(call.fetch && !call.auth && call.method == Method::Get);
    }

    #[test]
    fn a_401_is_the_tokens_only_when_the_token_was_sent() {
        assert!(matches!(judge(401, br#"{"message": "401: Unauthorized", "code": 0}"#, true, &none), Outcome::BadToken(_)));
        assert!(matches!(judge(401, br#"{"message": "401: Unauthorized", "code": 0}"#, false, &none), Outcome::Refused { status: 401, .. }));
    }

    #[test]
    fn a_refusal_keeps_discords_code_and_a_done_its_rate_limit() {
        let refused = judge(403, br#"{"message": "Missing Access", "code": 50001}"#, true, &none);
        assert_eq!(refused, Outcome::Refused { status: 403, code: 50001, text: "Missing Access (403)".to_owned() });
        let header = |name: &str| match name {
            "x-ratelimit-remaining" => Some("0".to_owned()),
            "x-ratelimit-reset-after" => Some("1.987".to_owned()),
            _ => None,
        };
        let done = judge(200, br#"{"id": "1"}"#, true, &header);
        assert_eq!(done, Outcome::Done { status: 200, data: serde_json::json!({"id": "1"}), remaining: Some(0), reset_after: Some(1.987) });
        assert_eq!(judge(204, b"", true, &none).data(), Some(&Value::Null));
    }

    #[test]
    fn a_call_never_shows_an_interactions_token() {
        let call = Call::new(Method::Post, format!("interactions/1/{}/callback", "a".repeat(80)), None);
        assert_eq!(format!("{call:?}"), "POST interactions/1/…/callback");
    }
}
