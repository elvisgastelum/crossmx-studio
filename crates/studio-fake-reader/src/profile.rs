/// What a board reports about itself in `/api/status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// `device`: "X3" or "X4" on X3/X4 builds, the FreeInk board name on others.
    pub device: String,
    /// `version`: the firmware version.
    pub version: String,
    /// The board tag in the firmware image (`FirmwareBoardTag.cpp`). Not sent
    /// over HTTP.
    pub board_tag: String,
    /// `serial` from the eFuse block; `None` sends "Not found".
    pub serial: Option<String>,
    /// `freeHeap` in bytes.
    pub free_heap: u64,
    /// `embeddedFonts`: the build keeps book fonts.
    pub embedded_fonts: bool,
}

const VERSION: &str = "2.1.0";

impl Profile {
    /// Xteink X3. Shares the X4's binary and reports "X3" after detection.
    pub fn x3() -> Self {
        Self {
            device: "X3".into(),
            version: VERSION.into(),
            board_tag: "x4".into(),
            serial: Some("X3FAKE0001".into()),
            free_heap: 180_000,
            embedded_fonts: false,
        }
    }

    /// Xteink X4.
    pub fn x4() -> Self {
        Self {
            device: "X4".into(),
            version: VERSION.into(),
            board_tag: "x4".into(),
            serial: Some("X4FAKE0001".into()),
            free_heap: 180_000,
            embedded_fonts: false,
        }
    }

    /// Xteink X4 Pro. Its build is not an X3/X4 build, so `device` is the
    /// FreeInk board name (freeink-sdk `BoardConfig.h`, `XTEINK_X4_PRO`).
    /// Not yet checked on hardware.
    pub fn x4_pro() -> Self {
        Self {
            device: "xteink_x4_pro".into(),
            version: VERSION.into(),
            board_tag: "x4pro".into(),
            serial: Some("X4PFAKE0001".into()),
            free_heap: 8_000_000,
            embedded_fonts: true,
        }
    }

    /// A FreeInk board the app does not support.
    pub fn unknown() -> Self {
        Self {
            device: "m5stack_papercolor".into(),
            version: VERSION.into(),
            board_tag: "m5".into(),
            serial: None,
            free_heap: 4_000_000,
            embedded_fonts: false,
        }
    }
}

impl Default for Profile {
    fn default() -> Self {
        Self::x4()
    }
}
