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

/// The size to save, only while the window is windowed: X11 reports the
/// maximized size, not the size to restore.
pub fn windowed_size(bounds: WindowBounds) -> Option<WindowSize> {
    match bounds {
        WindowBounds::Windowed(bounds) => Some(to_saved(bounds.size)),
        WindowBounds::Maximized(_) | WindowBounds::Fullscreen(_) => None,
    }
}

/// [`initial`] as a size to save.
pub fn initial_size(saved: Option<WindowSize>) -> WindowSize {
    to_saved(initial(saved))
}

fn to_saved(size: Size<Pixels>) -> WindowSize {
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
    fn only_a_windowed_size_is_kept() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(900.4), px(640.6)));
        assert_eq!(
            windowed_size(WindowBounds::Windowed(bounds)),
            Some(WindowSize {
                width: 900,
                height: 641
            })
        );
        assert_eq!(windowed_size(WindowBounds::Maximized(bounds)), None);
        assert_eq!(windowed_size(WindowBounds::Fullscreen(bounds)), None);
    }
}
