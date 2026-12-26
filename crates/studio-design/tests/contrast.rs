//! WCAG contrast of the palettes: 4.5:1 for text, 3:1 for controls.

use studio_design::{
    Rgb,
    color::contrast_ratio,
    theme::{DARK, LIGHT, Palette},
};

fn themes() -> [(&'static str, &'static Palette); 2] {
    [("light", &LIGHT), ("dark", &DARK)]
}

fn check(theme: &str, pair: &str, fg: Rgb, bg: Rgb, min: f64) {
    let ratio = contrast_ratio(fg, bg);
    assert!(
        ratio >= min,
        "{theme}: {pair} is {ratio:.2}:1, needs {min}:1 ({fg:?} on {bg:?})"
    );
}

#[test]
fn text_has_4_5_to_1() {
    for (theme, p) in themes() {
        let texts = [
            ("text", p.text),
            ("text_secondary", p.text_secondary),
            ("text_muted", p.text_muted),
            ("accent", p.accent),
            ("danger", p.danger),
            ("warning_text", p.warning_text),
            ("info", p.info),
        ];
        for (name, colour) in texts {
            check(
                theme,
                &format!("{name} on background"),
                colour,
                p.background,
                4.5,
            );
            check(theme, &format!("{name} on surface"), colour, p.surface, 4.5);
        }
        check(theme, "text on accent_subtle", p.text, p.accent_subtle, 4.5);
        check(
            theme,
            "danger on danger_subtle",
            p.danger,
            p.danger_subtle,
            4.5,
        );
        check(
            theme,
            "warning_text on warning_subtle",
            p.warning_text,
            p.warning_subtle,
            4.5,
        );
        check(theme, "button_text on button", p.button_text, p.button, 4.5);
        check(
            theme,
            "button_text on button_hover",
            p.button_text,
            p.button_hover,
            4.5,
        );
    }
}

#[test]
fn controls_and_focus_ring_have_3_to_1() {
    for (theme, p) in themes() {
        let parts = [
            ("control_border", p.control_border),
            ("focus_ring", p.focus_ring),
            ("button", p.button),
        ];
        for (name, colour) in parts {
            check(
                theme,
                &format!("{name} on background"),
                colour,
                p.background,
                3.0,
            );
            check(theme, &format!("{name} on surface"), colour, p.surface, 3.0);
        }
    }
}

/// The kit draws the ring at 50 % alpha, so check the blended colour.
#[test]
fn focus_ring_at_half_alpha_has_3_to_1() {
    let blend = |a: Rgb, b: Rgb| {
        let mix = |x: u8, y: u8| ((u16::from(x) + u16::from(y)) / 2) as u32;
        Rgb(mix(a.r(), b.r()) << 16 | mix(a.g(), b.g()) << 8 | mix(a.b(), b.b()))
    };
    for (theme, p) in themes() {
        for (name, base) in [("background", p.background), ("surface", p.surface)] {
            check(
                theme,
                &format!("focus_ring at 50 % on {name}"),
                blend(p.focus_ring, base),
                base,
                3.0,
            );
        }
    }
}
