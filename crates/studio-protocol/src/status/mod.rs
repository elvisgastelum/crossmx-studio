//! `GET /api/status`: what a reader reports about itself.
//!
//! Older firmware leaves fields out and newer firmware may add some, so every
//! field is optional and unknown fields are ignored. A reply counts as a
//! reader only when it is a JSON object with a string `version`.

use serde_json::{Map, Value};

/// The plugin name sent as `?plugin=`, so the reader adds a `deviceId` that is
/// stable for this app.
pub const PLUGIN_NAME: &str = "crossmx-studio";

/// The reader's `serial` when its eFuse block holds none.
const SERIAL_NOT_FOUND: &str = "Not found";

/// A parsed `/api/status` reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub version: Option<String>,
    /// `firmwareFamily`, "crosspoint" on stock and crossmx firmware.
    pub firmware_family: Option<String>,
    pub plugin_api: Option<u64>,
    /// `pluginCapabilities`, split at commas.
    pub plugin_capabilities: Vec<String>,
    pub ip: Option<String>,
    pub mode: Option<Mode>,
    /// Wi-Fi signal in dBm; 0 in hotspot mode.
    pub rssi: Option<i64>,
    pub free_heap: Option<u64>,
    /// Seconds since boot.
    pub uptime: Option<u64>,
    pub embedded_fonts: Option<bool>,
    /// Stable per reader and plugin name; only sent with `?plugin=`.
    pub device_id: Option<String>,
    /// `device` as sent: "X3", "X4" or a FreeInk board name.
    pub device: Option<String>,
    /// `None` when the reader sends "Not found".
    pub serial: Option<String>,
}

/// Wi-Fi mode of the reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Joined a Wi-Fi network ("STA").
    Station,
    /// Runs its own hotspot ("AP").
    Hotspot,
    Other(String),
}

/// The board, from `device`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Board {
    X3,
    X4,
    /// Reports the FreeInk board name "xteink_x4_pro". Taken from the firmware
    /// source, not yet seen on hardware.
    X4Pro,
    /// Another board name.
    Other(String),
    /// No `device` field (older firmware).
    Unknown,
}

/// What the app does with a board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Supported,
    /// Untested board: only file transfer is offered.
    FilesOnly,
}

impl Board {
    pub fn from_device(device: Option<&str>) -> Self {
        match device {
            None => Self::Unknown,
            Some("X3") => Self::X3,
            Some("X4") => Self::X4,
            Some("xteink_x4_pro") => Self::X4Pro,
            Some(other) => Self::Other(other.to_owned()),
        }
    }

    pub fn support(&self) -> Support {
        match self {
            Self::X3 | Self::X4 | Self::X4Pro => Support::Supported,
            Self::Other(_) | Self::Unknown => Support::FilesOnly,
        }
    }
}

/// Why a reply is not a reader's status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotStatus {
    NotJson,
    NotAnObject,
    NoVersion,
}

impl std::fmt::Display for NotStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotJson => "the reply is not JSON",
            Self::NotAnObject => "the reply is not a JSON object",
            Self::NoVersion => "the reply has no firmware version",
        })
    }
}

