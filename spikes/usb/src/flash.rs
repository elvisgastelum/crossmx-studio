//! Safety checks and the write order for flashing over the serial bootloader.
//!
//! Every check runs before the first write. The app goes to 0x10000 and is
//! MD5-checked; only then does boot_app0 go to 0xe000, so a cut write leaves
//! otadata as it was.

use crate::image::{AppImage, Chip, HEADER_LEN, IMAGE_MAGIC, SEGMENT_HEADER_LEN, Segment};
use crate::known::KnownBoards;
use crate::partition::{self, APP0_LEN, APP0_OFFSET, APP1_OFFSET, OTADATA_LEN, OTADATA_OFFSET};
use md5::{Digest, Md5};
use std::fmt;
use std::time::{Duration, Instant};

/// The reader as the serial bootloader shows it. The real one wraps espflash.
pub trait Device {
    fn chip(&self) -> Chip;
    fn mac(&mut self) -> Result<Option<String>, String>;
    fn security(&mut self) -> Result<Security, String>;
    fn read(&mut self, offset: u32, len: u32) -> Result<Vec<u8>, String>;
    fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), String>;
    fn md5(&mut self, offset: u32, len: u32) -> Result<[u8; 16], String>;
}

/// GET_SECURITY_INFO flags (espflash `connection/mod.rs`).
const SECURE_BOOT_EN: u32 = 1 << 0;
const SECURE_DOWNLOAD_ENABLE: u32 = 1 << 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Security {
    pub flags: u32,
    pub flash_crypt_cnt: u8,
    /// espflash detected secure download mode while connecting.
    pub secure_download_mode: bool,
}

impl Security {
    pub fn secure_boot(&self) -> bool {
        self.flags & SECURE_BOOT_EN != 0
    }
    pub fn flash_encryption(&self) -> bool {
        self.flash_crypt_cnt.count_ones() % 2 == 1
    }
    pub fn restricted_download(&self) -> bool {
        self.secure_download_mode || self.flags & SECURE_DOWNLOAD_ENABLE != 0
    }
}

/// Why the tool refused to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    NotConfirmed,
    BadBootApp0(String),
    SecureBoot,
    FlashEncryption,
    RestrictedDownload,
    WrongChip { image: Chip, reader: Chip },
    NoMac,
    PartitionTable(String),
    TagMissing { mac: String },
    TagMismatch { image: String, reader: String },
    Md5Mismatch { offset: u32 },
    Device(String),
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stop::NotConfirmed => write!(f, "not confirmed: pass --i-read-the-usb-warning"),
            Stop::BadBootApp0(why) => write!(f, "boot_app0: {why}"),
            Stop::SecureBoot => write!(f, "secure boot is on"),
            Stop::FlashEncryption => write!(f, "flash encryption is on"),
            Stop::RestrictedDownload => write!(f, "restricted (secure) download mode is on"),
            Stop::WrongChip { image, reader } => {
                write!(f, "wrong chip: image is for {image}, reader is {reader}")
            }
            Stop::NoMac => write!(f, "cannot read the chip MAC"),
            Stop::PartitionTable(why) => write!(f, "different partition table: {why}"),
            Stop::TagMissing { mac } => write!(
                f,
                "the reader's app has no board tag and MAC {mac} was not recorded with this board"
            ),
            Stop::TagMismatch { image, reader } => {
                write!(f, "board tag differs: image {image}, reader {reader}")
            }
            Stop::Md5Mismatch { offset } => write!(f, "MD5 differs after writing {offset:#x}"),
            Stop::Device(why) => write!(f, "reader error: {why}"),
        }
    }
}

impl From<String> for Stop {
    fn from(why: String) -> Stop {
        Stop::Device(why)
    }
}

/// What the checks found on the reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub mac: String,
    pub reader_tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub app_bytes: usize,
    pub app_time: Duration,
}

pub fn check_boot_app0(bytes: &[u8]) -> Result<(), Stop> {
    if bytes.len() != OTADATA_LEN {
        return Err(Stop::BadBootApp0(format!(
            "{} bytes, expected {OTADATA_LEN}",
            bytes.len()
        )));
    }
    Ok(())
}

