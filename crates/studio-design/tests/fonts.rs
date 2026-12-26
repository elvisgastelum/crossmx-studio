//! Fonts, licences and the kit theme.
//!
//! The kit test platform has a fake text system (every font is id 1), so this
//! test uses the real platform text system, as the spike's `window_image` test
//! does. macOS creates it only on the main thread, hence no test harness.

use std::sync::Arc;

use gpui::{Font, FontWeight, font};
use gpui_kit::{HeadlessAppContext, assets::Assets, component::ActiveTheme as _};
use studio_design::{Appearance, Rgb, UiFont, color::contrast_ratio, fonts, kit, theme::DARK};

fn context() -> HeadlessAppContext {
    HeadlessAppContext::with_platform(
        // Windows headless has no real text system (gpui_platform_windows-0.3.0
        // src/platform.rs:64,195), so every font would resolve to FontId(1).
        gpui_kit::platform::current_platform(!cfg!(target_os = "windows")).text_system(),
        Arc::new(Assets),
        || Ok(None),
    )
}

/// Each family resolves its four weights to four distinct bundled faces, not
/// the fallback font.
fn weights_resolve_to_bundled_faces() {
    let mut cx = context();
    cx.update(|cx| fonts::register(cx).expect("fonts register"));
    let text_system = cx.text_system().clone();
    let fallback = text_system.resolve_font(&font("No Such Family"));
    for ui_font in [UiFont::UbuntuSans, UiFont::Inter] {
        let ids: Vec<_> = [400.0, 500.0, 600.0, 800.0]
            .map(|weight| {
                text_system.resolve_font(&Font {
                    weight: FontWeight(weight),
                    ..font(ui_font.family())
                })
            })
            .into();
        for (i, a) in ids.iter().enumerate() {
            assert_ne!(
                *a,
                fallback,
                "{} fell back to another font",
                ui_font.family()
            );
            for b in &ids[i + 1..] {
                assert_ne!(a, b, "{}: weights share a face ({ids:?})", ui_font.family());
            }
        }
    }
}

fn licence_texts_are_bundled() {
    let text = |name: &str| {
        fonts::LICENCES
            .iter()
            .find(|l| l.fonts == name)
            .unwrap_or_else(|| panic!("no licence for {name}"))
            .text
    };
    assert!(text("Ubuntu Sans").contains("UBUNTU FONT LICENCE Version 1.0"));
    assert!(text("Inter").contains("SIL OPEN FONT LICENSE Version 1.1"));
}

fn kit_theme_takes_the_tokens() {
    let mut cx = context();
    cx.update(|cx| {
        gpui_kit::init(cx);
        kit::apply(cx, Appearance::Dark, UiFont::Inter);
        let theme = cx.theme();
        assert_eq!(theme.font_family.as_ref(), "Inter");
        assert_eq!(theme.colors.background, DARK.background.hsla());
        assert!(theme.is_dark());
    });
}

/// Every fill and foreground pair the crate sets reaches 4.5:1 in both modes.
fn kit_pairs_have_contrast() {
    let mut cx = context();
    let mut failures = Vec::new();
    cx.update(|cx| {
        gpui_kit::init(cx);
        for appearance in [Appearance::Light, Appearance::Dark] {
            kit::apply(cx, appearance, UiFont::Inter);
            let c = &cx.theme().colors;
            let pairs = [
                ("primary", c.primary, c.primary_foreground),
                ("primary_hover", c.primary_hover, c.primary_foreground),
                (
                    "button_primary",
                    c.button_primary,
                    c.button_primary_foreground,
                ),
                (
                    "button_primary_hover",
                    c.button_primary_hover,
                    c.button_primary_foreground,
                ),
                ("danger", c.danger, c.danger_foreground),
                ("danger_hover", c.danger_hover, c.danger_foreground),
                ("primary_active", c.primary_active, c.primary_foreground),
                (
                    "button_primary_active",
                    c.button_primary_active,
                    c.button_primary_foreground,
                ),
                (
                    "button_danger_active",
                    c.button_danger_active,
                    c.button_danger_foreground,
                ),
                ("success", c.success, c.success_foreground),
                ("info", c.info, c.info_foreground),
                ("button_danger", c.button_danger, c.button_danger_foreground),
                (
                    "button_danger_hover",
                    c.button_danger_hover,
                    c.button_danger_foreground,
                ),
                ("background", c.background, c.foreground),
                ("popover", c.popover, c.popover_foreground),
                ("accent", c.accent, c.accent_foreground),
            ];
            for (name, fill, text) in pairs {
                let ratio = contrast_ratio(Rgb::from_hsla(fill), Rgb::from_hsla(text));
                if ratio < 4.5 {
                    failures.push(format!("{appearance:?} {name}: {ratio:.2}:1"));
                }
            }
        }
    });
    assert!(failures.is_empty(), "pairs below 4.5:1: {failures:?}");
}

fn main() {
    let tests: [(&str, fn()); 4] = [
        (
            "weights_resolve_to_bundled_faces",
            weights_resolve_to_bundled_faces,
        ),
        ("licence_texts_are_bundled", licence_texts_are_bundled),
        ("kit_theme_takes_the_tokens", kit_theme_takes_the_tokens),
        ("kit_pairs_have_contrast", kit_pairs_have_contrast),
    ];
    for (name, test) in tests {
        test();
        println!("fonts: PASS {name}");
    }
}
