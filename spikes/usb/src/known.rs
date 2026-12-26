//! Boards the tool has seen, by chip MAC, in a plain `MAC BOARD` text file.
//!
//! A reader whose app has no board tag (blank or broken flash) may be flashed
//! only when its MAC was recorded here with the same board before.

use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct KnownBoards {
    by_mac: BTreeMap<String, String>,
}

impl KnownBoards {
    pub fn load(path: &Path) -> Result<KnownBoards, String> {
        match fs::read_to_string(path) {
            Ok(text) => KnownBoards::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(KnownBoards::default()),
            Err(e) => Err(format!("cannot read {}: {e}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<KnownBoards, String> {
        let mut by_mac = BTreeMap::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split_whitespace();
            match (parts.next(), parts.next(), parts.next()) {
                (Some(mac), Some(board), None) => {
                    by_mac.insert(normalize(mac), board.to_string());
                }
                _ => return Err(format!("known boards line {}: expected `MAC BOARD`", n + 1)),
            }
        }
        Ok(KnownBoards { by_mac })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let mut text = String::from("# MAC BOARD, written by usb-spike\n");
        for (mac, board) in &self.by_mac {
            text.push_str(&format!("{mac} {board}\n"));
        }
        fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    pub fn get(&self, mac: &str) -> Option<&str> {
        self.by_mac.get(&normalize(mac)).map(String::as_str)
    }

    pub fn record(&mut self, mac: &str, board: &str) {
        self.by_mac.insert(normalize(mac), board.to_string());
    }
}

fn normalize(mac: &str) -> String {
    mac.to_ascii_lowercase().replace('-', ":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_lookup() {
        let k = KnownBoards::parse("# c\nAA:BB:CC:DD:EE:FF x4\n\n").unwrap();
        assert_eq!(k.get("aa-bb-cc-dd-ee-ff"), Some("x4"));
        assert_eq!(k.get("00:00:00:00:00:00"), None);
        assert!(KnownBoards::parse("aa:bb x4 extra").is_err());
    }

    #[test]
    fn save_round_trip() {
        let dir = std::env::temp_dir().join(format!("usb-spike-known-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("known.txt");
        let mut k = KnownBoards::default();
        k.record("AA:BB:CC:DD:EE:FF", "x4pro");
        k.save(&path).unwrap();
        assert_eq!(KnownBoards::load(&path).unwrap(), k);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(KnownBoards::load(&path).unwrap(), KnownBoards::default());
    }
}
