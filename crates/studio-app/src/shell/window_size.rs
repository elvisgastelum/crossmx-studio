//! The window size: the default, the smallest, and the saved one.

use gpui::{App, Bounds, Pixels, Size, WindowBounds, WindowOptions, px, size};
use studio_store::WindowSize;

/// Size of the first window, before any size is saved.
pub const DEFAULT: Size<Pixels> = size(px(1100.0), px(720.0));
/// The window never gets smaller: the sidebar and a screen still fit.
pub const MIN: Size<Pixels> = size(px(760.0), px(520.0));

/// The size to open with: the saved one, at least [`MIN`], else [`DEFAULT`].
pub fn initial(saved: Option<WindowSize>) -> Size<Pixels> {
    match saved {
        Some(saved) => size(
            px(saved.width as f32).max(MIN.width),
            px(saved.height as f32).max(MIN.height),
        ),
        None => DEFAULT,
    }
}

/// The size to save: the windowed size, also while maximized or full screen.
pub fn restore_size(bounds: WindowBounds) -> WindowSize {
    let size = bounds.get_bounds().size;
    WindowSize {
        width: f32::from(size.width).round().max(0.0) as u32,
        height: f32::from(size.height).round().max(0.0) as u32,
    }
}

/// Window options for the main window, centered on the main display.
pub fn options(saved: Option<WindowSize>, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            initial(saved),
            cx,
        ))),
        window_min_size: Some(MIN),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, point};

    use super::*;

    #[test]
    fn no_saved_size_opens_at_the_default() {
        assert_eq!(initial(None), DEFAULT);
    }

    #[test]
    fn a_saved_size_is_kept_but_never_below_the_minimum() {
        let saved = WindowSize {
            width: 1300,
            height: 400,
        };
        assert_eq!(initial(Some(saved)), size(px(1300.0), MIN.height));
    }

    #[test]
    fn a_maximized_window_saves_its_windowed_size() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(900.4), px(640.6)));
        assert_eq!(
            restore_size(WindowBounds::Maximized(bounds)),
            WindowSize {
                width: 900,
                height: 641
            }
        );
    }
}
