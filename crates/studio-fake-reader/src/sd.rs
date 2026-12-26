//! The SD card folder and the firmware's path rules.

use std::path::{Path, PathBuf};

/// Always hidden and protected (`lib/FsHelpers/HiddenItems.h`).
const HIDDEN_ITEMS: [&str; 2] = ["System Volume Information", "XTCache"];

/// Credential stores no request may touch (`src/network/ProtectedPaths.h`).
const SENSITIVE_FILES: [&str; 3] = [
    "/.crosspoint/wifi.json",
    "/.crosspoint/opds.json",
    "/.crosspoint/koreader.json",
];

pub(crate) struct Sd {
    root: PathBuf,
}

impl Sd {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The entry at `web_path` under its name on disk, matching the last name
    /// without case as FAT does, or `None` when nothing is there.
    pub async fn find(&self, web_path: &str) -> Option<PathBuf> {
        let exact = self.fs_path(web_path);
        if let (Some(parent), Some(name)) = (exact.parent(), exact.file_name())
            && let Ok(mut entries) = tokio::fs::read_dir(parent).await
        {
            let mut folded = None;
            while let Ok(Some(entry)) = entries.next_entry().await {
                let entry_name = entry.file_name();
                if entry_name == name {
                    return Some(entry.path());
                }
                let same = entry_name.to_str().zip(name.to_str());
                if folded.is_none() && same.is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
                    folded = Some(entry.path());
                }
            }
            if folded.is_some() {
                return folded;
            }
        }
        // The folder could not be listed: fall back to the host's own lookup.
        tokio::fs::try_exists(&exact)
            .await
            .unwrap_or(false)
            .then_some(exact)
    }

    /// Maps a normalized web path into the folder. Each name is cut as SdFat
    /// opens it, and backslashes and colons become "_", so no name can leave
    /// the folder or dodge [`is_sensitive_path`] on Windows.
    pub fn fs_path(&self, web_path: &str) -> PathBuf {
        let mut path = self.root.clone();
        for part in web_path.split('/').filter(|c| !c.is_empty() && *c != ".") {
            // A name of only dots or spaces must not map to its parent.
            let name = match sdfat_name(part) {
                "" => "_",
                name => name,
            };
            path.push(name.replace(['\\', ':'], "_"));
        }
        path
    }
}

/// `normalizeWebPath`: "/a/b", with ".." resolved and never above the root.
pub(crate) fn normalize_web_path(input: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in input.split('/').filter(|p| !p.is_empty()) {
        if part == ".." {
            parts.pop();
        } else {
            parts.push(part);
        }
    }
    format!("/{}", parts.join("/"))
}

/// Joins a folder path and a name.
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

pub(crate) fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(crate) fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

pub(crate) fn is_hidden_item(name: &str) -> bool {
    HIDDEN_ITEMS.contains(&name)
}

/// `isProtectedItemName`: dot names and the hidden items.
pub(crate) fn is_protected_item_name(name: &str) -> bool {
    name.starts_with('.') || is_hidden_item(name)
}

/// `isSafePathComponent`.
pub(crate) fn is_safe_path_component(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\']) && name != "." && name != ".."
}

/// `isSensitivePath`: a case-insensitive prefix match on the names SdFat would
/// open, so temp and backup siblings of the stores count too. An 8.3 alias
/// in the first two levels counts as well, since it may name a store.
pub(crate) fn is_sensitive_path(path: &str) -> bool {
    let mut canon: Vec<&str> = Vec::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part == ".." {
            canon.pop();
            continue;
        }
        // "." trims to nothing and is skipped, as in the firmware.
        let name = part.trim_start_matches(' ').trim_end_matches(['.', ' ']);
        if canon.len() < 2 && is_short_alias(name) {
            return true;
        }
        if !name.is_empty() {
            canon.push(name);
        }
    }
    let canon = format!("/{}", canon.join("/")).to_ascii_lowercase();
    SENSITIVE_FILES.iter().any(|f| canon.starts_with(f))
}

/// `isShortAlias`: an 8.3 name such as "CROSSP~1".
fn is_short_alias(name: &str) -> bool {
    let Some(tilde) = name.find('~') else {
        return false;
    };
    if !name[tilde + 1..].starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    match name.find('.') {
        Some(dot) => dot <= 8 && name.len() - dot - 1 <= 3,
        None => name.len() <= 8,
    }
}

/// SdFat skips leading spaces and drops trailing dots and spaces.
fn sdfat_name(part: &str) -> &str {
    match part {
        "." | ".." => part,
        _ => part.trim_start_matches(' ').trim_end_matches(['.', ' ']),
    }
}

pub(crate) fn has_epub_extension(name: &str) -> bool {
    name.len() >= 5 && name.as_bytes()[name.len() - 5..].eq_ignore_ascii_case(b".epub")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_like_the_firmware() {
        assert_eq!(normalize_web_path(""), "/");
        assert_eq!(normalize_web_path("/"), "/");
        assert_eq!(normalize_web_path("books/"), "/books");
        assert_eq!(normalize_web_path("//a//b/"), "/a/b");
        assert_eq!(normalize_web_path("/a/../../b"), "/b");
        assert_eq!(normalize_web_path("/.."), "/");
    }

    #[test]
    fn fs_path_stays_inside_the_root() {
        let sd = Sd::new(PathBuf::from("root"));
        assert_eq!(sd.fs_path("/"), PathBuf::from("root"));
        assert_eq!(sd.fs_path("/..."), Path::new("root").join("_"));
        assert_eq!(sd.fs_path("/a. /b"), Path::new("root").join("a").join("b"));
        assert_eq!(sd.fs_path("/c:\\x"), Path::new("root").join("c__x"));
    }

    #[test]
    fn paths_split_into_parent_and_name() {
        assert_eq!(parent("/a.epub"), "/");
        assert_eq!(parent("/books/a.epub"), "/books");
        assert_eq!(base_name("/books/a.epub"), "a.epub");
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/books", "a"), "/books/a");
    }

    #[test]
    fn protects_dot_names_hidden_items_and_credentials() {
        assert!(is_protected_item_name(".crosspoint"));
        assert!(is_protected_item_name("XTCache"));
        assert!(!is_protected_item_name("book.epub"));
        assert!(is_sensitive_path("/.CrossPoint/WIFI.json.bak"));
        assert!(!is_sensitive_path("/.crosspoint/settings.json"));
        assert!(is_sensitive_path("/.crosspoint./wifi.json. "));
        assert!(is_sensitive_path("/ .crosspoint/wifi.json"));
        assert!(is_sensitive_path("/.crosspoint/./wifi.json"));
        assert!(is_sensitive_path("/books/../.crosspoint/opds.json"));
        assert!(is_sensitive_path("/CROSSP~1/WIFI~1.JSO"));
        assert!(!is_sensitive_path("/books/a/BOOK~1.EPU"));
        assert!(!is_sensitive_path("/notes~x.txt"));
        assert!(!is_safe_path_component(".."));
        assert!(!is_safe_path_component("a\\b"));
        assert!(has_epub_extension("A.EPUB"));
        assert!(!has_epub_extension("epub"));
    }
}