/// Security stops. Runs before anything else reads the reader.
pub fn check_security(sec: &Security) -> Result<(), Stop> {
    if sec.restricted_download() {
        return Err(Stop::RestrictedDownload);
    }
    if sec.secure_boot() {
        return Err(Stop::SecureBoot);
    }
    if sec.flash_encryption() {
        return Err(Stop::FlashEncryption);
    }
    Ok(())
}

/// Reads the board tag of the installed apps in app0 and app1. Both slots
/// count because a reader may boot app1 after an OTA update; two different
/// tags are an error. `Ok(None)` when neither slot holds a tagged app.
pub fn read_reader_tag(dev: &mut dyn Device) -> Result<Option<String>, String> {
    let app0 = slot_tag(dev, APP0_OFFSET)?;
    let app1 = slot_tag(dev, APP1_OFFSET)?;
    match (app0, app1) {
        (Some(a), Some(b)) if a != b => Err(format!("app0 is tagged {a} but app1 is tagged {b}")),
        (a, b) => Ok(a.or(b)),
    }
}

/// Walks the segment headers of the app at `slot` and scans only its data
/// segments. `Ok(None)` when the slot holds no valid app.
fn slot_tag(dev: &mut dyn Device, slot: u32) -> Result<Option<String>, String> {
    let header = dev.read(slot, HEADER_LEN as u32)?;
    if header.len() != HEADER_LEN || header[0] != IMAGE_MAGIC {
        return Ok(None);
    }
    let segments = header[1] as usize;
    if segments == 0 || segments > 16 {
        return Ok(None);
    }
    let mut pos = HEADER_LEN as u32;
    let mut tag = None;
    for _ in 0..segments {
        let seg = Segment::parse(&dev.read(slot + pos, SEGMENT_HEADER_LEN as u32)?);
        let data_start = pos + SEGMENT_HEADER_LEN as u32;
        let Some(end) = data_start.checked_add(seg.len) else {
            return Ok(None);
        };
        if end as usize > APP0_LEN {
            return Ok(None);
        }
        if seg.is_drom() && seg.len > 0 {
            let data = dev.read(slot + data_start, seg.len)?;
            if let Some(found) = crate::image::find_board_tag(&data)? {
                match &tag {
                    Some(prev) if *prev != found => {
                        return Err(format!("two board tags on reader: {prev} and {found}"));
                    }
                    _ => tag = Some(found),
                }
            }
        }
        pos = end;
    }
    Ok(tag)
}

/// The board check: tags must match; a missing reader tag is allowed only
/// when the MAC was recorded with the image's board.
pub fn check_board(
    image_board: &str,
    reader_tag: Option<&str>,
    mac: &str,
    known: &KnownBoards,
) -> Result<(), Stop> {
    match reader_tag {
        Some(tag) if tag == image_board => Ok(()),
        Some(tag) => Err(Stop::TagMismatch {
            image: image_board.into(),
            reader: tag.into(),
        }),
        None => match known.get(mac) {
            Some(board) if board == image_board => Ok(()),
            Some(board) => Err(Stop::TagMismatch {
                image: image_board.into(),
                reader: board.into(),
            }),
            None => Err(Stop::TagMissing { mac: mac.into() }),
        },
    }
}

/// Runs every check and writes nothing.
pub fn preflight(
    dev: &mut dyn Device,
    image: &AppImage,
    known: &KnownBoards,
) -> Result<Checked, Stop> {
    check_security(&dev.security()?)?;
    let reader = dev.chip();
    if reader != image.chip {
        return Err(Stop::WrongChip {
            image: image.chip.clone(),
            reader,
        });
    }
    let mac = dev.mac()?.ok_or(Stop::NoMac)?;
    let table = dev.read(partition::TABLE_OFFSET, partition::TABLE_LEN)?;
    let entries = partition::parse(&table).map_err(Stop::PartitionTable)?;
    partition::check(&entries).map_err(Stop::PartitionTable)?;
    let reader_tag = read_reader_tag(dev)?;
    check_board(&image.board, reader_tag.as_deref(), &mac, known)?;
    Ok(Checked { mac, reader_tag })
}

