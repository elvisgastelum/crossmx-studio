//! Local log service: a rotating log file and a cleaned export.
//!
//! The file only ever holds text cleaned with `Redaction::Stored`. The
//! export adds `Redaction::Shared`. Nothing is sent anywhere.

mod clean;
mod file;

use std::fmt;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub use clean::{Personal, Redaction, clean, clean_with};
pub use file::{KEPT_FILES, LogFile, MAX_FILE_BYTES, default_dir, export};

/// Why `init` failed.
#[derive(Debug)]
pub enum InitError {
    /// The log folder or file could not be opened.
    Io(io::Error),
    /// Another logger is already installed.
    AlreadySet,
}

impl fmt::Display for InitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot open the log file: {e}"),
            Self::AlreadySet => f.write_str("a logger is already installed"),
        }
    }
}

impl std::error::Error for InitError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::AlreadySet => None,
        }
    }
}

impl From<io::Error> for InitError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

struct FileLogger {
    file: LogFile,
    level: log::LevelFilter,
}

/// `"<unix seconds>.<millis> <LEVEL> <target>: <message>"`.
fn format_line(record: &log::Record) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}.{:03} {} {}: {}",
        now.as_secs(),
        now.subsec_millis(),
        record.level(),
        record.target(),
        record.args()
    )
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            // Logging must never fail the app, so write errors are dropped.
            let _ = self.file.write_line(&format_line(record));
        }
    }

    fn flush(&self) {}
}

