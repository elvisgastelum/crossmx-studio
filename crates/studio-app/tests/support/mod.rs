//! Helpers of the app settings tests: open the shell on the screen, click,
//! and read accessible names.
#![allow(dead_code)]

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, TestAppContext, test::TestWindowExt as _,
};
use studio_app::i18n::Language;
use studio_app::screens::Route;
use studio_app::shell::{self, Shell, ShellOptions, window_size};
use studio_store::{AppSettings, Store, WindowSize};

pub fn ready<T: 'static>(task: gpui_kit::Task<T>) -> T {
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

/// Tall enough that every part of the screen is on screen and clickable.
pub const TALL: WindowSize = WindowSize {
    width: 1100,
    height: 3000,
};

/// Opens the shell on the app settings screen with `settings`, as the app
/// does at start.
pub fn open(
    cx: &mut TestAppContext,
    settings: AppSettings,
    store: Option<Store>,
) -> (AnyWindowHandle, Entity<Shell>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        shell::init(cx);
        cx.set_reduce_motion(true);
    });
    let opening = cx.update(|cx| {
        let options = ShellOptions {
            settings,
            show_unfinished: false,
            store,
        };
        gpui_kit::open_window(
            window_size::options(Some(TALL), cx),
            cx,
            move |window, cx| cx.new(|cx| Shell::new(options, window, cx)),
        )
    });
    cx.run_until_parked();
    let (handle, shell) = ready(opening).expect("window opens");
    cx.update_window(handle, |_, window, cx| {
        shell::navigate(Route::AppSettings, window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        cx.read(|cx| shell.read(cx).route()),
        Some(Route::AppSettings)
    );
    (handle, shell)
}

pub fn english() -> AppSettings {
    AppSettings {
        language: Some(Language::English.code().into()),
        ..AppSettings::default()
    }
}

pub fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id.to_owned(), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

pub fn label(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> Option<String> {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window
            .try_find(id.to_owned())
            .and_then(|found| found.label().map(str::to_owned))
    })
    .unwrap()
}