/// Checks, then writes the app, verifies its MD5, and writes boot_app0 last.
/// `confirmed` is the user's explicit answer to the USB-locked warning.
pub fn flash(
    dev: &mut dyn Device,
    image: &AppImage,
    boot_app0: &[u8],
    known: &mut KnownBoards,
    confirmed: bool,
) -> Result<Written, Stop> {
    if !confirmed {
        return Err(Stop::NotConfirmed);
    }
    check_boot_app0(boot_app0)?;
    let checked = preflight(dev, image, known)?;

    let started = Instant::now();
    dev.write(APP0_OFFSET, &image.bytes)?;
    verify_md5(dev, APP0_OFFSET, &image.bytes)?;
    let app_time = started.elapsed();

    dev.write(OTADATA_OFFSET, boot_app0)?;
    verify_md5(dev, OTADATA_OFFSET, boot_app0)?;

    known.record(&checked.mac, &image.board);
    Ok(Written {
        app_bytes: image.bytes.len(),
        app_time,
    })
}

fn verify_md5(dev: &mut dyn Device, offset: u32, data: &[u8]) -> Result<(), Stop> {
    let want: [u8; 16] = Md5::digest(data).into();
    if dev.md5(offset, data.len() as u32)? != want {
        return Err(Stop::Md5Mismatch { offset });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::test_app;
    use std::collections::BTreeMap;

    /// Flash held in memory, with every call logged.
    struct Fake {
        chip: Chip,
        mac: Option<String>,
        security: Security,
        flash: BTreeMap<u32, u8>,
        log: Vec<String>,
        /// Flip a byte after writing at this offset, to fail the MD5.
        corrupt_at: Option<u32>,
    }

    impl Fake {
        fn new(chip: Chip) -> Fake {
            let mut f = Fake {
                chip,
                mac: Some("aa:bb:cc:dd:ee:ff".into()),
                security: Security::default(),
                flash: BTreeMap::new(),
                log: Vec::new(),
                corrupt_at: None,
            };
            f.put(
                partition::TABLE_OFFSET,
                &partition::encode(&partition::crossmx_entries()),
            );
            f
        }

        fn put(&mut self, offset: u32, data: &[u8]) {
            for (i, b) in data.iter().enumerate() {
                self.flash.insert(offset + i as u32, *b);
            }
        }

        fn get(&self, offset: u32, len: u32) -> Vec<u8> {
            (offset..offset + len)
                .map(|a| *self.flash.get(&a).unwrap_or(&0xFF))
                .collect()
        }

        /// Installs an app in app0 with one data segment holding `tag`.
        fn with_app(self, tag: Option<&str>) -> Fake {
            self.with_app_at(APP0_OFFSET, tag)
        }

        fn with_app_at(mut self, slot: u32, tag: Option<&str>) -> Fake {
            let mut seg = vec![0u8; 16];
            if let Some(t) = tag {
                seg.extend_from_slice(crate::image::BOARD_TAG_MAGIC);
                seg.extend_from_slice(t.as_bytes());
                seg.push(b';');
            }
            let mut app = vec![0u8; HEADER_LEN];
            app[0] = IMAGE_MAGIC;
            app[1] = 2;
            // An instruction segment first, which must not be scanned.
            app.extend_from_slice(&0x4200_0000u32.to_le_bytes());
            app.extend_from_slice(&4u32.to_le_bytes());
            app.extend_from_slice(&[0; 4]);
            app.extend_from_slice(&0x3C00_0000u32.to_le_bytes());
            app.extend_from_slice(&(seg.len() as u32).to_le_bytes());
            app.extend_from_slice(&seg);
            self.put(slot, &app);
            self
        }

        fn writes(&self) -> Vec<&String> {
            self.log.iter().filter(|l| l.starts_with("write")).collect()
        }
    }

    impl Device for Fake {
        fn chip(&self) -> Chip {
            self.chip.clone()
        }
        fn mac(&mut self) -> Result<Option<String>, String> {
            self.log.push("mac".into());
            Ok(self.mac.clone())
        }
        fn security(&mut self) -> Result<Security, String> {
            self.log.push("security".into());
            Ok(self.security)
        }
        fn read(&mut self, offset: u32, len: u32) -> Result<Vec<u8>, String> {
            self.log.push(format!("read {offset:#x}"));
            Ok(self.get(offset, len))
        }
        fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), String> {
            self.log.push(format!("write {offset:#x}"));
            self.put(offset, data);
            if self.corrupt_at == Some(offset) {
                let b = self.flash.get_mut(&offset).unwrap();
                *b ^= 0xFF;
            }
            Ok(())
        }
        fn md5(&mut self, offset: u32, len: u32) -> Result<[u8; 16], String> {
            self.log.push(format!("md5 {offset:#x}"));
            Ok(Md5::digest(self.get(offset, len)).into())
        }
    }

    fn x4_image() -> AppImage {
        AppImage::parse(test_app(5, Some("x4")), APP0_LEN).unwrap()
    }

    fn boot() -> Vec<u8> {
        vec![0xAB; OTADATA_LEN]
    }

    fn run(fake: &mut Fake, known: &mut KnownBoards) -> Result<Written, Stop> {
        flash(fake, &x4_image(), &boot(), known, true)
    }

    #[test]
    fn writes_app_then_md5_then_boot_app0_last() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app(Some("x4"));
        let mut known = KnownBoards::default();
        run(&mut fake, &mut known).unwrap();
        let tail: Vec<_> = fake.log.iter().rev().take(4).rev().cloned().collect();
        assert_eq!(
            tail,
            ["write 0x10000", "md5 0x10000", "write 0xe000", "md5 0xe000"]
        );
        assert_eq!(fake.get(APP0_OFFSET, 30)[..], x4_image().bytes[..30]);
        assert_eq!(known.get("aa:bb:cc:dd:ee:ff"), Some("x4"));
    }

    #[test]
    fn security_is_checked_before_any_read() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app(Some("x4"));
        fake.security.flags = SECURE_BOOT_EN;
        assert_eq!(
            run(&mut fake, &mut KnownBoards::default()),
            Err(Stop::SecureBoot)
        );
        assert_eq!(fake.log, ["security"]);
    }

    #[test]
    fn stops_without_writing() {
        type Setup = fn(&mut Fake);
        let cases: [(Setup, Stop); 10] = [
            (|f| f.security.flash_crypt_cnt = 0b1, Stop::FlashEncryption),
            (
                |f| f.security.flash_crypt_cnt = 0b111,
                Stop::FlashEncryption,
            ),
            (
                |f| f.security.secure_download_mode = true,
                Stop::RestrictedDownload,
            ),
            (
                |f| f.security.flags = SECURE_DOWNLOAD_ENABLE,
                Stop::RestrictedDownload,
            ),
            (
                |f| f.chip = Chip::Esp32s3,
                Stop::WrongChip {
                    image: Chip::Esp32c3,
                    reader: Chip::Esp32s3,
                },
            ),
            (|f| f.mac = None, Stop::NoMac),
            (
                |f| f.put(partition::TABLE_OFFSET, &[0xFF; 0xC00]),
                Stop::PartitionTable("no partition table at 0x8000".into()),
            ),
            (
                |f| {
                    let mut e = partition::crossmx_entries();
                    e[2].size = 0x30_0000;
                    f.put(partition::TABLE_OFFSET, &partition::encode(&e));
                },
                Stop::PartitionTable(
                    "partition app0 differs: reader has [app0      type 0x00 subtype 0x10 \
                     offset 0x0010000 size 0x0300000 flags 0x0]"
                        .into(),
                ),
            ),
            (
                |f| f.put(APP0_OFFSET, &[0xFF; 64]),
                Stop::TagMissing {
                    mac: "aa:bb:cc:dd:ee:ff".into(),
                },
            ),
            (
                |f| *f = Fake::new(Chip::Esp32c3).with_app(Some("x4pro")),
                Stop::TagMismatch {
                    image: "x4".into(),
                    reader: "x4pro".into(),
                },
            ),
        ];
        for (setup, want) in cases {
            let mut fake = Fake::new(Chip::Esp32c3).with_app(Some("x4"));
            setup(&mut fake);
            assert_eq!(run(&mut fake, &mut KnownBoards::default()), Err(want));
            assert!(fake.writes().is_empty(), "wrote: {:?}", fake.log);
        }
    }

    #[test]
    fn app1_tag_counts_and_must_agree() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app_at(APP1_OFFSET, Some("x4"));
        run(&mut fake, &mut KnownBoards::default()).unwrap();

        let mut fake = Fake::new(Chip::Esp32c3)
            .with_app(Some("x4"))
            .with_app_at(APP1_OFFSET, Some("x4pro"));
        assert!(matches!(
            run(&mut fake, &mut KnownBoards::default()),
            Err(Stop::Device(_))
        ));
        assert!(fake.writes().is_empty());
    }

    #[test]
    fn missing_tag_on_app_without_tag() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app(None);
        let err = run(&mut fake, &mut KnownBoards::default()).unwrap_err();
        assert_eq!(
            err,
            Stop::TagMissing {
                mac: "aa:bb:cc:dd:ee:ff".into()
            }
        );
        assert!(fake.writes().is_empty());
    }

    #[test]
    fn missing_tag_allowed_only_for_recorded_mac_and_board() {
        let mut known = KnownBoards::default();
        known.record("AA:BB:CC:DD:EE:FF", "x4");
        let mut fake = Fake::new(Chip::Esp32c3);
        run(&mut fake, &mut known).unwrap();

        let mut other = KnownBoards::default();
        other.record("aa:bb:cc:dd:ee:ff", "x4pro");
        let mut fake = Fake::new(Chip::Esp32c3);
        assert_eq!(
            run(&mut fake, &mut other),
            Err(Stop::TagMismatch {
                image: "x4".into(),
                reader: "x4pro".into()
            })
        );
        let mut elsewhere = KnownBoards::default();
        elsewhere.record("11:22:33:44:55:66", "x4");
        let mut fake = Fake::new(Chip::Esp32c3);
        assert!(matches!(
            run(&mut fake, &mut elsewhere),
            Err(Stop::TagMissing { .. })
        ));
        assert!(fake.writes().is_empty());
    }

    #[test]
    fn md5_mismatch_stops_before_boot_app0() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app(Some("x4"));
        fake.corrupt_at = Some(APP0_OFFSET);
        let mut known = KnownBoards::default();
        assert_eq!(
            run(&mut fake, &mut known),
            Err(Stop::Md5Mismatch {
                offset: APP0_OFFSET
            })
        );
        assert_eq!(fake.writes(), ["write 0x10000"]);
        assert_eq!(known, KnownBoards::default());
    }

    #[test]
    fn needs_confirmation_and_valid_boot_app0() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app(Some("x4"));
        let mut known = KnownBoards::default();
        let img = x4_image();
        assert_eq!(
            flash(&mut fake, &img, &boot(), &mut known, false),
            Err(Stop::NotConfirmed)
        );
        assert!(matches!(
            flash(&mut fake, &img, &[0; 16], &mut known, true),
            Err(Stop::BadBootApp0(_))
        ));
        assert!(fake.log.is_empty());
    }

    #[test]
    fn preflight_never_writes() {
        let mut fake = Fake::new(Chip::Esp32c3).with_app(Some("x4"));
        let checked = preflight(&mut fake, &x4_image(), &KnownBoards::default()).unwrap();
        assert_eq!(checked.reader_tag.as_deref(), Some("x4"));
        assert!(fake.writes().is_empty());
        // The instruction segment at 0x10020 is skipped; only data is read.
        assert!(!fake.log.contains(&"read 0x10020".to_string()));
    }
}
