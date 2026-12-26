//! Installs the tokens into the gpui-kit theme.

use gpui::{App, px};
use gpui_kit::component::{Theme, ThemeMode};

use crate::{
    fonts::UiFont,
    theme::Appearance,
    tokens::{motion, radius, typography},
};

/// Switches the kit to `appearance` and applies the CrossMX tokens. Colours
/// not listed here keep the kit defaults.
pub fn apply(cx: &mut App, appearance: Appearance, font: UiFont) {
    let mode = match appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    // `change` loads the mode's colours, so edit them in a second update.
    Theme::change(mode, None, cx);
    let p = appearance.palette();
    Theme::update(cx, |t| {
        t.font_family = font.family().into();
        t.font_size = px(typography::BODY.size);
        t.radius = px(radius::MD);
        t.radius_lg = px(radius::LG);
        t.motion.duration_fast = motion::FAST;
        t.motion.duration_normal = motion::NORMAL;

        let c = &mut t.colors;
        c.background = p.background.hsla();
        c.foreground = p.text.hsla();
        c.border = p.divider.hsla();
        c.input = p.control_border.hsla();
        c.ring = p.focus_ring.hsla();
        c.primary = p.button.hsla();
        c.primary_hover = p.button_hover.hsla();
        c.primary_active = p.accent_hover.hsla();
        c.primary_foreground = p.button_text.hsla();
        c.button_primary = p.button.hsla();
        c.button_primary_hover = p.button_hover.hsla();
        c.button_primary_active = p.accent_hover.hsla();
        c.button_primary_foreground = p.button_text.hsla();
        c.muted_foreground = p.text_muted.hsla();
        c.link = p.accent.hsla();
        c.link_hover = p.accent_hover.hsla();
        c.accent = p.accent_subtle.hsla();
        c.accent_foreground = p.text.hsla();
        c.danger = p.danger.hsla();
        c.danger_hover = p.danger_hover.hsla();
        c.danger_foreground = p.button_text.hsla();
        c.button_danger = p.danger.hsla();
        c.button_danger_hover = p.danger_hover.hsla();
        c.button_danger_active = p.danger_hover.hsla();
        c.button_danger_foreground = p.button_text.hsla();
        c.info = p.info.hsla();
        c.info_foreground = p.button_text.hsla();
        c.success = p.accent.hsla();
        c.success_foreground = p.button_text.hsla();
        c.popover = p.surface.hsla();
        c.popover_foreground = p.text.hsla();

        // Controls the gallery draws with kit colours: default button, list,
        // table, tabs, progress and the muted fill.
        c.button = p.surface.hsla();
        c.button_hover = p.accent_subtle.hsla();
        c.button_active = p.divider.hsla();
        c.button_foreground = p.text.hsla();
        c.secondary = p.surface.hsla();
        c.secondary_hover = p.accent_subtle.hsla();
        c.secondary_active = p.divider.hsla();
        c.secondary_foreground = p.text.hsla();
        c.muted = p.divider.hsla();
        c.selection = p.accent_subtle.hsla();
        c.caret = p.text.hsla();
        c.progress_bar = p.button.hsla();
        c.list = p.surface.hsla();
        c.list_even = p.surface.hsla();
        c.list_head = p.surface.hsla();
        c.list_hover = p.accent_subtle.hsla();
        c.list_active = p.accent_subtle.hsla();
        c.list_active_border = p.accent.hsla();
        c.table = p.surface.hsla();
        c.table_even = p.surface.hsla();
        c.table_head = p.background.hsla();
        c.table_head_foreground = p.text_secondary.hsla();
        c.table_foot = p.background.hsla();
        c.table_foot_foreground = p.text_secondary.hsla();
        c.table_hover = p.accent_subtle.hsla();
        c.table_active = p.accent_subtle.hsla();
        c.table_active_border = p.accent.hsla();
        c.table_row_border = p.divider.hsla();
        c.tab = p.background.hsla();
        c.tab_bar = p.background.hsla();
        c.tab_bar_segmented = p.accent_subtle.hsla();
        c.tab_active = p.surface.hsla();
        c.tab_active_foreground = p.text.hsla();
        c.tab_foreground = p.text_secondary.hsla();
    });
}
