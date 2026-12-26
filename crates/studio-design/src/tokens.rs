//! Spacing, size, radius, border, type and motion tokens, in logical pixels.
//! Everything sits on a 4 px grid; the 1 px hairline is the one exception.

/// Declares `pub const` f32 tokens and an `ALL` slice built from the same
/// list, so a token cannot exist without being in the grid test.
macro_rules! f32_tokens {
    ($($(#[$doc:meta])* $name:ident = $value:expr;)+) => {
        $($(#[$doc])* pub const $name: f32 = $value;)+

        pub const ALL: &[f32] = &[$($name),+];
    };
}

pub mod spacing {
    f32_tokens! {
        XS = 4.0;
        SM = 8.0;
        MD = 12.0;
        LG = 16.0;
        XL = 24.0;
        XXL = 32.0;
        XXXL = 48.0;
    }
}

pub mod size {
    f32_tokens! {
        /// Smallest pointer target (WCAG 2.2 target size).
        TARGET_MIN = 24.0;
        CONTROL_HEIGHT = 32.0;
        ICON = 16.0;
        ICON_LG = 24.0;
    }
}

pub mod radius {
    f32_tokens! {
        SM = 4.0;
        MD = 8.0;
        LG = 12.0;
    }
}

pub mod border {
    /// The only value off the 4 px grid.
    pub const HAIRLINE: f32 = 1.0;
}

pub mod typography {
    use gpui::FontWeight;

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct TypeStyle {
        pub size: f32,
        pub line_height: f32,
        pub weight: FontWeight,
    }

    const fn style(size: f32, line_height: f32, weight: f32) -> TypeStyle {
        TypeStyle {
            size,
            line_height,
            weight: FontWeight(weight),
        }
    }

    pub const CAPTION: TypeStyle = style(12.0, 16.0, 400.0);
    pub const BODY: TypeStyle = style(16.0, 24.0, 400.0);
    pub const BODY_MEDIUM: TypeStyle = style(16.0, 24.0, 500.0);
    pub const TITLE: TypeStyle = style(20.0, 28.0, 600.0);
    pub const HEADING: TypeStyle = style(24.0, 32.0, 600.0);
    pub const DISPLAY: TypeStyle = style(32.0, 40.0, 800.0);

    pub const ALL: &[TypeStyle] = &[CAPTION, BODY, BODY_MEDIUM, TITLE, HEADING, DISPLAY];
}

pub mod motion {
    use std::time::Duration;

    /// Button hover and press (`web.css`: .15s).
    pub const FAST: Duration = Duration::from_millis(150);
    /// Toggles and larger changes (`web.css`: 0.3s).
    pub const NORMAL: Duration = Duration::from_millis(300);

    /// `base`, or no time at all when the user asked for reduced motion.
    pub fn duration(base: Duration, reduce_motion: bool) -> Duration {
        if reduce_motion { Duration::ZERO } else { base }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reduced_motion_is_instant() {
            assert_eq!(duration(FAST, true), Duration::ZERO);
            assert_eq!(duration(FAST, false), FAST);
        }
    }
}
