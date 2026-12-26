//! The SQLite file: where it lives, opening it and migrating its schema.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};

/// Folder inside the per-user app data folder.
const APP_FOLDER: &str = "CrossMX Studio";
const FILE_NAME: &str = "studio.sqlite3";

/// One SQL file per area, applied in order. The schema version is the number
/// of applied files, kept in `PRAGMA user_version`. Only append to this list.
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_readers.sql"),
    include_str!("../../migrations/0002_app_settings.sql"),
];

/// Schema version this build writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Files SQLite keeps next to the database while it writes.
const SIDECAR_SUFFIXES: &[&str] = &["-journal", "-wal", "-shm"];

#[derive(Debug)]
pub enum StoreError {
    /// The system reports no per-user app data folder.
    NoDataFolder,
    Io(io::Error),
    Sqlite(rusqlite::Error),
    /// The file was written by a newer app version. It was left unchanged.
    NewerVersion {
        found: i64,
        supported: i64,
    },
    /// The file is not a readable store. It was moved to `kept_aside`;
    /// opening the same path again starts an empty store.
    Damaged {
        kept_aside: PathBuf,
    },
    /// No reader record has this id.
    UnknownReader(i64),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDataFolder => write!(f, "no per-user app data folder on this system"),
            Self::Io(err) => write!(f, "store file error: {err}"),
            Self::Sqlite(err) => write!(f, "store database error: {err}"),
            Self::NewerVersion { found, supported } => write!(
                f,
                "the store was written by a newer app (version {found}, this app supports {supported})"
            ),
            Self::Damaged { kept_aside } => write!(
                f,
                "the store was damaged and was moved to {}",
                kept_aside.display()
            ),
            Self::UnknownReader(id) => write!(f, "no reader record with id {id}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Sqlite(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Path of the store in the per-user app data folder: `~/Library/Application
/// Support` on macOS, `%APPDATA%` on Windows and `$XDG_DATA_HOME` on Linux.
pub fn default_path() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or(StoreError::NoDataFolder)?;
    Ok(base.join(APP_FOLDER).join(FILE_NAME))
}

/// The open local store.
pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    /// Opens the store at [`default_path`].
    pub fn open_default() -> Result<Self> {
        Self::open(&default_path()?)
    }

    /// Opens or creates the store at `path` and migrates it to
    /// [`SCHEMA_VERSION`].
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_at(path, SCHEMA_VERSION)
    }

    pub(crate) fn open_at(path: &Path, target: i64) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut conn = match open_checked(path) {
            Ok(conn) => conn,
            Err(Opened::Damaged) => return Err(damaged(path)),
            Err(Opened::Failed(err)) => return Err(err),
        };
        let found = user_version(&conn)?;
        if found < 0 {
            drop(conn);
            return Err(damaged(path));
        }
        if found > SCHEMA_VERSION {
            return Err(StoreError::NewerVersion {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        if found < target {
            migrate(&mut conn, target)?;
        }
        Ok(Self { conn })
    }

    /// Schema version of the open file.
    pub fn schema_version(&self) -> Result<i64> {
        user_version(&self.conn)
    }
}

enum Opened {
    Damaged,
    Failed(StoreError),
}

/// Opens the file and checks it is a readable SQLite database. Apart from
/// SQLite rolling back an interrupted write, this only reads, so a file this
/// build refuses stays unchanged.
fn open_checked(path: &Path) -> std::result::Result<Connection, Opened> {
    // SQLite drops a journal it cannot use; check the header first so a file
    // that is not SQLite keeps its sidecar files when it is moved aside.
    if !has_sqlite_header(path).map_err(|err| Opened::Failed(err.into()))? {
        return Err(Opened::Damaged);
    }
    let classify = |err: rusqlite::Error| match err.sqlite_error_code() {
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Opened::Damaged,
        _ => Opened::Failed(err.into()),
    };
    let conn = Connection::open(path).map_err(classify)?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(classify)?;
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(classify)?;
    if check != "ok" {
        return Err(Opened::Damaged);
    }
    conn.pragma_update(None, "foreign_keys", true)
        .map_err(classify)?;
    Ok(conn)
}

/// True for a missing or empty file, which SQLite starts as a new database,
/// and for a file that starts with the SQLite header.
fn has_sqlite_header(path: &Path) -> io::Result<bool> {
    const HEADER: &[u8; 16] = b"SQLite format 3\0";
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(err) => return Err(err),
    };
    let mut start = [0u8; 16];
    let mut read = 0;
    while read < start.len() {
        match file.read(&mut start[read..])? {
            0 => break,
            n => read += n,
        }
    }
    Ok(read == 0 || &start == HEADER)
}

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

/// Applies the missing migrations up to `to`, each in its own transaction with
/// its version bump, so a failed step leaves the file at the previous version.
/// The version is read again under the write lock, so a second app process
/// migrating the same file waits and then skips the steps already applied.
fn migrate(conn: &mut Connection, to: i64) -> Result<()> {
    loop {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = user_version(&tx)?;
        if current >= to {
            return Ok(());
        }
        apply(&tx, MIGRATIONS[current as usize], current + 1)?;
        tx.commit()?;
    }
}

