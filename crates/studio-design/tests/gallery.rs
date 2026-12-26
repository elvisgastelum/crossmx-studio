//! Renders the control gallery offscreen with the real renderer (Metal on
//! macOS, wgpu on Linux) in light and dark, and checks the pixels.
//!
//! - The focus ring of the Focus-state button, and of a button the keyboard
//!   focused, must be a 3 px band of the ring colour at half strength just
//!   outside the control (macOS and Linux).
//! - On Linux the image is compared with `tests/reference/gallery-*.png` (at
//!   most 0.5 % of pixels may differ by more than 8 in a channel).
//! - Linux needs Mesa Vulkan drivers, so it runs only with
//!   `STUDIO_DESIGN_IMAGE_TEST=1` (set in `.github/workflows/ui-tests.yml`).
//! - `STUDIO_DESIGN_IMAGE_OUT=<dir>` keeps the images (the CI artifact).

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var("STUDIO_DESIGN_IMAGE_TEST").as_deref() != Ok("1") {
        println!("gallery: skipped; set STUDIO_DESIGN_IMAGE_TEST=1 (needs Mesa Vulkan)");
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    shots::run();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    println!("gallery: skipped; gpui 0.3 has no headless renderer on this platform");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod shots {
    use std::{path::PathBuf, sync::Arc};

    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, HeadlessAppContext, WindowBounds, WindowOptions,
        assets::Assets,
        test::{TestQueryExt as _, TestWindowExt as _},
    };
    use studio_design::{
        Appearance, UiFont,
        controls::State,
        fonts,
        gallery::{self, Gallery, Kind},
        kit,
    };

    /// Colour distance allowed from the expected ring blend, per channel.
    const RING_TOLERANCE: u8 = 12;
    /// How far the ring must be from the cell background, per channel (at
    /// least one channel).
    const RING_CONTRAST: u8 = 20;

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

    fn name(appearance: Appearance) -> &'static str {
        match appearance {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    fn out_dir() -> Option<PathBuf> {
        let dir = PathBuf::from(std::env::var_os("STUDIO_DESIGN_IMAGE_OUT")?);
        std::fs::create_dir_all(&dir).expect("create the image output folder");
        Some(dir)
    }

    fn open(cx: &mut HeadlessAppContext, appearance: Appearance) -> AnyWindowHandle {
        let opening = cx.update(|cx| {
            kit::apply(cx, appearance, UiFont::UbuntuSans);
            // Static end states, so the pixels do not depend on timing.
            cx.set_reduce_motion(true);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: gallery::window_size(),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Gallery::new(window, cx)),
            )
        });
        cx.run_until_parked();
        let (handle, _) = ready(opening).expect("window opens");
        // The second frame places the tab indicators.
        render(cx, handle);
        render(cx, handle);
        handle
    }

    fn render(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
    }

    fn capture(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> image::RgbaImage {
        let shot = cx
            .capture_screenshot(handle)
            .expect("offscreen rendering must be available");
        let again = cx.capture_screenshot(handle).unwrap();
        assert!(shot == again, "the same frame must render the same pixels");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.into_raw())
            .expect("image buffer")
    }

    /// Checks the 3 px ring band around `bounds` (logical pixels): the middle
    /// of each side, 1.5 px outside, must be the ring colour at half strength
    /// over the background, and clearly unlike the background.
    fn check_ring(
        what: &str,
        appearance: Appearance,
        img: &image::RgbaImage,
        bounds: Bounds<gpui_kit::Pixels>,
    ) -> Result<(), String> {
        let palette = appearance.palette();
        let scale = img.width() as f32 / f32::from(gallery::window_size().width);
        let (x0, y0, x1, y1) = (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.right()),
            f32::from(bounds.bottom()),
        );
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let band = 1.5;
        let sides = [
            ("left", x0 - band, cy),
            ("right", x1 + band, cy),
            ("top", cx, y0 - band),
            ("bottom", cx, y1 + band),
        ];
        for (side, x, y) in sides {
            let p = img.get_pixel((x * scale) as u32, (y * scale) as u32);
            let want = |ring: u8, bg: u8| ((u16::from(ring) + u16::from(bg)) / 2) as u8;
            let (ring, bg) = (palette.focus_ring, palette.background);
            let expected = [
                want(ring.r(), bg.r()),
                want(ring.g(), bg.g()),
                want(ring.b(), bg.b()),
            ];
            let background = [bg.r(), bg.g(), bg.b()];
            if (0..3).any(|c| p[c].abs_diff(expected[c]) > RING_TOLERANCE) {
                return Err(format!(
                    "{} {what}: {side} band is {:?}, expected about {expected:?}",
                    name(appearance),
                    &p.0[..3]
                ));
            }
            if (0..3).all(|c| p[c].abs_diff(background[c]) < RING_CONTRAST) {
                return Err(format!(
                    "{} {what}: {side} band {:?} is not clearly unlike the background {background:?}",
                    name(appearance),
                    &p.0[..3]
                ));
            }
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn compare_reference(appearance: Appearance, img: &image::RgbaImage) -> Result<String, String> {
        let file = format!("gallery-{}.png", name(appearance));
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/reference")
            .join(&file);
        let reference = image::open(&path).map_err(|_| {
            format!(
                "missing reference {}: take the gallery artifact of the CI run and commit it to crates/studio-design/tests/reference/",
                path.display()
            )
        })?;
        let reference = reference.to_rgba8();
        if (reference.width(), reference.height()) != (img.width(), img.height()) {
            return Err(format!("{file}: size differs from the reference"));
        }
        let mut diff = image::RgbaImage::new(img.width(), img.height());
        let mut differing = 0usize;
        for (x, y, p) in img.enumerate_pixels() {
            let r = reference.get_pixel(x, y);
            let bad = (0..4).any(|c| p[c].abs_diff(r[c]) > 8);
            if bad {
                differing += 1;
                diff.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            } else {
                diff.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let total = (img.width() * img.height()) as usize;
        if differing * 1000 > total * 5 {
            if let Some(dir) = out_dir() {
                diff.save(dir.join(format!("gallery-{}-diff.png", name(appearance))))
                    .expect("save the diff image");
            }
            return Err(format!(
                "{file}: {differing} of {total} pixels differ from the reference (limit 0.5 %)"
            ));
        }
        Ok(format!(
            "{differing} of {total} pixels differ from the reference"
        ))
    }

    pub fn run() {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            fonts::register(cx).expect("fonts register");
        });
        // Render and save both appearances before failing, so the CI artifact
        // always holds both images.
        let mut failures = Vec::new();
        for appearance in [Appearance::Light, Appearance::Dark] {
            let handle = open(&mut cx, appearance);
            let img = capture(&mut cx, handle);
            if let Some(dir) = out_dir() {
                img.save(dir.join(format!("gallery-{}.png", name(appearance))))
                    .expect("save the gallery image");
            }

            // The Focus cell of the button draws the ring itself.
            let label = gallery::cell_label(Kind::Button, State::Focus);
            let bounds = cx
                .update_window(handle, |_, window, _| window.find_by_label(&label).bounds())
                .unwrap();
            if let Err(e) = check_ring(&label, appearance, &img, bounds) {
                failures.push(e);
            }

            // A real Tab key focuses the first control, and the kit draws its
            // own ring there.
            cx.update_window(handle, |_, window, cx| window.press("tab", cx))
                .unwrap();
            render(&mut cx, handle);
            let focused = cx
                .update_window(handle, |_, window, _| {
                    window
                        .elements()
                        .into_iter()
                        .filter(|e| e.try_focused() == Ok(Some(true)))
                        .map(|e| (e.label().unwrap_or("(no name)").to_owned(), e.bounds()))
                        .collect::<Vec<_>>()
                })
                .unwrap();
            let keyboard = capture(&mut cx, handle);
            match focused.as_slice() {
                [(label, bounds)] => {
                    if let Err(e) = check_ring(
                        &format!("keyboard focus on {label}"),
                        appearance,
                        &keyboard,
                        *bounds,
                    ) {
                        failures.push(e);
                    }
                }
                other => failures.push(format!(
                    "{}: expected one focused element after Tab, found {}",
                    name(appearance),
                    other.len()
                )),
            }

            #[cfg(target_os = "linux")]
            let detail = compare_reference(appearance, &img).unwrap_or_else(|e| {
                failures.push(e);
                String::from("reference check failed")
            });
            #[cfg(not(target_os = "linux"))]
            let detail = String::from("focus rings only; Metal output is not compared");
            println!(
                "gallery: done {} ({}x{}, {} cells, {detail})",
                name(appearance),
                img.width(),
                img.height(),
                Kind::ALL.len() * State::ALL.len()
            );
        }
        assert!(
            failures.is_empty(),
            "gallery failures:\n{}",
            failures.join("\n")
        );
    }
}
