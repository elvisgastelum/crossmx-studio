//! Keyboard focus at the smallest window size: Tab through the connect and
//! app settings screens, and every focused control is inside the screen's
//! visible area. The licence text scrolls with the keyboard to its end.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Pixels, TestAppContext, Window,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use studio_app::i18n::Language;
use studio_app::runtime::Runtime;
use studio_app::screens::Route;
use studio_app::services::connection;
use studio_app::shell::{self, Shell, ShellOptions, window_size};
use studio_fake_reader::{FakeReader, Profile};
use studio_protocol::client::ClientOptions;
use studio_protocol::discovery::{self, Probe};
use studio_store::{AppSettings, WindowSize};

/// The language is global to the test process.
static LANGUAGE: Mutex<()> = Mutex::new(());

/// Most Tab presses to walk a whole screen.
const MAX_TABS: usize = 80;

fn smallest() -> WindowSize {
    WindowSize {
        width: f32::from(window_size::MIN.width) as u32,
        height: f32::from(window_size::MIN.height) as u32,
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

fn client() -> ClientOptions {
    ClientOptions {
        connect_timeout: Duration::from_millis(500),
        timeout: Duration::from_millis(800),
    }
}

/// The app runtime, the fake reader's runtime and the language lock.
struct Net {
    fakes: tokio::runtime::Runtime,
    _app: Runtime,
    _language: MutexGuard<'static, ()>,
}

impl Net {
    fn new(cx: &mut TestAppContext) -> Self {
        let language = LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner);
        Language::English.apply();
        let app = Runtime::new().expect("runtime");
        let handle = app.handle();
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            shell::init(cx);
            cx.set_reduce_motion(true);
            cx.set_global(handle);
        });
        Self {
            fakes: tokio::runtime::Runtime::new().expect("runtime"),
            _app: app,
            _language: language,
        }
    }

    /// Searches only `fake`, never the real network.
    fn use_fake(&self, cx: &mut TestAppContext, fake: Option<&FakeReader>) {
        let options = connection::Options {
            search: discovery::Options {
                wait: Duration::from_millis(300),
                interfaces: false,
                hotspot: false,
                mdns: false,
                probes: fake
                    .map(|fake| Probe {
                        discovery: fake.discovery_addr(),
                        http_port: fake.http_addr().port(),
                    })
                    .into_iter()
                    .collect(),
                client: client(),
            },
            client: client(),
            local_network_blocked: || false,
            poll_every: Duration::from_secs(5),
        };
        cx.update(|cx| cx.set_global(options));
    }
}

/// Opens the shell at the smallest window size on `route`.
fn open(cx: &mut TestAppContext, route: Route) -> AnyWindowHandle {
    let opening = cx.update(|cx| {
        let options = ShellOptions {
            settings: AppSettings {
                language: Some(Language::English.code().into()),
                ..AppSettings::default()
            },
            show_unfinished: false,
            store: None,
        };
        gpui_kit::open_window(
            window_size::options(Some(smallest()), cx),
            cx,
            move |window, cx| cx.new(|cx| Shell::new(options, window, cx)),
        )
    });
    cx.run_until_parked();
    let (handle, _) = ready(opening).expect("window opens");
    cx.update_window(handle, |_, window, cx| shell::navigate(route, window, cx))
        .unwrap();
    cx.run_until_parked();
    handle
}

fn frame<T>(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    read: impl FnOnce(&mut Window, &mut gpui_kit::App) -> T,
) -> T {
    cx.update_window(handle, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        read(window, cx)
    })
    .unwrap()
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    frame(cx, handle, |window, cx| window.press(key, cx));
    cx.run_until_parked();
    frame(cx, handle, |_, _| ());
}

