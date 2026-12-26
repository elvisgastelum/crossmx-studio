//! Spacing, sizes, radii and type metrics sit on the 4 px grid.

use studio_design::tokens::{border, radius, size, spacing, typography};

fn on_grid(group: &str, value: f32) {
    assert!(
        value > 0.0 && value % 4.0 == 0.0,
        "{group}: {value} is not a positive multiple of 4"
    );
}

#[test]
fn tokens_are_multiples_of_4() {
    for &v in spacing::ALL {
        on_grid("spacing", v);
    }
    for &v in size::ALL {
        on_grid("size", v);
    }
    for &v in radius::ALL {
        on_grid("radius", v);
    }
    for s in typography::ALL {
        on_grid("type size", s.size);
        on_grid("type line height", s.line_height);
    }
}

#[test]
fn hairline_is_the_only_exception() {
    assert_eq!(border::HAIRLINE, 1.0);
}
