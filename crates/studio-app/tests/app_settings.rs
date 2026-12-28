//! The app settings screen, in English only: `app_settings_restart` changes
//! the language in its own process. No test reaches the internet: the update
//! check asks only addresses on this computer.

mod support;

use std::time::{Duration, Instant};

use gpui_kit::{
    AppContext as _, ScrollDelta, TestAppContext, component::WindowExt as _, point, px,
    test::TestWindowExt as _,
};
use studio_app::i18n;
use studio_app::runtime::Runtime;
use studio_app::screens::{Route, app_settings};
use studio_app::services::logs;

use support::{click, english, label, open};

#[test]
fn the_screen_is_ready_for_users() {
    assert!(Route::AppSettings.ready());
}

#[gpui_kit::test]
fn copy_log_puts_the_cleaned_log_on_the_clipboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let log = logs::LogFile::open(dir.path()).unwrap();
    log.write_line("connected to 192.168.4.1").unwrap();
    drop(log);
    cx.update(|cx| {
        cx.set_global(app_settings::Sources {
            log_dir: Some(dir.path().to_owned()),
            release_url: "http://127.0.0.1:9/".into(),
        })
    });
    let (handle, _) = open(cx, english(), None);
    click(cx, handle, "app-settings-copy-log");
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("text on the clipboard");
    assert!(copied.contains("connected to"), "{copied}");
    assert!(!copied.contains("192.168.4.1"), "the address is removed");
    assert_eq!(
        label(cx, handle, app_settings::LOG_STATUS_ID).as_deref(),
        Some(i18n::text("app_settings.privacy.log_copied").as_ref())
    );
}

#[gpui_kit::test]
fn the_screen_says_it_sends_no_usage_data(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, english(), None);
    assert_eq!(
        label(cx, handle, app_settings::NO_USAGE_DATA_ID).as_deref(),
        Some(i18n::text("app_settings.privacy.no_usage_data").as_ref())
    );
    assert!(i18n::text("app_settings.privacy.no_usage_data").contains("no usage data"));
}

#[gpui_kit::test]
fn no_internet_is_a_message_not_an_error_dialog(cx: &mut TestAppContext) {
    // A port that was free a moment ago: the connection is refused at once.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let runtime = Runtime::new().unwrap();
    // The check runs on a real tokio thread, not on the test scheduler.
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.set_global(runtime.handle());
        cx.set_global(app_settings::Sources {
            log_dir: None,
            release_url: format!("http://127.0.0.1:{port}/latest"),
        });
    });
    let (handle, _) = open(cx, english(), None);
    click(cx, handle, "app-settings-check-updates");
    let offline = i18n::text("app_settings.updates.offline").to_string();
    let deadline = Instant::now() + Duration::from_secs(10);
    while label(cx, handle, app_settings::UPDATE_STATUS_ID).as_deref() != Some(&offline) {
        assert!(
            Instant::now() < deadline,
            "the check never finished: {:?}",
            label(cx, handle, app_settings::UPDATE_STATUS_ID)
        );
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
        assert!(window.try_find("app-settings-open-release").is_none());
    })
    .unwrap();
    // Shut the runtime down outside the executor.
    cx.update(|cx| cx.remove_global::<studio_app::runtime::Handle>());
    drop(runtime);
}

/// Answers one request on 127.0.0.1 with a release newer than any app version.
fn serve_newer_release() -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    let body = format!(r#"{{"tag_name":"v999.0.0","html_url":"{NEWER_PAGE}"}}"#);
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut chunk = [0; 1024];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let read = stream.read(&mut chunk).unwrap();
            assert!(read > 0, "the request ended early");
            request.extend_from_slice(&chunk[..read]);
        }
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    (url, server)
}

const NEWER_PAGE: &str = "https://github.com/elvisgastelum/crossmx-studio/releases/tag/v999.0.0";

#[gpui_kit::test]
fn a_newer_release_shows_a_link_to_its_page(cx: &mut TestAppContext) {
    let (url, server) = serve_newer_release();
    let runtime = Runtime::new().unwrap();
    cx.executor().allow_parking();
    cx.update(|cx| {
        cx.set_global(runtime.handle());
        cx.set_global(app_settings::Sources {
            log_dir: None,
            release_url: url,
        });
    });
    let (handle, _) = open(cx, english(), None);
    click(cx, handle, "app-settings-check-updates");
    let newer = newer_status();
    let deadline = Instant::now() + Duration::from_secs(10);
    while label(cx, handle, app_settings::UPDATE_STATUS_ID).as_deref() != Some(&newer) {
        assert!(
            Instant::now() < deadline,
            "the check never finished: {:?}",
            label(cx, handle, app_settings::UPDATE_STATUS_ID)
        );
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
    }
    server.join().unwrap();
    click(cx, handle, "app-settings-open-release");
    assert_eq!(cx.opened_url().as_deref(), Some(NEWER_PAGE));
    cx.update(|cx| cx.remove_global::<studio_app::runtime::Handle>());
    drop(runtime);
}

/// The English status for version 999.0.0, from the translation file.
fn newer_status() -> String {
    i18n::text("app_settings.updates.newer").replace("%{version}", "999.0.0")
}

#[gpui_kit::test]
fn about_lists_the_version_and_every_licence(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, english(), None);
    assert_eq!(
        label(cx, handle, app_settings::VERSION_ID),
        Some(format!("Version {}", env!("CARGO_PKG_VERSION")))
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.find("app-settings-about");
        // The app and both font licences.
        for index in 0..3 {
            window.find(format!("app-settings-licence-{index}"));
        }
        assert!(window.try_find("app-settings-licence-3").is_none());
    })
    .unwrap();
    // The About part is at the bottom of the screen.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "app-settings",
            ScrollDelta::Pixels(point(px(0.0), px(-5000.0))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    click(cx, handle, "app-settings-licence-2");
    assert_eq!(
        label(cx, handle, "app-settings-licence-2-text").as_deref(),
        Some("SIL Open Font License 1.1")
    );
    click(cx, handle, "app-settings-licence-2");
    assert_eq!(label(cx, handle, "app-settings-licence-2-text"), None);
}

#[gpui_kit::test]
fn about_lists_the_third_party_libraries_on_request(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, english(), None);
    let show = label(cx, handle, app_settings::LIBRARIES_ID).expect("the libraries button");
    assert!(
        show.starts_with("Show the ") && show.ends_with(" third-party Rust libraries"),
        "{show}"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "app-settings",
            ScrollDelta::Pixels(point(px(0.0), px(-5000.0))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    click(cx, handle, app_settings::LIBRARIES_ID);
    assert_eq!(
        label(cx, handle, app_settings::LIBRARIES_ID),
        Some(show.replacen("Show", "Hide", 1))
    );
    // The first library follows the app and font licences, below the button.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "app-settings",
            ScrollDelta::Pixels(point(px(0.0), px(-200.0))),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    let name = label(cx, handle, "app-settings-licence-3-name").expect("a library row");
    let (_, licence) = name.split_once(": ").expect("library: licence");
    click(cx, handle, "app-settings-licence-3");
    assert_eq!(
        label(cx, handle, "app-settings-licence-3-text").as_deref(),
        Some(licence)
    );
    // Hiding the list closes its open licence.
    click(cx, handle, app_settings::LIBRARIES_ID);
    assert_eq!(label(cx, handle, "app-settings-licence-3-name"), None);
    assert_eq!(label(cx, handle, "app-settings-licence-3-text"), None);
}
