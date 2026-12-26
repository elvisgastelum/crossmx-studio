//! Fonts, licences and the kit theme.
//!
//! The kit test platform has a fake text system (every font is id 1), so this
//! test uses the real platform text system, as the spike's `window_image` test
//! does. macOS creates it only on the main thread, hence no test harness.

use std::sync::Arc;

use gpui::{Font, FontWeight, font};
use gpui_kit::{HeadlessAppContext, assets::Assets, component::ActiveTheme as _};
use studio_design::{Appearance, UiFont, fonts, kit, theme::DARK};

fn context() -> HeadlessAppContext {
    HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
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

fn main() {
    let tests: [(&str, fn()); 3] = [
        (
            "weights_resolve_to_bundled_faces",
            weights_resolve_to_bundled_faces,
        ),
        ("licence_texts_are_bundled", licence_texts_are_bundled),
        ("kit_theme_takes_the_tokens", kit_theme_takes_the_tokens),
    ];
    for (name, test) in tests {
        test();
        println!("fonts: PASS {name}");
    }
}
