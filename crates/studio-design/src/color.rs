//! Colours as 0xRRGGBB values, and the WCAG 2.x contrast maths.

/// An opaque sRGB colour written as 0xRRGGBB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u32);

impl Rgb {
    pub const fn r(self) -> u8 {
        (self.0 >> 16) as u8
    }

    pub const fn g(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub const fn b(self) -> u8 {
        self.0 as u8
    }

    pub fn hsla(self) -> gpui::Hsla {
        gpui::rgb(self.0).into()
    }

    /// WCAG relative luminance, from 0.0 (black) to 1.0 (white).
    pub fn relative_luminance(self) -> f64 {
        let linear = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r()) + 0.7152 * linear(self.g()) + 0.0722 * linear(self.b())
    }
}

/// WCAG contrast ratio between two colours, from 1.0 to 21.0.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (a.relative_luminance(), b.relative_luminance());
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_21() {
        let ratio = contrast_ratio(Rgb(0x000000), Rgb(0xffffff));
        assert!((ratio - 21.0).abs() < 1e-9, "{ratio}");
        assert_eq!(ratio, contrast_ratio(Rgb(0xffffff), Rgb(0x000000)));
    }

    #[test]
    fn same_colour_is_1() {
        assert!((contrast_ratio(Rgb(0x3d6652), Rgb(0x3d6652)) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn channels_split() {
        let c = Rgb(0x12_34_56);
        assert_eq!((c.r(), c.g(), c.b()), (0x12, 0x34, 0x56));
    }
}
