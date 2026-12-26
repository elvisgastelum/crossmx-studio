//! Removes secrets and personal data from log text.

use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Replaces credentials and key values.
const REDACTED: &str = "<redacted>";
/// Replaces the user name inside a home path or as a word.
const USER: &str = "<user>";
/// Replaces IPv4 and IPv6 addresses.
const ADDRESS: &str = "<address>";
/// Replaces MAC addresses.
const MAC: &str = "<mac>";
/// Replaces e-mail addresses.
const EMAIL: &str = "<email>";
/// Replaces serial numbers and device ids.
const SERIAL: &str = "<serial>";
/// Replaces account names.
const ACCOUNT: &str = "<account>";
/// Shortest user name that is removed as a plain word.
const MIN_USER_LEN: usize = 3;

/// Which rules `clean` applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Redaction {
    /// Applied to every line before it is written to the log file:
    /// credentials, keys and personal paths.
    Stored,
    /// Everything in `Stored`, plus user names, addresses, serials, e-mails and
    /// account names. Used when the log leaves the app.
    Shared,
}

/// Machine facts that identify the person using the app.
#[derive(Debug)]
pub struct Personal {
    home: Option<String>,
    user: Option<Regex>,
}

impl Personal {
    /// Builds the facts from a home directory and an OS user name.
    pub fn new(home: Option<&str>, user: Option<&str>) -> Self {
        let home = home
            .map(|h| h.trim_end_matches(['/', '\\']))
            .filter(|h| !h.is_empty())
            .map(str::to_owned);
        let user = user
            .map(str::trim)
            .filter(|u| u.chars().count() >= MIN_USER_LEN)
            .and_then(|u| Regex::new(&format!(r"(?i)\b{}\b", regex::escape(u))).ok());
        Self { home, user }
    }

    /// Reads the real home directory and user name of this machine.
    pub fn current() -> Self {
        let home = dirs::home_dir();
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok();
        Self::new(home.as_deref().and_then(|h| h.to_str()), user.as_deref())
    }
}

static CURRENT: LazyLock<Personal> = LazyLock::new(Personal::current);

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("log cleaning pattern is valid")
}

/// Keys whose values are credentials. The key may carry a prefix or a
/// `_suffix` (`access_token`, `api_key_id`); separators stay on one line.
const SECRET_KEY: &str = r#"(?i)\b([\w-]*(?:key|token|secret|password|passwd|pass|auth|authorization|bearer|apikey|cookie|session)(?:[_-][\w-]*)?)(["']?[ \t]*[=:][ \t]*)(?:(?:bearer|basic)[ \t]+)?("[^"]*"|'[^']*'|[^\s"',;&]+)"#;

static BEARER: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\bbearer[ \t]+[A-Za-z0-9._~+/=-]+"));
static SECRET: LazyLock<Regex> = LazyLock::new(|| re(SECRET_KEY));
static USERINFO: LazyLock<Regex> = LazyLock::new(|| re(r"([A-Za-z][A-Za-z0-9+.-]*://)[^\s/@]+@"));
static UNIX_HOME: LazyLock<Regex> = LazyLock::new(|| re(r#"(/(?:Users|home)/)[^/\s"']+"#));
static WIN_HOME: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)\b([a-z]:[\\/]+Users[\\/]+)[^\\/\s"']+"#));

static MAC_ADDR: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)\b[0-9a-f]{2}(?:[:-][0-9a-f]{2}){5}\b"));
static IPV4: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b"));
/// Full or `::`-compressed IPv6. Neighbours are checked in code, so
/// `std::vector` and clock times are left alone.
static IPV6: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?ix)(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}
        |(?:[0-9a-f]{1,4}:){1,7}:(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,6})?
        |::(?:[0-9a-f]{1,4}:){0,6}[0-9a-f]{1,4}")
});
static EMAIL_ADDR: LazyLock<Regex> =
    LazyLock::new(|| re(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"));
static SERIAL_KV: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)\b(serial(?:_?number)?|sn|device_?id|uuid)(["']?[ \t]*[=:][ \t]*)("[^"]*"|'[^']*'|[^\s"',;&]+)"#,
    )
});
static ACCOUNT_KV: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)\b(user(?:_?name)?|account|login|owner)(["']?[ \t]*[=:][ \t]*)("[^"]*"|'[^']*'|[^\s"',;&]+)"#,
    )
});

/// True when the match sits inside a larger word or address.
fn glued(text: &str, start: usize, end: usize) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == ':';
    text[..start].chars().next_back().is_some_and(word)
        || text[end..].chars().next().is_some_and(word)
}

fn replace_ipv6(text: &str) -> String {
    IPV6.replace_all(text, |caps: &Captures| {
        let m = caps.get(0).expect("whole match");
        if glued(text, m.start(), m.end()) {
            m.as_str().to_owned()
        } else {
            ADDRESS.to_owned()
        }
    })
    .into_owned()
}

/// Replaces the user name as a whole word, but not our own `<user>` marker.
fn replace_user_word(text: &str, user: &Regex) -> String {
    user.replace_all(text, |caps: &Captures| {
        let m = caps.get(0).expect("whole match");
        let marked = text[..m.start()].ends_with('<') && text[m.end()..].starts_with('>');
        if marked {
            m.as_str().to_owned()
        } else {
            USER.to_owned()
        }
    })
    .into_owned()
}

/// Cleans `text` with the real home directory and user name of this machine.
pub fn clean(text: &str, redaction: Redaction) -> String {
    clean_with(text, redaction, &CURRENT)
}

/// Cleans `text` with explicit personal facts. Pure, so tests can use it.
pub fn clean_with(text: &str, redaction: Redaction, personal: &Personal) -> String {
    let mut out = BEARER
        .replace_all(text, format!("Bearer {REDACTED}"))
        .into_owned();
    out = SECRET
        .replace_all(&out, format!("${{1}}${{2}}{REDACTED}"))
        .into_owned();
    out = USERINFO
        .replace_all(&out, format!("${{1}}{REDACTED}@"))
        .into_owned();
    if let Some(home) = &personal.home {
        // Debug and JSON output double each backslash of a Windows path.
        let escaped = home.replace('\\', "\\\\");
        if escaped != *home {
            out = out.replace(&escaped, "~");
        }
        out = out.replace(home.as_str(), "~");
    }
    out = UNIX_HOME
        .replace_all(&out, format!("${{1}}{USER}"))
        .into_owned();
    out = WIN_HOME
        .replace_all(&out, format!("${{1}}{USER}"))
        .into_owned();
    if redaction == Redaction::Shared {
        // Only the export: a short user name such as `dev` is also a common word.
        if let Some(user) = &personal.user {
            out = replace_user_word(&out, user);
        }
        out = SERIAL_KV
            .replace_all(&out, format!("${{1}}${{2}}{SERIAL}"))
            .into_owned();
        out = ACCOUNT_KV
            .replace_all(&out, format!("${{1}}${{2}}{ACCOUNT}"))
            .into_owned();
        out = MAC_ADDR.replace_all(&out, MAC).into_owned();
        out = EMAIL_ADDR.replace_all(&out, EMAIL).into_owned();
        out = replace_ipv6(&out);
        out = IPV4.replace_all(&out, ADDRESS).into_owned();
    }
    out
}
