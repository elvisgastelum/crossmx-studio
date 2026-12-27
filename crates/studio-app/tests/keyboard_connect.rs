//! Connects to a fake reader with the keyboard only, in light and dark, with
//! the real renderer (Metal on macOS, wgpu on Linux).
//!
//! - The window opens as the app does; no pointer input and no programmatic
//!   navigation follow. Tab walks from the launch focus to the Manage button
//!   of the reader card, and Enter connects. Then Tab walks the rest of the
//!   screen back to the Manage button.
//! - At every step one control holds focus, it has a name, and its
//!   focus ring shows: just outside each side of the control the pixels are
//!   the ring colour at half strength over the same frame without focus, with
//!   3:1 contrast against it (WCAG 1.4.11).
//! - The window has the smallest supported size, so the screen scrolls to
//!   keep the focused control in view.
//! - Linux needs Mesa Vulkan drivers, so it runs only with
//!   `STUDIO_APP_IMAGE_TEST=1` (set in `.github/workflows/ui-tests.yml`).
//! - `STUDIO_APP_IMAGE_OUT=<dir>` keeps the image of the last step (the CI
//!   artifact).

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var("STUDIO_APP_IMAGE_TEST").as_deref() != Ok("1") {
        println!("keyboard_connect: skipped; set STUDIO_APP_IMAGE_TEST=1 (needs Mesa Vulkan)");
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    walk::run();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    println!("keyboard_connect: skipped; gpui 0.3 has no headless renderer on this platform");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod walk {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;

    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, HeadlessAppContext, Pixels, Window, WindowBounds,
        WindowOptions,
        assets::Assets,
        point, px, size,
        test::{TestQueryExt as _, TestWindowExt as _},
    };
    use studio_app::i18n::{self, Language};
    use studio_app::runtime::Runtime;
    use studio_app::services::connection;
    use studio_app::shell::{self, Shell, ShellOptions, window_size};
    use studio_design::{Appearance, Rgb, color::contrast_ratio, fonts};
    use studio_fake_reader::{FakeReader, Profile};
    use studio_protocol::client::ClientOptions;
    use studio_protocol::discovery::{self, Probe};
    use studio_store::{AppSettings, Theme};

    /// The smallest window, `window_size::MIN`.
    const WIDTH: f32 = 760.0;
    const HEIGHT: f32 = 520.0;
    const MANAGE: &str = "connect-reader-0-manage";
    /// Most Tab presses to reach the Manage button.
    const MAX_TABS: usize = 60;
    /// Colour distance allowed from the expected ring blend, per channel.
    const RING_TOLERANCE: u8 = 12;
    /// Least contrast of the ring against what is under it.
    const RING_CONTRAST: f64 = 3.0;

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

    fn client() -> ClientOptions {
        ClientOptions {
            connect_timeout: Duration::from_millis(500),
            timeout: Duration::from_millis(800),
        }
    }

    /// Searches only `fake`, never the real network.
    fn use_fake(cx: &mut HeadlessAppContext, fake: &FakeReader) {
        let options = connection::Options {
            search: discovery::Options {
                wait: Duration::from_millis(300),
                interfaces: false,
                hotspot: false,
                mdns: false,
                probes: vec![Probe {
                    discovery: fake.discovery_addr(),
                    http_port: fake.http_addr().port(),
                }],
                client: client(),
            },
            client: client(),
            local_network_blocked: || false,
            poll_every: Duration::from_secs(5),
        };
        cx.update(|cx| cx.set_global(options));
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
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.into_raw())
            .expect("image buffer")
    }

    /// The window as it is, without the focus: the pixels the ring covers.
    fn unfocused(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> image::RgbaImage {
        let focus = cx
            .update_window(handle, |_, window, cx| {
                let focus = window.focused(cx);
                window.blur(cx);
                focus
            })
            .unwrap();
        render(cx, handle);
        let shot = capture(cx, handle);
        if let Some(focus) = focus {
            cx.update_window(handle, |_, window, cx| window.focus(&focus, cx))
                .unwrap();
        }
        render(cx, handle);
        shot
    }

    fn press(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, key: &str) {
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        cx.run_until_parked();
        render(cx, handle);
    }

    fn label(window: &Window, id: &str) -> Option<String> {
        window
            .try_find(id.to_owned())
            .and_then(|element| element.label().map(str::to_owned))
    }

    /// Waits for background work until `done` holds.
    fn wait(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
        what: &str,
        done: impl Fn(&Window) -> bool,
    ) {
        for _ in 0..500 {
            cx.run_until_parked();
            render(cx, handle);
            if cx
                .update_window(handle, |_, window, _| done(window))
                .unwrap()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the window never showed {what}");
    }

    /// The name and bounds of the focused elements.
    fn focused(
        cx: &mut HeadlessAppContext,
        handle: AnyWindowHandle,
    ) -> Vec<(String, Bounds<Pixels>)> {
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

    fn rgb(p: &image::Rgba<u8>) -> Rgb {
        Rgb(u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
    }

    /// Checks the ring band 1.5 px outside the middle of each side of
    /// `bounds`: in `img` it must be the ring colour at half strength over the
    /// same pixel in `before`, with 3:1 contrast against it. The control must
    /// be on screen. A control scrolled to the window edge loses the ring band
    /// on that side only (gpui-kit reveals the control, not its ring).
    fn check_ring(
        what: &str,
        ring: Rgb,
        before: &image::RgbaImage,
        img: &image::RgbaImage,
        bounds: Bounds<Pixels>,
    ) -> Result<(), String> {
        let scale = img.width() as f32 / WIDTH;
        let (x0, y0, x1, y1) = (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.right()),
            f32::from(bounds.bottom()),
        );
        let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let band = 1.5;
        let sides = [
            ("left", x0 - band, my),
            ("right", x1 + band, my),
            ("top", mx, y0 - band),
            ("bottom", mx, y1 + band),
        ];
        if x0 < 0.0 || y0 < 0.0 || x1 > WIDTH || y1 > HEIGHT {
            return Err(format!("{what}: the control is off screen at {bounds:?}"));
        }
        for (side, x, y) in sides {
            let (px, py) = ((x * scale) as u32, (y * scale) as u32);
            if x < 0.0 || y < 0.0 || px >= img.width() || py >= img.height() {
                continue;
            }
            let (p, under) = (img.get_pixel(px, py), before.get_pixel(px, py));
            let want = |ring: u8, bg: u8| ((u16::from(ring) + u16::from(bg)) / 2) as u8;
            let expected = [
                want(ring.r(), under[0]),
                want(ring.g(), under[1]),
                want(ring.b(), under[2]),
            ];
            if (0..3).any(|c| p[c].abs_diff(expected[c]) > RING_TOLERANCE) {
                return Err(format!(
                    "{what}: {side} band is {:?}, expected about {expected:?}",
                    &p.0[..3]
                ));
            }
            let ratio = contrast_ratio(rgb(p), rgb(under));
            if ratio < RING_CONTRAST {
                return Err(format!(
                    "{what}: {side} band {:?} has {ratio:.2}:1 against {:?}, needs {RING_CONTRAST}:1",
                    &p.0[..3],
                    &under.0[..3]
                ));
            }
        }
        Ok(())
    }

    fn open(cx: &mut HeadlessAppContext, theme: Theme) -> AnyWindowHandle {
        let opening = cx.update(|cx| {
            cx.set_reduce_motion(true);
            let options = ShellOptions {
                settings: AppSettings {
                    theme,
                    language: Some(Language::English.code().into()),
                    ..AppSettings::default()
                },
                show_unfinished: false,
                store: None,
            };
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.0), px(0.0)),
                        size(px(WIDTH), px(HEIGHT)),
                    ))),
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
        render(cx, handle);
        handle
    }

    /// Launch to a connected reader in `theme`. Returns the names of the
    /// controls Tab visited, or the failures.
    fn connect(
        theme: Theme,
        appearance: Appearance,
        name: &str,
    ) -> Result<Vec<String>, Vec<String>> {
        let app = Runtime::new().expect("runtime");
        let fakes = tokio::runtime::Runtime::new().expect("runtime");
        let fake = fakes
            .block_on(
                FakeReader::builder()
                    .profile(Profile::x4())
                    .hostname("reader-1")
                    .device_secret([1; 32])
                    .start(),
            )
            .expect("the fake reader starts");
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.allow_parking();
        let runtime = app.handle();
        cx.update(|cx| {
            gpui_kit::init(cx);
            fonts::register(cx).expect("fonts register");
            shell::init(cx);
            cx.set_global(runtime);
        });
        use_fake(&mut cx, &fake);

        let handle = open(&mut cx, theme);
        wait(&mut cx, handle, "the reader card", |window| {
            window.try_find(MANAGE).is_some()
        });
        let ring = appearance.palette().focus_ring;
        let mut failures = Vec::new();
        let mut visited = Vec::new();

        let mut reached = false;
        for _ in 0..MAX_TABS {
            press(&mut cx, handle, "tab");
            let shot = capture(&mut cx, handle);
            let before = unfocused(&mut cx, handle);
            match focused(&mut cx, handle).as_slice() {
                [(label, bounds)] => {
                    let what = format!("{name}: keyboard focus on {label}");
                    if label == "(no name)" {
                        failures.push(format!("{what}: the control has no name"));
                    }
                    if let Err(e) = check_ring(&what, ring, &before, &shot, *bounds) {
                        failures.push(e);
                    }
                    visited.push(label.clone());
                }
                other => failures.push(format!(
                    "{name}: expected one focused control after Tab {}, found {}",
                    visited.len() + 1,
                    other.len()
                )),
            }
            let on_manage = cx
                .update_window(handle, |_, window, _| {
                    window.find(MANAGE).try_focused() == Ok(Some(true))
                })
                .unwrap();
            if on_manage {
                reached = true;
                break;
            }
        }
        if !reached {
            failures.push(format!(
                "{name}: Tab did not reach {MANAGE} in {MAX_TABS} presses; visited {visited:?}"
            ));
            return Err(failures);
        }

        press(&mut cx, handle, "enter");
        let connected = format!(
            "{}: {}",
            i18n::text("connect.card.connection"),
            i18n::text("connect.connection.connected")
        );
        wait(&mut cx, handle, "the connected reader", |window| {
            label(window, "connect-reader-0-connection").as_deref() == Some(connected.as_str())
        });
        // Focus stays on the Manage button and still shows.
        let shot = capture(&mut cx, handle);
        let before = unfocused(&mut cx, handle);
        let on_manage = cx
            .update_window(handle, |_, window, _| {
                window.find(MANAGE).try_focused() == Ok(Some(true))
            })
            .unwrap();
        if !on_manage {
            failures.push(format!("{name}: focus left {MANAGE} after connecting"));
        }
        match focused(&mut cx, handle).as_slice() {
            [(label, bounds)] => {
                let what = format!("{name}: focus after connecting, on {label}");
                if let Err(e) = check_ring(&what, ring, &before, &shot, *bounds) {
                    failures.push(e);
                }
            }
            other => failures.push(format!(
                "{name}: expected one focused control after connecting, found {}",
                other.len()
            )),
        }
        // The rest of the screen scrolls into view, ring included.
        let mut back = false;
        for _ in 0..MAX_TABS {
            press(&mut cx, handle, "tab");
            let on_manage = cx
                .update_window(handle, |_, window, _| {
                    window.find(MANAGE).try_focused() == Ok(Some(true))
                })
                .unwrap();
            if on_manage {
                back = true;
                break;
            }
            let shot = capture(&mut cx, handle);
            let before = unfocused(&mut cx, handle);
            // A text field also reports its inner editor; the outer element
            // comes first and draws the ring.
            let found = focused(&mut cx, handle);
            match found.first() {
                Some((_, bounds)) => {
                    let label = found
                        .iter()
                        .map(|(label, _)| label)
                        .find(|label| *label != "(no name)")
                        .cloned()
                        .unwrap_or_else(|| "(no name)".to_owned());
                    let what = format!("{name}: keyboard focus on {label}");
                    if label == "(no name)" {
                        failures.push(format!("{what}: the control has no name"));
                    }
                    if let Err(e) = check_ring(&what, ring, &before, &shot, *bounds) {
                        failures.push(e);
                    }
                    visited.push(label);
                }
                None => failures.push(format!(
                    "{name}: nothing has focus after Tab {}",
                    visited.len() + 1
                )),
            }
        }
        if !back {
            failures.push(format!("{name}: Tab did not come back to {MANAGE}"));
        }
        let add = cx
            .update_window(handle, |_, window, _| label(window, "connect-add"))
            .unwrap();
        if !visited.iter().any(|v| Some(v) == add.as_ref()) {
            failures.push(format!(
                "{name}: Tab never reached Add; visited {visited:?}"
            ));
        }
        if let Some(dir) = out_dir() {
            shot.save(dir.join(format!("keyboard-connect-{name}.png")))
                .expect("save the image");
        }
        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        if failures.is_empty() {
            Ok(visited)
        } else {
            Err(failures)
        }
    }

    pub fn run() {
        assert_eq!(size(px(WIDTH), px(HEIGHT)), window_size::MIN);
        Language::English.apply();
        let mut failures = Vec::new();
        for (theme, appearance, name) in [
            (Theme::Light, Appearance::Light, "light"),
            (Theme::Dark, Appearance::Dark, "dark"),
        ] {
            match connect(theme, appearance, name) {
                Ok(visited) => println!("keyboard_connect: {name}: Tab visited {visited:?}"),
                Err(mut errors) => failures.append(&mut errors),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        println!("keyboard_connect: ok");
    }
}
