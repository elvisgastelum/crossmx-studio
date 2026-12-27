//! Live changes of the app settings. Its own test process, because it changes
//! the language, which is global.

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, TestAppContext, component::ActiveTheme as _,
    test::TestWindowExt as _,
};
use studio_app::i18n::{self, Language};
use studio_app::shell::{self, Shell, ShellOptions, window_size};
use studio_store::{AppSettings, Font, Store, Theme};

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

fn open(cx: &mut TestAppContext, store: Store) -> (AnyWindowHandle, Entity<Shell>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        shell::init(cx);
    });
    let opening = cx.update(|cx| {
        let options = ShellOptions {
            settings: AppSettings {
                language: Some(Language::English.code().into()),
                ..AppSettings::default()
            },
            show_unfinished: true,
            store: Some(store),
        };
        gpui_kit::open_window(window_size::options(None, cx), cx, move |window, cx| {
            cx.new(|cx| Shell::new(options, window, cx))
        })
    });
    cx.run_until_parked();
    ready(opening).expect("window opens")
}

#[gpui_kit::test]
fn theme_font_and_language_change_at_once_and_are_saved(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("studio.sqlite3");
    let (handle, _) = open(cx, Store::open(&path).unwrap());
    cx.update_window(handle, |_, window, cx| {
        shell::update_settings(window, cx, |settings| {
            settings.theme = Theme::Dark;
            settings.font = Font::Inter;
            settings.language = Some(Language::Spanish.code().into());
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let title = window.find(shell::TITLE_ID);
        assert_eq!(
            title.label(),
            Some(i18n::text_in("connect.title", Language::Spanish).as_ref())
        );
        assert!(cx.theme().is_dark(), "dark at once");
    })
    .unwrap();
    let current = cx.read(shell::settings);
    assert_eq!(current.theme, Theme::Dark);
    let saved = Store::open(&path).unwrap().app_settings().unwrap();
    assert_eq!(saved.theme, Theme::Dark);
    assert_eq!(saved.font, Font::Inter);
    assert_eq!(saved.language.as_deref(), Some("es"));
}
