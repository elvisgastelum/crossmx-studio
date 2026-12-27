//! Renders the main window offscreen with the real renderer (Metal on macOS,
//! wgpu on Linux) in light and dark, in English and Spanish.
//!
//! - On Linux each image is compared with `tests/reference/window-*.png` (at
//!   most 0.5 % of pixels may differ by more than 8 in a channel).
//! - Linux needs Mesa Vulkan drivers, so it runs only with
//!   `STUDIO_APP_IMAGE_TEST=1` (set in `.github/workflows/ui-tests.yml`).
//! - On macOS it only checks that every image renders and differs by language.
//! - `STUDIO_APP_IMAGE_OUT=<dir>` keeps the images (the CI artifact).

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var("STUDIO_APP_IMAGE_TEST").as_deref() != Ok("1") {
        println!("window_images: skipped; set STUDIO_APP_IMAGE_TEST=1 (needs Mesa Vulkan)");
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    shots::run();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    println!("window_images: skipped; gpui 0.3 has no headless renderer on this platform");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod shots {
    use std::path::PathBuf;
    use std::sync::Arc;

    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, HeadlessAppContext, WindowBounds, WindowOptions,
        assets::Assets, test::TestWindowExt as _,
    };
    use studio_app::i18n::Language;
    use studio_app::shell::{self, Shell, ShellOptions, window_size};
    use studio_design::fonts;
    use studio_store::{AppSettings, Theme};

    /// The output of a task the executor already finished.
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

    fn out_dir() -> Option<PathBuf> {
        let dir = PathBuf::from(std::env::var_os("STUDIO_APP_IMAGE_OUT")?);
        std::fs::create_dir_all(&dir).expect("create the image output folder");
        Some(dir)
    }

    fn open(cx: &mut HeadlessAppContext, theme: Theme, language: Language) -> AnyWindowHandle {
        let opening = cx.update(|cx| {
            cx.set_reduce_motion(true);
            let options = ShellOptions {
                settings: AppSettings {
                    theme,
                    language: Some(language.code().into()),
                    ..AppSettings::default()
                },
                show_unfinished: true,
                store: None,
            };
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: window_size::MIN,
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| cx.new(|cx| Shell::new(options, window, cx)),
            )
        });
        cx.run_until_parked();
        let (handle, _) = ready(opening).expect("window opens");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.simulate_next_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
        handle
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

    /// Compares `img` with `tests/reference/<file>`: at most 0.5 % of the
    /// pixels may differ by more than 8 in a channel. On failure it saves a
    /// diff image to the output folder.
    #[cfg(target_os = "linux")]
    fn compare_reference(file: &str, img: &image::RgbaImage) -> Result<String, String> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/reference")
            .join(file);
        let reference = image::open(&path).map_err(|_| {
            format!(
                "missing reference {}: take the ui-images artifact of the CI run and commit its {file} to crates/studio-app/tests/reference/",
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
                diff.save(dir.join(file.replace(".png", "-diff.png")))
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
            shell::init(cx);
        });
        // Render and save every image before failing, so the CI artifact
        // always holds all of them.
        let mut failures: Vec<String> = Vec::new();
        for (theme, theme_name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            let mut by_language = Vec::new();
            for language in Language::ALL {
                let file = format!("window-{theme_name}-{}.png", language.code());
                let handle = open(&mut cx, theme, language);
                let img = capture(&mut cx, handle);
                if let Some(dir) = out_dir() {
                    img.save(dir.join(&file)).expect("save the window image");
                }
                #[cfg(target_os = "linux")]
                match compare_reference(&file, &img) {
                    Ok(note) => println!("{file}: {note}"),
                    Err(error) => failures.push(error),
                }
                by_language.push(img);
                cx.update_window(handle, |_, window, _| window.remove_window())
                    .unwrap();
                cx.run_until_parked();
            }
            if by_language[0] == by_language[1] {
                failures.push(format!("{theme_name}: English and Spanish render the same"));
            }
        }
        Language::English.apply();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        println!("window_images: ok");
    }
}
