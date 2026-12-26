//! Bundled fonts and their licences. Ubuntu Sans is the default; Inter can
//! replace it at run time.

use std::borrow::Cow;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFont {
    #[default]
    UbuntuSans,
    Inter,
}

impl UiFont {
    /// The family name inside the font files.
    pub const fn family(self) -> &'static str {
        match self {
            UiFont::UbuntuSans => "Ubuntu Sans",
            UiFont::Inter => "Inter",
        }
    }
}

macro_rules! font_file {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/",
                $name
            )) as &[u8],
        )
    };
}

/// File name and bytes of every bundled font.
pub const FONT_FILES: &[(&str, &[u8])] = &[
    font_file!("UbuntuSans-Regular.ttf"),
    font_file!("UbuntuSans-Medium.ttf"),
    font_file!("UbuntuSans-SemiBold.ttf"),
    font_file!("UbuntuSans-ExtraBold.ttf"),
    font_file!("Inter-Regular.ttf"),
    font_file!("Inter-Medium.ttf"),
    font_file!("Inter-SemiBold.ttf"),
    font_file!("Inter-ExtraBold.ttf"),
];

pub struct Licence {
    pub fonts: &'static str,
    pub name: &'static str,
    pub text: &'static str,
}

pub const LICENCES: &[Licence] = &[
    Licence {
        fonts: "Ubuntu Sans",
        name: "Ubuntu Font Licence 1.0",
        text: include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/UFL.txt"
        )),
    },
    Licence {
        fonts: "Inter",
        name: "SIL Open Font License 1.1",
        text: include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/OFL.txt"
        )),
    },
];

/// Installs the bundled fonts. Call it before the first layout.
pub fn register(cx: &gpui::App) -> gpui::Result<()> {
    cx.text_system().add_fonts(
        FONT_FILES
            .iter()
            .map(|(_, bytes)| Cow::Borrowed(*bytes))
            .collect(),
    )
}