impl Status {
    pub fn parse(body: &[u8]) -> Result<Self, NotStatus> {
        let value: Value = serde_json::from_slice(body).map_err(|_| NotStatus::NotJson)?;
        let Value::Object(doc) = value else {
            return Err(NotStatus::NotAnObject);
        };
        let version = string(&doc, "version").ok_or(NotStatus::NoVersion)?;
        Ok(Self {
            version: Some(version),
            firmware_family: string(&doc, "firmwareFamily"),
            plugin_api: doc.get("pluginApi").and_then(Value::as_u64),
            plugin_capabilities: string(&doc, "pluginCapabilities")
                .map(|caps| {
                    caps.split(',')
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            ip: string(&doc, "ip"),
            mode: string(&doc, "mode").map(|mode| match mode.as_str() {
                "STA" => Mode::Station,
                "AP" => Mode::Hotspot,
                _ => Mode::Other(mode),
            }),
            rssi: doc.get("rssi").and_then(Value::as_i64),
            free_heap: doc.get("freeHeap").and_then(Value::as_u64),
            uptime: doc.get("uptime").and_then(Value::as_u64),
            embedded_fonts: doc.get("embeddedFonts").and_then(Value::as_bool),
            device_id: string(&doc, "deviceId").filter(|id| !id.is_empty()),
            device: string(&doc, "device"),
            serial: string(&doc, "serial")
                .filter(|serial| !serial.is_empty() && serial != SERIAL_NOT_FOUND),
        })
    }

    pub fn board(&self) -> Board {
        Board::from_device(self.device.as_deref())
    }

    pub fn support(&self) -> Support {
        self.board().support()
    }
}

/// A string field; a field of another type counts as missing.
fn string(doc: &Map<String, Value>, key: &str) -> Option<String> {
    doc.get(key).and_then(Value::as_str).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_reply_is_read() {
        let status = Status::parse(
            br#"{"version":"2.1.0","firmwareFamily":"crosspoint","pluginApi":1,
            "pluginCapabilities":"catalog.lists, catalog.notices","ip":"192.168.1.9",
            "mode":"AP","rssi":0,"freeHeap":123,"uptime":5,"embeddedFonts":true,
            "deviceId":"ab12","device":"X3","serial":"SN1","newField":[1,2]}"#,
        )
        .unwrap();
        assert_eq!(status.version.as_deref(), Some("2.1.0"));
        assert_eq!(status.firmware_family.as_deref(), Some("crosspoint"));
        assert_eq!(status.plugin_api, Some(1));
        assert_eq!(
            status.plugin_capabilities,
            ["catalog.lists", "catalog.notices"]
        );
        assert_eq!(status.ip.as_deref(), Some("192.168.1.9"));
        assert_eq!(status.mode, Some(Mode::Hotspot));
        assert_eq!(status.rssi, Some(0));
        assert_eq!(status.free_heap, Some(123));
        assert_eq!(status.uptime, Some(5));
        assert_eq!(status.embedded_fonts, Some(true));
        assert_eq!(status.device_id.as_deref(), Some("ab12"));
        assert_eq!(status.board(), Board::X3);
        assert_eq!(status.serial.as_deref(), Some("SN1"));
    }

    #[test]
    fn older_firmware_reply_only_needs_a_version() {
        let status = Status::parse(br#"{"version":"0.9.0","mode":"STA"}"#).unwrap();
        assert_eq!(status.mode, Some(Mode::Station));
        assert_eq!(status.device, None);
        assert_eq!(status.board(), Board::Unknown);
        assert_eq!(status.support(), Support::FilesOnly);
        assert!(status.plugin_capabilities.is_empty());
    }

    #[test]
    fn serial_not_found_is_missing() {
        let status = Status::parse(br#"{"version":"1","serial":"Not found"}"#).unwrap();
        assert_eq!(status.serial, None);
    }

    #[test]
    fn fields_of_the_wrong_type_are_missing() {
        let status = Status::parse(br#"{"version":"1","rssi":"strong","device":4}"#).unwrap();
        assert_eq!(status.rssi, None);
        assert_eq!(status.device, None);
    }

    #[test]
    fn other_replies_are_not_status() {
        assert_eq!(Status::parse(b"<html>"), Err(NotStatus::NotJson));
        assert_eq!(Status::parse(b"[1]"), Err(NotStatus::NotAnObject));
        assert_eq!(
            Status::parse(br#"{"version":2}"#),
            Err(NotStatus::NoVersion)
        );
    }

    #[test]
    fn boards_and_support() {
        let cases = [
            (Some("X3"), Board::X3, Support::Supported),
            (Some("X4"), Board::X4, Support::Supported),
            (Some("xteink_x4_pro"), Board::X4Pro, Support::Supported),
            (
                Some("m5stack_papercolor"),
                Board::Other("m5stack_papercolor".into()),
                Support::FilesOnly,
            ),
            (None, Board::Unknown, Support::FilesOnly),
        ];
        for (device, board, support) in cases {
            assert_eq!(Board::from_device(device), board);
            assert_eq!(board.support(), support);
        }
    }
}
