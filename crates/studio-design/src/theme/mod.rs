//! The light and dark colour palettes. Values come from the reader web UI
//! (`web.css` in crossmx-reader).

use crate::color::Rgb;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

impl Appearance {
    pub const fn palette(self) -> &'static Palette {
        match self {
            Appearance::Light => &LIGHT,
            Appearance::Dark => &DARK,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Window background.
    pub background: Rgb,
    /// Cards, panels and popovers.
    pub surface: Rgb,
    /// Body text and titles.
    pub text: Rgb,
    /// Labels.
    pub text_secondary: Rgb,
    /// Hints and captions.
    pub text_muted: Rgb,
    /// 1 px hairline between rows; decorative, not a control edge.
    pub divider: Rgb,
    /// Edge of inputs and other controls. `web.css` uses a 1.4:1 colour, below
    /// WCAG 1.4.11, so the muted text colour is used instead.
    pub control_border: Rgb,
    /// Links, selected state and success.
    pub accent: Rgb,
    pub accent_hover: Rgb,
    /// Selected row background.
    pub accent_subtle: Rgb,
    /// Primary button fill.
    pub button: Rgb,
    pub button_hover: Rgb,
    /// Text on `button` and `button_hover`.
    pub button_text: Rgb,
    /// The kit draws the ring at 50 % alpha, so the base is the text colour to
    /// keep 3:1 (WCAG 1.4.11) after the blend.
    pub focus_ring: Rgb,
    pub danger: Rgb,
    pub danger_hover: Rgb,
    pub danger_subtle: Rgb,
    pub warning_text: Rgb,
    pub warning_subtle: Rgb,
    pub info: Rgb,
}

impl Palette {
    /// Every colour with its field name, in a fixed order.
    pub fn entries(&self) -> [(&'static str, Rgb); 20] {
        [
            ("background", self.background),
            ("surface", self.surface),
            ("text", self.text),
            ("text_secondary", self.text_secondary),
            ("text_muted", self.text_muted),
            ("divider", self.divider),
            ("control_border", self.control_border),
            ("accent", self.accent),
            ("accent_hover", self.accent_hover),
            ("accent_subtle", self.accent_subtle),
            ("button", self.button),
            ("button_hover", self.button_hover),
            ("button_text", self.button_text),
            ("focus_ring", self.focus_ring),
            ("danger", self.danger),
            ("danger_hover", self.danger_hover),
            ("danger_subtle", self.danger_subtle),
            ("warning_text", self.warning_text),
            ("warning_subtle", self.warning_subtle),
            ("info", self.info),
        ]
    }
}

pub const LIGHT: Palette = Palette {
    background: Rgb(0xfafaf9),
    surface: Rgb(0xffffff),
    text: Rgb(0x1c1917),
    text_secondary: Rgb(0x57534e),
    text_muted: Rgb(0x706963),
    divider: Rgb(0xe7e5e4),
    control_border: Rgb(0x706963),
    accent: Rgb(0x3d6652),
    accent_hover: Rgb(0x305240),
    accent_subtle: Rgb(0xf0f5f3),
    button: Rgb(0x4a7a62),
    button_hover: Rgb(0x3d6652),
    button_text: Rgb(0xffffff),
    focus_ring: Rgb(0x1c1917),
    danger: Rgb(0xb42318),
    danger_hover: Rgb(0x912018),
    danger_subtle: Rgb(0xfef2f2),
    warning_text: Rgb(0x78561d),
    warning_subtle: Rgb(0xfdf6e6),
    info: Rgb(0x487690),
};

pub const DARK: Palette = Palette {
    background: Rgb(0x242321),
    surface: Rgb(0x302e2b),
    text: Rgb(0xfafaf9),
    text_secondary: Rgb(0xd6d3d1),
    text_muted: Rgb(0xa8a29e),
    divider: Rgb(0x504b45),
    control_border: Rgb(0xa8a29e),
    accent: Rgb(0x8fb9a6),
    accent_hover: Rgb(0xb3cfc2),
    accent_subtle: Rgb(0x35473d),
    button: Rgb(0x8fb9a6),
    button_hover: Rgb(0xb3cfc2),
    button_text: Rgb(0x1c1917),
    focus_ring: Rgb(0xfafaf9),
    danger: Rgb(0xfca5a5),
    danger_hover: Rgb(0xfecaca),
    danger_subtle: Rgb(0x492d2b),
    warning_text: Rgb(0xe7d4a8),
    warning_subtle: Rgb(0x403728),
    info: Rgb(0xa3c3d5),
};