fn bounds(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> Bounds<Pixels> {
    frame(cx, handle, |window, _| window.find(id.to_owned()).bounds())
}

/// The path, name and bounds of the focused element. A composite control
/// such as a text field reports its innermost focused part.
fn focused_at(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
) -> Option<(String, String, Bounds<Pixels>)> {
    frame(cx, handle, |window, _| {
        let found = window
            .elements()
            .into_iter()
            .filter(|e| e.try_focused() == Ok(Some(true)))
            .map(|e| {
                (
                    format!("{:?}", e.path()),
                    e.label().unwrap_or("(no name)").to_owned(),
                    e.bounds(),
                )
            })
            .collect::<Vec<_>>();
        let deepest = found.iter().max_by_key(|(path, _, _)| path.len()).cloned();
        if let Some((path, _, _)) = &deepest {
            let nested = found
                .iter()
                .all(|(outer, _, _)| path.starts_with(outer.trim_end_matches(']')));
            assert!(nested, "focus is in two places: {found:?}");
        }
        deepest
    })
}

/// The name and bounds of the one focused element.
fn focused(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<(String, Bounds<Pixels>)> {
    focused_at(cx, handle).map(|(_, name, at)| (name, at))
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
        && inner.left() >= outer.left()
        && inner.right() <= outer.right()
}

/// Presses Tab until focus comes back to the first control, checking that
/// each focused control is inside the visible area of `screen`. Returns the
/// names visited.
fn walk(cx: &mut TestAppContext, handle: AnyWindowHandle, screen: &str) -> Vec<String> {
    let area = bounds(cx, handle, screen);
    assert!(
        area.bottom() <= f32::from(window_size::MIN.height).into(),
        "{screen} ends below the window: {area:?}"
    );
    let mut first = None;
    let mut visited: Vec<String> = Vec::new();
    let mut failures = Vec::new();
    for _ in 0..MAX_TABS {
        press(cx, handle, "tab");
        let Some((path, name, at)) = focused_at(cx, handle) else {
            failures.push(format!("Tab {}: nothing has focus", visited.len() + 1));
            continue;
        };
        if first.as_ref() == Some(&path) {
            break;
        }
        first.get_or_insert(path);
        // Controls outside the screen (navigation) are not scrolled by it.
        if at.left() >= area.left() && !inside(at, area) {
            failures.push(format!("{name} at {at:?} is outside {screen} at {area:?}"));
        }
        visited.push(name);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    visited
}

#[gpui_kit::test]
fn tab_keeps_focus_visible_on_connect(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net
        .fakes
        .block_on(
            FakeReader::builder()
                .profile(Profile::x4())
                .hostname("reader-1")
                .device_secret([1; 32])
                .start(),
        )
        .expect("the fake reader starts");
    net.use_fake(cx, Some(&fake));
    let handle = open(cx, Route::Connect);
    let card = (0..500).any(|_| {
        cx.run_until_parked();
        let shown = frame(cx, handle, |window, _| {
            window.try_find("connect-reader-0-manage").is_some()
        });
        if !shown {
            std::thread::sleep(Duration::from_millis(10));
        }
        shown
    });
    assert!(card, "the reader card never showed");
    let visited = walk(cx, handle, "connect-screen");
    let add = frame(cx, handle, |window, _| {
        window
            .find("connect-add")
            .label()
            .map(str::to_owned)
            .unwrap_or_default()
    });
    assert!(visited.contains(&add), "Tab never reached Add: {visited:?}");
}

#[gpui_kit::test]
fn tab_keeps_focus_visible_on_app_settings(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    net.use_fake(cx, None);
    let handle = open(cx, Route::AppSettings);
    let visited = walk(cx, handle, "app-settings");
    let last = frame(cx, handle, |window, _| {
        (0..)
            .map_while(|i| window.try_find(format!("app-settings-licence-{i}")))
            .last()
            .and_then(|e| e.label().map(str::to_owned))
            .expect("the licence buttons")
    });
    assert!(
        visited.contains(&last),
        "Tab never reached the last licence: {visited:?}"
    );
}

#[gpui_kit::test]
fn the_licence_text_scrolls_with_the_keyboard(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    net.use_fake(cx, None);
    let handle = open(cx, Route::AppSettings);
    let toggle = "app-settings-licence-0";
    let text = "app-settings-licence-0-text";
    let body = "app-settings-licence-0-body";
    // Tab to the first licence button and open it.
    let name = frame(cx, handle, |window, _| {
        window.find(toggle).label().map(str::to_owned)
    });
    for _ in 0..MAX_TABS {
        press(cx, handle, "tab");
        if focused(cx, handle).map(|(n, _)| n) == name {
            break;
        }
    }
    assert_eq!(
        focused(cx, handle).map(|(n, _)| n),
        name,
        "Tab reached {toggle}"
    );
    press(cx, handle, "enter");
    // The text is the next stop, and it shows.
    press(cx, handle, "tab");
    let screen = bounds(cx, handle, "app-settings");
    let (_, at) = focused(cx, handle).expect("something has focus");
    assert_eq!(
        at,
        bounds(cx, handle, text),
        "Tab moves to the licence text"
    );
    assert!(
        inside(at, screen),
        "the licence text is visible: {at:?} {screen:?}"
    );
    assert!(
        bounds(cx, handle, body).bottom() > at.bottom(),
        "the licence text is longer than its box"
    );
    // The keys scroll it to the end and back.
    press(cx, handle, "down");
    assert!(bounds(cx, handle, body).top() < at.top(), "Down scrolls");
    // The box has padding around the text.
    let padding = 16.0;
    press(cx, handle, "end");
    let end = bounds(cx, handle, body);
    let gap = f32::from(at.bottom()) - f32::from(end.bottom());
    assert!(
        (0.0..=padding).contains(&gap),
        "End shows the last line: {end:?} in {at:?}"
    );
    press(cx, handle, "home");
    let gap = f32::from(bounds(cx, handle, body).top()) - f32::from(at.top());
    assert!((0.0..=padding).contains(&gap), "Home shows the first line");
    for _ in 0..200 {
        press(cx, handle, "pagedown");
    }
    assert_eq!(
        bounds(cx, handle, body).bottom(),
        end.bottom(),
        "Page Down stops at the end"
    );
}
