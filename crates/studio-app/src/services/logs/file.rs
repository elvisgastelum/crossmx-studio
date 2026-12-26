//! Rotating log file on local disk.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::clean::{Redaction, clean};

/// Size at which the current file is rotated.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Files kept in total: `studio.log`, `studio.1.log`, `studio.2.log`.
pub const KEPT_FILES: usize = 3;

/// Path of file `index`; 0 is the current one, higher is older.
pub(super) fn file_path(dir: &Path, index: usize) -> PathBuf {
    if index == 0 {
        dir.join("studio.log")
    } else {
        dir.join(format!("studio.{index}.log"))
    }
}

struct State {
    file: Option<File>,
    len: u64,
}

/// A log file that rotates by size. Every line is cleaned with
/// `Redaction::Stored` before it is written.
pub struct LogFile {
    dir: PathBuf,
    max_bytes: u64,
    state: Mutex<State>,
}

fn open_current(dir: &Path) -> io::Result<(File, u64)> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file_path(dir, 0))?;
    let len = file.metadata()?.len();
    Ok((file, len))
}

impl LogFile {
    /// Opens the log in `dir`, creating the directory when needed.
    pub fn open(dir: &Path) -> io::Result<LogFile> {
        Self::open_with_limit(dir, MAX_FILE_BYTES)
    }

    /// Like `open`, with a custom rotation size.
    pub fn open_with_limit(dir: &Path, max_bytes: u64) -> io::Result<LogFile> {
        fs::create_dir_all(dir)?;
        let (file, len) = open_current(dir)?;
        Ok(LogFile {
            dir: dir.to_path_buf(),
            max_bytes,
            state: Mutex::new(State {
                file: Some(file),
                len,
            }),
        })
    }

    /// Cleans `line` and appends it with a newline.
    pub fn write_line(&self, line: &str) -> io::Result<()> {
        let mut text = clean(line, Redaction::Stored);
        text.push('\n');
        let size = text.len() as u64;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.len > 0 && state.len + size > self.max_bytes {
            self.rotate(&mut state)?;
        }
        if state.file.is_none() {
            let (file, len) = open_current(&self.dir)?;
            state.file = Some(file);
            state.len = len;
        }
        if let Some(file) = state.file.as_mut() {
            file.write_all(text.as_bytes())?;
            state.len += size;
        }
        Ok(())
    }

    /// Shifts every file one step older, drops the oldest, starts a new one.
    fn rotate(&self, state: &mut State) -> io::Result<()> {
        state.file = None; // close the handle before renaming
        state.len = 0;
        let oldest = file_path(&self.dir, KEPT_FILES - 1);
        match fs::remove_file(&oldest) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        for index in (0..KEPT_FILES - 1).rev() {
            match fs::rename(file_path(&self.dir, index), file_path(&self.dir, index + 1)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        let (file, len) = open_current(&self.dir)?;
        state.file = Some(file);
        state.len = len;
        Ok(())
    }
}

/// Reads the kept files, oldest first, and cleans them for sharing.
/// Nothing is sent anywhere: the caller decides what to do with the text.
pub fn export(dir: &Path) -> io::Result<String> {
    let mut all = String::new();
    for index in (0..KEPT_FILES).rev() {
        match fs::read(file_path(dir, index)) {
            Ok(bytes) => all.push_str(&String::from_utf8_lossy(&bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(clean(&all, Redaction::Shared))
}

/// Default log folder: `<local data dir>/CrossMX Studio/logs`.
pub fn default_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("CrossMX Studio").join("logs"))
}