fn apply(tx: &Transaction<'_>, sql: &str, version: i64) -> Result<()> {
    tx.execute_batch(sql)?;
    tx.pragma_update(None, "user_version", version)?;
    Ok(())
}

/// Moves a damaged file and its sidecar files to `<name>.damaged-<unix time>`
/// in the same folder and returns the new path of the database file.
fn keep_aside(path: &Path) -> Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let mut kept = with_suffix(path, &format!(".damaged-{stamp}"));
    let mut n = 1;
    while kept.exists() {
        kept = with_suffix(path, &format!(".damaged-{stamp}-{n}"));
        n += 1;
    }
    // Sidecars first: if a rename fails, no journal is left beside a new file.
    for suffix in SIDECAR_SUFFIXES {
        let sidecar = with_suffix(path, suffix);
        if sidecar.exists() {
            fs::rename(&sidecar, with_suffix(&kept, suffix))?;
        }
    }
    fs::rename(path, &kept)?;
    Ok(kept)
}

/// Keeps a damaged file aside and returns the error that reports it.
fn damaged(path: &Path) -> StoreError {
    match keep_aside(path) {
        Ok(kept_aside) => StoreError::Damaged { kept_aside },
        Err(err) => err,
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_names(store: &Store) -> Vec<String> {
        let mut stmt = store
            .conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn default_path_is_in_the_per_user_data_folder() {
        let path = default_path().unwrap();
        assert!(path.starts_with(dirs::data_dir().unwrap()));
        assert!(path.ends_with(Path::new(APP_FOLDER).join(FILE_NAME)));
    }

    #[test]
    fn empty_file_migrates_to_the_latest_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join(FILE_NAME);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(
            table_names(&store),
            ["app_settings", "readers", "saved_addresses"]
        );
    }

    #[test]
    fn reopening_keeps_the_version_and_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let store = Store::open(&path).unwrap();
        store
            .conn
            .execute("INSERT INTO readers (name) VALUES ('kept')", [])
            .unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let name: String = store
            .conn
            .query_row("SELECT name FROM readers", [], |row| row.get(0))
            .unwrap();
        assert_eq!(name, "kept");
    }

    #[test]
    fn older_file_migrates_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let old = Store::open_at(&path, 1).unwrap();
        assert_eq!(old.schema_version().unwrap(), 1);
        assert_eq!(table_names(&old), ["readers"]);
        old.conn
            .execute("INSERT INTO readers (device_id) VALUES ('abc')", [])
            .unwrap();
        drop(old);

        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(
            table_names(&store),
            ["app_settings", "readers", "saved_addresses"]
        );
        let device_id: String = store
            .conn
            .query_row("SELECT device_id FROM readers", [], |row| row.get(0))
            .unwrap();
        assert_eq!(device_id, "abc");
    }

    #[test]
    fn newer_file_is_refused_without_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let store = Store::open(&path).unwrap();
        store
            .conn
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(store);
        let before = fs::read(&path).unwrap();

        match Store::open(&path) {
            Err(StoreError::NewerVersion { found, supported }) => {
                assert_eq!(found, SCHEMA_VERSION + 1);
                assert_eq!(supported, SCHEMA_VERSION);
            }
            other => panic!("expected NewerVersion, got {:?}", other.map(|_| ())),
        }
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn negative_version_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", -1).unwrap();
        drop(conn);

        assert!(matches!(
            Store::open(&path),
            Err(StoreError::Damaged { .. })
        ));
        assert!(!path.exists());
    }

    #[test]
    fn damaged_file_is_kept_aside_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let garbage = b"this is not a sqlite database, just some damaged bytes".repeat(100);
        fs::write(&path, &garbage).unwrap();
        fs::write(with_suffix(&path, "-journal"), b"stale journal").unwrap();

        let kept = match Store::open(&path) {
            Err(StoreError::Damaged { kept_aside }) => kept_aside,
            other => panic!("expected Damaged, got {:?}", other.map(|_| ())),
        };
        assert!(!path.exists());
        assert!(!with_suffix(&path, "-journal").exists());
        assert_eq!(fs::read(&kept).unwrap(), garbage);
        assert_eq!(
            fs::read(with_suffix(&kept, "-journal")).unwrap(),
            b"stale journal"
        );

        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    }

    #[test]
    fn corrupted_pages_are_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let store = Store::open(&path).unwrap();
        for i in 0..200 {
            store
                .conn
                .execute(
                    "INSERT INTO readers (name) VALUES (?1)",
                    [format!("reader {i} {}", "x".repeat(100))],
                )
                .unwrap();
        }
        drop(store);
        // Keep the header so the file still looks like SQLite, break the pages.
        let mut bytes = fs::read(&path).unwrap();
        for byte in &mut bytes[100..] {
            *byte = 0xA5;
        }
        fs::write(&path, &bytes).unwrap();

        assert!(matches!(
            Store::open(&path),
            Err(StoreError::Damaged { .. })
        ));
        assert!(!path.exists());
    }
}
