//! ESP app images and the crossmx board tag.
//!
//! The firmware embeds `CROSSPOINT-BOARD-V1:<name>;` in its read-only data
//! (crossmx-reader `src/network/FirmwareBoardTag.cpp`). X3 and X4 share one
//! ESP32-C3 build tagged `x4`; X4 Pro is an ESP32-S3 build tagged `x4pro`.

use std::fmt;

pub const BOARD_TAG_MAGIC: &[u8] = b"CROSSPOINT-BOARD-V1:";
/// Same limit as the firmware scanner (`MAX_NAME` in FirmwareBoardTag.h).
const MAX_NAME: usize = 23;

pub const IMAGE_MAGIC: u8 = 0xE9;
/// Common header (8 bytes) plus extended header (16 bytes).
pub const HEADER_LEN: usize = 24;
pub const SEGMENT_HEADER_LEN: usize = 8;
/// Data bus range of ESP32-C3 and ESP32-S3, where `.rodata` and the tag live.
const DROM_START: u32 = 0x3C00_0000;
const DROM_END: u32 = 0x3E00_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chip {
    Esp32c3,
    Esp32s3,
    Other(String),
}

impl fmt::Display for Chip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Chip::Esp32c3 => write!(f, "ESP32-C3"),
            Chip::Esp32s3 => write!(f, "ESP32-S3"),
            Chip::Other(name) => write!(f, "{name}"),
        }
    }
}

impl Chip {
    /// Chip id from the image extended header (ESP-IDF `esp_chip_id_t`).
    pub fn from_image_id(id: u16) -> Chip {
        match id {
            5 => Chip::Esp32c3,
            9 => Chip::Esp32s3,
            other => Chip::Other(format!("chip id {other}")),
        }
    }
}

/// Boards this spike may flash, with the chip their build targets.
pub fn chip_for_board(board: &str) -> Option<Chip> {
    match board {
        "x4" => Some(Chip::Esp32c3),
        "x4pro" => Some(Chip::Esp32s3),
        _ => None,
    }
}

/// Finds the board tag in `bytes`.
///
/// Returns `Ok(None)` when there is no tag and an error when two different
/// names or a malformed name follow the magic.
pub fn find_board_tag(bytes: &[u8]) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    let mut start = 0;
    while let Some(pos) = find(&bytes[start..], BOARD_TAG_MAGIC) {
        let name_start = start + pos + BOARD_TAG_MAGIC.len();
        start = name_start;
        let rest = &bytes[name_start..];
        let Some(end) = rest.iter().take(MAX_NAME + 1).position(|&b| b == b';') else {
            // Overlong or unterminated: a chance byte match, as in the firmware.
            continue;
        };
        let name = &rest[..end];
        if !name.iter().all(|&b| b > 0x20 && b < 0x7F) {
            continue;
        }
        if name.is_empty() {
            return Err("board tag with an empty name".into());
        }
        let name = String::from_utf8_lossy(name).into_owned();
        match &found {
            Some(prev) if *prev != name => {
                return Err(format!("two board tags: {prev} and {name}"));
            }
            _ => found = Some(name),
        }
    }
    Ok(found)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// A checked app image ready to flash.
#[derive(Clone, Debug)]
pub struct AppImage {
    pub bytes: Vec<u8>,
    pub chip: Chip,
    pub board: String,
}

impl AppImage {
    pub fn parse(bytes: Vec<u8>, max_len: usize) -> Result<AppImage, String> {
        if bytes.len() < HEADER_LEN || bytes[0] != IMAGE_MAGIC {
            return Err("not an ESP app image (no 0xE9 magic)".into());
        }
        if bytes.len() > max_len {
            return Err(format!(
                "image is {} bytes, larger than the app0 partition ({max_len})",
                bytes.len()
            ));
        }
        let chip = Chip::from_image_id(u16::from_le_bytes([bytes[12], bytes[13]]));
        let board = find_board_tag(&bytes)?.ok_or("image has no board tag")?;
        let expected = chip_for_board(&board)
            .ok_or_else(|| format!("board tag {board} is not X3, X4 or X4 Pro"))?;
        if chip != expected {
            return Err(format!(
                "image is built for {chip} but its board tag {board} needs {expected}"
            ));
        }
        Ok(AppImage { bytes, chip, board })
    }
}

/// A segment header read from flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub load_addr: u32,
    pub len: u32,
}

impl Segment {
    pub fn parse(header: &[u8]) -> Segment {
        Segment {
            load_addr: u32::from_le_bytes([header[0], header[1], header[2], header[3]]),
            len: u32::from_le_bytes([header[4], header[5], header[6], header[7]]),
        }
    }

    pub fn is_drom(&self) -> bool {
        (DROM_START..DROM_END).contains(&self.load_addr)
    }
}

#[cfg(test)]
fn tagged(name: &str) -> Vec<u8> {
    let mut v = vec![0u8; 40];
    v.extend_from_slice(BOARD_TAG_MAGIC);
    v.extend_from_slice(name.as_bytes());
    v.push(b';');
    v.extend_from_slice(&[0u8; 8]);
    v
}

/// A minimal app image for tests.
#[cfg(test)]
pub fn test_app(chip_id: u16, board: Option<&str>) -> Vec<u8> {
    let mut v = vec![0u8; HEADER_LEN];
    v[0] = IMAGE_MAGIC;
    v[12..14].copy_from_slice(&chip_id.to_le_bytes());
    if let Some(b) = board {
        v.extend(tagged(b));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tag() {
        assert_eq!(find_board_tag(&tagged("x4")).unwrap(), Some("x4".into()));
        assert_eq!(find_board_tag(b"no tag here").unwrap(), None);
    }

    #[test]
    fn two_names_are_an_error() {
        let mut v = tagged("x4");
        v.extend(tagged("x4pro"));
        assert!(find_board_tag(&v).is_err());
        let mut same = tagged("x4");
        same.extend(tagged("x4"));
        assert_eq!(find_board_tag(&same).unwrap(), Some("x4".into()));
    }

    #[test]
    fn ignores_chance_matches() {
        let mut v = BOARD_TAG_MAGIC.to_vec();
        v.extend_from_slice(&[b'a'; 30]);
        v.push(b';');
        assert_eq!(find_board_tag(&v).unwrap(), None);
        let mut v = BOARD_TAG_MAGIC.to_vec();
        v.extend_from_slice(b"x\x01;");
        assert_eq!(find_board_tag(&v).unwrap(), None);
        let mut v = BOARD_TAG_MAGIC.to_vec();
        v.push(b';');
        assert!(find_board_tag(&v).is_err());
    }

    #[test]
    fn parses_matching_image() {
        let img = AppImage::parse(test_app(5, Some("x4")), 1 << 20).unwrap();
        assert_eq!(img.chip, Chip::Esp32c3);
        assert_eq!(img.board, "x4");
        assert!(AppImage::parse(test_app(9, Some("x4pro")), 1 << 20).is_ok());
    }

    #[test]
    fn rejects_bad_images() {
        assert!(AppImage::parse(vec![0u8; 64], 1 << 20).is_err());
        assert!(AppImage::parse(test_app(5, None), 1 << 20).is_err());
        assert!(AppImage::parse(test_app(9, Some("x4")), 1 << 20).is_err());
        assert!(AppImage::parse(test_app(5, Some("ws397")), 1 << 20).is_err());
        assert!(AppImage::parse(test_app(5, Some("x4")), 30).is_err());
    }
}