/// Installs the file logger for the `log` crate.
pub fn init(dir: &Path, level: log::LevelFilter) -> Result<(), InitError> {
    let file = LogFile::open(dir)?;
    log::set_boxed_logger(Box::new(FileLogger { file, level }))
        .map_err(|_| InitError::AlreadySet)?;
    log::set_max_level(level);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn personal() -> Personal {
        Personal::new(Some("/Users/alice"), Some("alice"))
    }

    fn stored(text: &str) -> String {
        clean_with(text, Redaction::Stored, &personal())
    }

    fn shared(text: &str) -> String {
        clean_with(text, Redaction::Shared, &personal())
    }

    #[test]
    fn key_value_pairs_lose_their_value() {
        assert_eq!(stored("api_key=abc123 ok"), "api_key=<redacted> ok");
        assert_eq!(stored("PASSWORD: hunter2"), "PASSWORD: <redacted>");
        assert_eq!(stored(r#"{"token": "a b c"}"#), r#"{"token": <redacted>}"#);
        assert_eq!(stored("cookie='x y'"), "cookie=<redacted>");
        assert_eq!(
            stored("GET /x?session=zz&a=1"),
            "GET /x?session=<redacted>&a=1"
        );
    }

    #[test]
    fn authorization_bearer_value_is_gone() {
        let out = stored("Authorization: Bearer xyz.abc");
        assert!(!out.contains("xyz"), "{out}");
        assert_eq!(stored("sent Bearer topsecret"), "sent Bearer <redacted>");
    }

    #[test]
    fn url_userinfo_is_removed() {
        assert_eq!(
            stored("open https://bob:pw@example.com/a"),
            "open https://<redacted>@example.com/a"
        );
    }

    #[test]
    fn real_home_path_becomes_tilde() {
        let p = Personal::new(Some("/opt/people/zed"), None);
        let out = clean_with("read /opt/people/zed/books/a.epub", Redaction::Stored, &p);
        assert_eq!(out, "read ~/books/a.epub");
        let win = Personal::new(Some(r"C:\Users\Zed.Corp"), None);
        let debug = clean_with(r#"open "C:\\Users\\Zed.Corp\\a""#, Redaction::Stored, &win);
        assert_eq!(debug, r#"open "~\\a""#);
    }

    #[test]
    fn generic_home_paths_keep_prefix_only() {
        let p = Personal::new(None, None);
        let c = |t: &str| clean_with(t, Redaction::Stored, &p);
        assert_eq!(c("/Users/bob/Library/x"), "/Users/<user>/Library/x");
        assert_eq!(c("/home/bob/.config"), "/home/<user>/.config");
        assert_eq!(c(r"C:\Users\Bob\AppData"), r"C:\Users\<user>\AppData");
        assert_eq!(c("C:/Users/Bob/AppData"), "C:/Users/<user>/AppData");
        // Debug and JSON output double each backslash.
        assert_eq!(c(r"C:\\Users\\Bob\\AppData"), r"C:\\Users\\<user>\\AppData");
    }

    #[test]
    fn user_name_is_removed_as_a_word_only() {
        let p = Personal::new(None, Some("carol"));
        let c = |t: &str| clean_with(t, Redaction::Shared, &p);
        assert_eq!(c("hello carol, bye"), "hello <user>, bye");
        assert_eq!(c("carolina caroline"), "carolina caroline");
        // The file keeps plain words; only the export removes the name.
        let dev = Personal::new(None, Some("dev"));
        assert_eq!(
            clean_with("/dev/disk2", Redaction::Stored, &dev),
            "/dev/disk2"
        );
        let short = Personal::new(None, Some("al"));
        assert_eq!(
            clean_with("al is here", Redaction::Shared, &short),
            "al is here"
        );
        let marker = Personal::new(None, Some("user"));
        let once = clean_with("/Users/x/a", Redaction::Shared, &marker);
        assert_eq!(once, "/Users/<user>/a");
    }

    #[test]
    fn ipv4_is_removed_when_shared() {
        assert_eq!(shared("peer 192.168.1.20:8080"), "peer <address>:8080");
    }

    #[test]
    fn ipv6_is_removed_when_shared() {
        assert_eq!(
            shared("peer fe80::1ff:fe23:4567:890a up"),
            "peer <address> up"
        );
        assert_eq!(shared("bind [::1]:80"), "bind [<address>]:80");
        assert_eq!(
            shared("2001:0db8:85a3:0000:0000:8a2e:0370:7334"),
            "<address>"
        );
        assert_eq!(shared("std::vector at 12:30:45"), "std::vector at 12:30:45");
    }

    #[test]
    fn mac_is_removed_when_shared() {
        assert_eq!(shared("mac aa:bb:cc:11:22:33 x"), "mac <mac> x");
        assert_eq!(shared("mac AA-BB-CC-11-22-33"), "mac <mac>");
    }

    #[test]
    fn email_is_removed_when_shared() {
        assert_eq!(
            shared("mail jo.doe+x@mail.example.com now"),
            "mail <email> now"
        );
    }

    #[test]
    fn serials_are_removed_when_shared() {
        assert_eq!(shared("serial=ABC123"), "serial=<serial>");
        assert_eq!(shared("deviceId: 77"), "deviceId: <serial>");
        assert_eq!(
            shared(r#"{"serialNumber":"X1"}"#),
            r#"{"serialNumber":<serial>}"#
        );
        assert_eq!(
            shared("sn=9 uuid=abc-def device_id=5"),
            "sn=<serial> uuid=<serial> device_id=<serial>"
        );
    }

    #[test]
    fn account_names_are_removed_when_shared() {
        assert_eq!(shared("user=dave"), "user=<account>");
        assert_eq!(
            shared("login: dave owner=eve"),
            "login: <account> owner=<account>"
        );
        assert_eq!(
            shared("account=x username=y"),
            "account=<account> username=<account>"
        );
    }

    #[test]
    fn stored_keeps_addresses_and_serials() {
        let text = "peer 10.0.0.5 serial=ABC123 user=dave mac aa:bb:cc:11:22:33";
        assert_eq!(stored(text), text);
    }

    #[test]
    fn text_without_personal_data_is_unchanged() {
        let text = "1700000000.123 INFO studio::sync: copied 3 files in 12 ms (passed)";
        assert_eq!(stored(text), text);
        assert_eq!(shared(text), text);
    }

    #[test]
    fn cleaning_twice_changes_nothing_more() {
        let text = "api_key=abc /Users/bob/x https://u:p@h/ user=dave 10.0.0.1";
        let once = shared(text);
        assert_eq!(shared(&once), once);
    }

    #[test]
    fn rotation_keeps_three_files_and_drops_the_oldest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log = LogFile::open_with_limit(dir.path(), 20).expect("open");
        for n in 0..6 {
            log.write_line(&format!("line number {n}")).expect("write");
        }
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["studio.1.log", "studio.2.log", "studio.log"]);
        let all = export(dir.path()).expect("export");
        assert!(!all.contains("line number 0"), "{all}");
        assert!(all.contains("line number 5"), "{all}");
    }

    #[test]
    fn written_file_never_holds_secrets_or_home() {
        let dir = tempfile::tempdir().expect("tempdir");
        let log = LogFile::open(dir.path()).expect("open");
        let home = dirs::home_dir().expect("home");
        let home = home.to_string_lossy();
        log.write_line(&format!("api_key=SECRETVALUE open {home}/books/a.epub"))
            .expect("write");
        log.write_line("Authorization: Bearer TOPSECRET")
            .expect("write");
        let text = fs::read_to_string(dir.path().join("studio.log")).expect("read");
        assert!(!text.contains("SECRETVALUE"), "{text}");
        assert!(!text.contains("TOPSECRET"), "{text}");
        assert!(!text.contains(home.as_ref()), "{text}");
        assert!(text.contains("~/books/a.epub"), "{text}");
    }

    #[test]
    fn export_is_oldest_first_and_cleaned() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("studio.2.log"), "first 10.1.1.1\n").expect("write");
        fs::write(dir.path().join("studio.1.log"), "second serial=ZZ\n").expect("write");
        fs::write(dir.path().join("studio.log"), "third\n").expect("write");
        let out = export(dir.path()).expect("export");
        assert_eq!(out, "first <address>\nsecond serial=<serial>\nthird\n");
    }

    #[test]
    fn export_skips_missing_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("studio.log"), "only\n").expect("write");
        assert_eq!(export(dir.path()).expect("export"), "only\n");
    }

    #[test]
    fn log_line_has_time_level_target_and_message() {
        let record = log::Record::builder()
            .args(format_args!("hello"))
            .level(log::Level::Warn)
            .target("studio::x")
            .build();
        let line = format_line(&record);
        let (time, rest) = line.split_once(' ').expect("time");
        assert!(time.contains('.'));
        assert_eq!(rest, "WARN studio::x: hello");
    }

    #[test]
    fn init_error_displays() {
        assert_eq!(
            InitError::AlreadySet.to_string(),
            "a logger is already installed"
        );
    }
}
