//! The binary partition table at 0x8000 and the layout crossmx expects.

use md5::{Digest, Md5};
use std::fmt;

pub const TABLE_OFFSET: u32 = 0x8000;
pub const TABLE_LEN: u32 = 0xC00;
const ENTRY_LEN: usize = 32;
const ENTRY_MAGIC: [u8; 2] = [0xAA, 0x50];
const MD5_MAGIC: [u8; 2] = [0xEB, 0xEB];

pub const OTADATA_OFFSET: u32 = 0xE000;
pub const OTADATA_LEN: usize = 0x2000;
pub const APP0_OFFSET: u32 = 0x10000;
pub const APP0_LEN: usize = 0x64_0000;
pub const APP1_OFFSET: u32 = 0x65_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: u8,
    pub subtype: u8,
    pub offset: u32,
    pub size: u32,
    pub label: String,
    pub flags: u32,
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:<9} type {:#04x} subtype {:#04x} offset {:#09x} size {:#09x} flags {:#x}",
            self.label, self.kind, self.subtype, self.offset, self.size, self.flags
        )
    }
}

const fn entry(kind: u8, subtype: u8, offset: u32, size: u32, label: &'static str) -> Expected {
    Expected {
        kind,
        subtype,
        offset,
        size,
        label,
    }
}

pub struct Expected {
    kind: u8,
    subtype: u8,
    offset: u32,
    size: u32,
    label: &'static str,
}

/// crossmx-reader `partitions.csv`, used by the X3, X4 and X4 Pro builds.
pub const CROSSMX_TABLE: [Expected; 6] = [
    entry(0x01, 0x02, 0x9000, 0x5000, "nvs"),
    entry(0x01, 0x00, OTADATA_OFFSET, OTADATA_LEN as u32, "otadata"),
    entry(0x00, 0x10, APP0_OFFSET, APP0_LEN as u32, "app0"),
    entry(0x00, 0x11, APP1_OFFSET, APP0_LEN as u32, "app1"),
    entry(0x01, 0x82, 0xC9_0000, 0x36_0000, "spiffs"),
    entry(0x01, 0x03, 0xFF_0000, 0x1_0000, "coredump"),
];

/// Parses a table and checks its MD5 entry when there is one.
pub fn parse(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for (i, raw) in bytes.as_chunks::<ENTRY_LEN>().0.iter().enumerate() {
        if raw[..2] == ENTRY_MAGIC {
            let label_end = raw[12..28].iter().position(|&b| b == 0).unwrap_or(16);
            entries.push(Entry {
                kind: raw[2],
                subtype: raw[3],
                offset: u32::from_le_bytes(raw[4..8].try_into().unwrap()),
                size: u32::from_le_bytes(raw[8..12].try_into().unwrap()),
                label: String::from_utf8_lossy(&raw[12..12 + label_end]).into_owned(),
                flags: u32::from_le_bytes(raw[28..32].try_into().unwrap()),
            });
        } else if raw[..2] == MD5_MAGIC {
            let digest = Md5::digest(&bytes[..i * ENTRY_LEN]);
            if digest[..] != raw[16..32] {
                return Err("partition table MD5 does not match".into());
            }
        } else if raw.iter().all(|&b| b == 0xFF) {
            break;
        } else {
            return Err(format!("partition table entry {i} is corrupt"));
        }
    }
    if entries.is_empty() {
        return Err("no partition table at 0x8000".into());
    }
    Ok(entries)
}

/// Checks a device table against the crossmx layout.
pub fn check(entries: &[Entry]) -> Result<(), String> {
    if entries.len() != CROSSMX_TABLE.len() {
        return Err(format!(
            "reader has {} partitions, crossmx expects {}",
            entries.len(),
            CROSSMX_TABLE.len()
        ));
    }
    for (got, want) in entries.iter().zip(CROSSMX_TABLE.iter()) {
        let same = got.kind == want.kind
            && got.subtype == want.subtype
            && got.offset == want.offset
            && got.size == want.size
            && got.label == want.label
            && got.flags == 0;
        if !same {
            return Err(format!(
                "partition {} differs: reader has [{got}]",
                want.label
            ));
        }
    }
    Ok(())
}

/// Builds the binary table for tests and fakes.
#[cfg(test)]
pub fn encode(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    for e in entries {
        out.extend_from_slice(&ENTRY_MAGIC);
        out.push(e.kind);
        out.push(e.subtype);
        out.extend_from_slice(&e.offset.to_le_bytes());
        out.extend_from_slice(&e.size.to_le_bytes());
        let mut label = [0u8; 16];
        label[..e.label.len()].copy_from_slice(e.label.as_bytes());
        out.extend_from_slice(&label);
        out.extend_from_slice(&e.flags.to_le_bytes());
    }
    let digest = Md5::digest(&out);
    out.extend_from_slice(&MD5_MAGIC);
    out.extend_from_slice(&[0xFF; 14]);
    out.extend_from_slice(&digest);
    out.resize(TABLE_LEN as usize, 0xFF);
    out
}

#[cfg(test)]
pub fn crossmx_entries() -> Vec<Entry> {
    CROSSMX_TABLE
        .iter()
        .map(|e| Entry {
            kind: e.kind,
            subtype: e.subtype,
            offset: e.offset,
            size: e.size,
            label: e.label.into(),
            flags: 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_passes() {
        let table = encode(&crossmx_entries());
        let parsed = parse(&table).unwrap();
        assert_eq!(parsed, crossmx_entries());
        check(&parsed).unwrap();
    }

    #[test]
    fn different_tables_fail() {
        let mut e = crossmx_entries();
        e[2].size = 0x30_0000;
        assert!(check(&parse(&encode(&e)).unwrap()).is_err());
        let mut e = crossmx_entries();
        e.pop();
        assert!(check(&e).is_err());
        let mut e = crossmx_entries();
        e[3].flags = 1;
        assert!(check(&e).is_err());
    }

    #[test]
    fn bad_md5_and_blank_fail() {
        let mut table = encode(&crossmx_entries());
        table[4] ^= 1;
        assert!(parse(&table).is_err());
        assert!(parse(&[0xFF; TABLE_LEN as usize]).is_err());
        assert!(parse(&[0x00; TABLE_LEN as usize]).is_err());
    }
}
