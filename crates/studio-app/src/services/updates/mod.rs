//! Update check: asks GitHub for the newest stable release.
//!
//! It only reads the release metadata. Nothing is downloaded or installed,
//! and no usage data is sent: the request names only the app and its version.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, USER_AGENT};
use semver::Version;

/// The GitHub API address of the newest stable release.
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/elvisgastelum/crossmx-studio/releases/latest";
/// Release pages we agree to open; anything else in a response is ignored.
pub const RELEASE_PAGE_PREFIX: &str = "https://github.com/elvisgastelum/crossmx-studio/releases/";
/// The longest the whole request may take.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// A published release of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Its page on GitHub.
    pub page: String,
}

/// The result of one update check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A newer release exists; `page` is its GitHub page.
    Newer(Release),
    /// This is the newest version (also when the repository has no release yet: HTTP 404).
    UpToDate,
    /// GitHub could not be reached (no connection, DNS failure, timeout). Not an error for the user.
    Offline,
    /// GitHub answered with something we could not read (other HTTP status, bad JSON, bad tag or page).
    Failed,
}

/// The app's licence as Cargo.toml names it, and its text, for the About part.
pub const APP_LICENCE: &str = env!("CARGO_PKG_LICENSE");
pub const APP_LICENCE_TEXT: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../LICENSE"));

/// The app's own version.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the package version is valid semver")
}

/// The version a release tag names: everything from the first ASCII digit on.
pub fn version_from_tag(tag: &str) -> Option<Version> {
    let start = tag.find(|c: char| c.is_ascii_digit())?;
    Version::parse(&tag[start..]).ok()
}

/// Reads a `releases/latest` JSON body. `None` for a draft, a prerelease, a
/// missing field, a tag without a version or a page we would not open.
pub fn parse_release(body: &str) -> Option<Release> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    if json["draft"].as_bool() == Some(true) || json["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let version = version_from_tag(json["tag_name"].as_str()?)?;
    // Parsing resolves `..` and escapes, so the check sees the page a browser opens.
    let page = reqwest::Url::parse(json["html_url"].as_str()?).ok()?;
    page.as_str()
        .starts_with(RELEASE_PAGE_PREFIX)
        .then(|| Release {
            version,
            page: page.into(),
        })
}

/// `Newer` when the release comes after `current` in semver order.
pub fn compare(current: &Version, latest: Release) -> Outcome {
    if latest.version > *current {
        Outcome::Newer(latest)
    } else {
        Outcome::UpToDate
    }
}

/// Asks `url` once for the newest release and compares it with `current`.
pub async fn check(url: &str, current: &Version) -> Outcome {
    let Ok(client) = reqwest::Client::builder().timeout(CHECK_TIMEOUT).build() else {
        return Outcome::Failed;
    };
    let request = client
        .get(url)
        .header(ACCEPT, "application/vnd.github+json")
        .header(USER_AGENT, format!("crossmx-studio/{}", current_version()));
    let Ok(response) = request.send().await else {
        return Outcome::Offline;
    };
    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return Outcome::UpToDate;
    }
    if !status.is_success() {
        return Outcome::Failed;
    }
    match response.text().await {
        Ok(body) => match parse_release(&body) {
            Some(release) => compare(current, release),
            None => Outcome::Failed,
        },
        Err(e) if e.is_timeout() => Outcome::Offline,
        Err(_) => Outcome::Failed,
    }
}

#[cfg(test)]
mod tests;
