//! Renders the control gallery offscreen with the real renderer (Metal on
//! macOS, wgpu on Linux) in light and dark, and checks the pixels.
//!
//! - The focus ring of the Focus-state button, of a button the keyboard
//!   focused and of the list row the keyboard reached must be a 3 px band of
//!   the ring colour at half strength just outside the control, with 3:1
//!   contrast against the background (macOS and Linux).
//! - On Linux the image is compared with `tests/reference/gallery-*.png` (at
//!   most 0.5 % of pixels may differ by more than 8 in a channel).
//! - Linux needs Mesa Vulkan drivers, so it runs only with
//!   `STUDIO_DESIGN_IMAGE_TEST=1` (set in `.github/workflows/ui-tests.yml`).
//! - `STUDIO_DESIGN_IMAGE_OUT=<dir>` keeps the images (the CI artifact).

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod common;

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
    use std::sync::Arc;

    use super::common::{name, out_dir, ready};
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, HeadlessAppContext, WindowBounds, WindowOptions,
        assets::Assets,
        test::{TestQueryExt as _, TestWindowExt as _},
    };
    use studio_design::{
        Appearance, Rgb, UiFont,
        color::contrast_ratio,
        controls::State,
        fonts,
        gallery::{self, Gallery, Kind},
        kit,
    };

    /// Colour distance allowed from the expected ring blend, per channel.
    const RING_TOLERANCE: u8 = 12;
    /// Least contrast of the ring against the cell background (WCAG 1.4.11).
    const RING_CONTRAST: f64 = 3.0;
    /// Most Tab presses to reach a control.
    const MAX_TABS: usize = 120;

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
    /// over the background, with 3:1 contrast against the background.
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
            if (0..3).any(|c| p[c].abs_diff(expected[c]) > RING_TOLERANCE) {
                return Err(format!(
                    "{} {what}: {side} band is {:?}, expected about {expected:?}",
                    name(appearance),
                    &p.0[..3]
                ));
            }
            let sampled = Rgb(u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]));
            let ratio = contrast_ratio(sampled, bg);
            if ratio < RING_CONTRAST {
                return Err(format!(
                    "{} {what}: {side} band {:?} has {ratio:.2}:1 against the background, needs {RING_CONTRAST}:1",
                    name(appearance),
                    &p.0[..3]
                ));
            }
        }
        Ok(())
    }

    /// The name and bounds of the focused elements.
    fn focused(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
    ) -> Vec<(String, Bounds<gpui_kit::Pixels>)> {
        cx.update_window(handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| e.try_focused() == Ok(Some(true)))
                .map(|e| (e.label().unwrap_or("(no name)").to_owned(), e.bounds()))
                .collect::<Vec<_>>()
        })
        .unwrap()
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
            let first = focused(&mut cx, handle);
            let keyboard = capture(&mut cx, handle);
            match first.as_slice() {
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

            // Tab on to the list row: its ring is the crate's own, not the kit's.
            let row = gallery::cell_label(Kind::ListRow, State::Default);
            let mut reached = None;
            for _ in 0..MAX_TABS {
                cx.update_window(handle, |_, window, cx| window.press("tab", cx))
                    .unwrap();
                render(&mut cx, handle);
                if let [(label, bounds)] = focused(&mut cx, handle).as_slice()
                    && *label == row
                {
                    reached = Some(*bounds);
                    break;
                }
            }
            match reached {
                Some(bounds) => {
                    let shot = capture(&mut cx, handle);
                    if let Err(e) = check_ring(
                        &format!("keyboard focus on {row}"),
                        appearance,
                        &shot,
                        bounds,
                    ) {
                        failures.push(e);
                    }
                }
                None => failures.push(format!(
                    "{}: Tab did not reach {row} in {MAX_TABS} presses",
                    name(appearance)
                )),
            }

            #[cfg(target_os = "linux")]
            let detail = super::common::compare_reference("gallery", appearance, &img)
                .unwrap_or_else(|e| {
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
