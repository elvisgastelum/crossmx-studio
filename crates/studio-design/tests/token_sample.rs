//! Renders a token sample offscreen with the real renderer (Metal on macOS,
//! wgpu on Linux) in light and dark, and checks the pixels.
//!
//! - Every palette swatch must show its token colour (macOS and Linux).
//! - On Linux the image is compared with `tests/reference/token-sample-*.png`
//!   (at most 0.5 % of pixels may differ by more than 8 in a channel).
//! - Linux needs Mesa Vulkan drivers, so it runs only with
//!   `STUDIO_DESIGN_IMAGE_TEST=1` (set in `.github/workflows/ui-tests.yml`).
//! - `STUDIO_DESIGN_IMAGE_OUT=<dir>` keeps the images (the CI artifact).

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var("STUDIO_DESIGN_IMAGE_TEST").as_deref() != Ok("1") {
        println!("token_sample: skipped; set STUDIO_DESIGN_IMAGE_TEST=1 (needs Mesa Vulkan)");
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    sample::run();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    println!("token_sample: skipped; gpui 0.3 has no headless renderer on this platform");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod sample {
    use std::{path::PathBuf, sync::Arc};

    use gpui::FontWeight;
    use gpui_kit::{
        Context, HeadlessAppContext, IntoElement, Render, Window, WindowBounds, WindowOptions,
        assets::Assets, div, prelude::*, px, size, test::TestWindowExt as _,
    };
    use studio_design::{
        Appearance, UiFont, fonts, kit,
        tokens::typography::{self, TypeStyle},
    };

    const WINDOW: f32 = 480.0;
    const SWATCH: f32 = 32.0;
    const GAP: f32 = 8.0;
    const PAD: f32 = 16.0;
    const PER_ROW: usize = 10;
    const FAMILY: &str = "Ubuntu Sans";

    struct Sample(Appearance);

    impl Sample {
        fn text_row(&self, label: &'static str, style: TypeStyle) -> impl IntoElement {
            div()
                .font_family(FAMILY)
                .text_size(px(style.size))
                .line_height(px(style.line_height))
                .font_weight(FontWeight(style.weight.0))
                .text_color(self.0.palette().text.hsla())
                .child(label)
        }
    }

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let palette = self.0.palette();
            let entries = palette.entries();
            let rows = entries.chunks(PER_ROW).map(|row| {
                div().flex().flex_row().gap(px(GAP)).children(
                    row.iter()
                        .map(|(_, colour)| div().size(px(SWATCH)).flex_none().bg(colour.hsla())),
                )
            });
            div()
                .size_full()
                .p(px(PAD))
                .flex()
                .flex_col()
                .gap(px(GAP))
                .bg(palette.background.hsla())
                .children(rows)
                .child(self.text_row("Ubuntu Sans 400", typography::CAPTION))
                .child(self.text_row("Ubuntu Sans 400", typography::BODY))
                .child(self.text_row("Ubuntu Sans 500", typography::BODY_MEDIUM))
                .child(self.text_row("Ubuntu Sans 600", typography::TITLE))
                .child(self.text_row("Ubuntu Sans 800", typography::DISPLAY))
        }
    }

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

    fn capture(cx: &mut HeadlessAppContext, appearance: Appearance) -> image::RgbaImage {
        let opening = cx.update(|cx| {
            kit::apply(cx, appearance, UiFont::UbuntuSans);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: Default::default(),
                        size: size(px(WINDOW), px(WINDOW)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                move |_, cx| cx.new(|_| Sample(appearance)),
            )
        });
        cx.run_until_parked();
        let handle = ready(opening).expect("window opens");
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        let shot = cx
            .capture_screenshot(handle.into())
            .expect("offscreen rendering must be available");
        let again = cx.capture_screenshot(handle.into()).unwrap();
        assert!(
            shot == again,
            "{}: the same frame must render the same pixels",
            name(appearance)
        );
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.into_raw())
            .expect("image buffer")
    }

    fn check_swatches(appearance: Appearance, img: &image::RgbaImage) -> Result<(), String> {
        let size = WINDOW as u32;
        if img.width() < size || img.height() < size {
            return Err(format!("{}: image is not window-sized", name(appearance)));
        }
        let scale = img.width() as f32 / WINDOW;
        for (i, (field, colour)) in appearance.palette().entries().iter().enumerate() {
            let (col, row) = ((i % PER_ROW) as f32, (i / PER_ROW) as f32);
            let x = PAD + col * (SWATCH + GAP) + SWATCH / 2.0;
            let y = PAD + row * (SWATCH + GAP) + SWATCH / 2.0;
            let p = img.get_pixel((x * scale) as u32, (y * scale) as u32);
            let want = [colour.r(), colour.g(), colour.b()];
            if (0..3).any(|c| p[c].abs_diff(want[c]) > 2) {
                return Err(format!(
                    "{}: swatch {field} is {:?}, expected {want:?}",
                    name(appearance),
                    &p.0[..3]
                ));
            }
        }
        Ok(())
    }

    fn out_dir() -> Option<PathBuf> {
        let dir = PathBuf::from(std::env::var_os("STUDIO_DESIGN_IMAGE_OUT")?);
        std::fs::create_dir_all(&dir).expect("create the image output folder");
        Some(dir)
    }

    #[cfg(target_os = "linux")]
    fn compare_reference(appearance: Appearance, img: &image::RgbaImage) -> Result<String, String> {
        let file = format!("token-sample-{}.png", name(appearance));
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/reference")
            .join(&file);
        let reference = image::open(&path).map_err(|_| {
            format!(
                "missing reference {}: take the token-sample artifact of the CI run and commit it to crates/studio-design/tests/reference/",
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
                diff.save(dir.join(format!("token-sample-{}-diff.png", name(appearance))))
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
            let img = capture(&mut cx, appearance);
            if let Some(dir) = out_dir() {
                img.save(dir.join(format!("token-sample-{}.png", name(appearance))))
                    .expect("save the token sample");
            }
            if let Err(e) = check_swatches(appearance, &img) {
                failures.push(e);
            }
            #[cfg(target_os = "linux")]
            let detail = compare_reference(appearance, &img).unwrap_or_else(|e| {
                failures.push(e);
                String::from("reference check failed")
            });
            #[cfg(not(target_os = "linux"))]
            let detail = String::from("swatches only; Metal output is not compared");
            println!(
                "token_sample: done {} ({}x{}, {} swatches, {detail})",
                name(appearance),
                img.width(),
                img.height(),
                appearance.palette().entries().len()
            );
        }
        assert!(
            failures.is_empty(),
            "token_sample failures:\n{}",
            failures.join("\n")
        );
    }
}
