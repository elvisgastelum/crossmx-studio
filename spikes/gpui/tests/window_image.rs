//! Renders the spike window offscreen with the real gpui renderer (Metal on
//! macOS, wgpu on Linux) and checks the pixels. No fake renderer: a missing
//! GPU or Vulkan driver fails the test. Linux CI uses Mesa lavapipe.
//!
//! `cargo test --test window_image` runs it. Set `SPIKE_IMAGE=<path>.png`
//! to keep the image.

fn main() {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    image::run();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    println!("window_image: skipped; gpui 0.3 has no headless renderer on this platform");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod image {
    use std::sync::Arc;

    use gpui_kit::{
        HeadlessAppContext, ScrollStrategy, WindowBounds, WindowOptions,
        assets::Assets,
        test::{TestQueryExt as _, TestWindowExt as _},
    };
    use gpui_spike::{BUTTON_LABEL, row_label, window_size};

    fn ready<T: 'static>(task: gpui_kit::Task<T>) -> T {
        use std::future::Future as _;
        let mut task = std::pin::pin!(task);
        match task
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(output) => output,
            std::task::Poll::Pending => panic!("the task has not finished"),
        }
    }

    pub fn run() {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(|cx| {
            gpui_spike::open(
                None,
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: Default::default(),
                        size: window_size(),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
            )
        });
        cx.run_until_parked();
        let (handle, spike) = ready(opening).expect("window opens");

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.find_by_label(BUTTON_LABEL);
        })
        .unwrap();
        let top = cx
            .capture_screenshot(handle)
            .expect("offscreen rendering must be available");
        let size = window_size();
        assert!(
            top.width() >= f32::from(size.width) as u32,
            "image is window-sized"
        );
        assert!(
            top.height() >= f32::from(size.height) as u32,
            "image is window-sized"
        );

        // A blank or single-colour image means nothing was drawn.
        let first = *top.get_pixel(0, 0);
        let differing = top.pixels().filter(|pixel| **pixel != first).count();
        let total = (top.width() * top.height()) as usize;
        assert!(
            differing * 100 > total,
            "only {differing} of {total} pixels differ from the background"
        );

        // Two renders of the same state match; a scrolled list does not.
        let again = cx.capture_screenshot(handle).unwrap();
        assert!(top == again, "the same frame must render the same pixels");
        cx.update_window(handle, |_, window, cx| {
            spike.update(cx, |spike, _| spike.scroll_to(2500, ScrollStrategy::Top));
            window.render_frame(cx);
            window.render_frame(cx);
            window.find_by_label(&row_label(2500));
        })
        .unwrap();
        let scrolled = cx.capture_screenshot(handle).unwrap();
        assert!(top != scrolled, "scrolling must change the pixels");

        if let Ok(path) = std::env::var("SPIKE_IMAGE") {
            top.save(&path).expect("save the window image");
            println!("window_image: saved {path}");
        }
        println!(
            "window_image: PASS ({}x{}, {differing} of {total} pixels drawn over the background)",
            top.width(),
            top.height()
        );
    }
}
