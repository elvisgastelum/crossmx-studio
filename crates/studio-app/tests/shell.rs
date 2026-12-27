//! The main window with the kit test platform: hidden screens, keyboard
//! navigation, focus after navigation and dialogs, notifications, no repaint
//! while idle, and the saved window size. Runs on every system. Only English
//! is used here: the language is global to the test process.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Role, TestAppContext, VisualTestContext,
    component::{WindowExt as _, notification::Notification},
    test::{TestQueryExt as _, TestWindowExt as _},
};
use studio_app::i18n::{self, Language};
use studio_app::screens::{Route, StateKind};
use studio_app::shell::{self, Shell, ShellOptions, dialogs, states, window_size};
use studio_store::{AppSettings, Store, WindowSize};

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

fn open_with(
    cx: &mut TestAppContext,
    show_unfinished: bool,
    store: Option<Store>,
    saved: Option<WindowSize>,
) -> (AnyWindowHandle, Entity<Shell>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        shell::init(cx);
        // Dialogs close at once, so focus comes back without waiting.
        cx.set_reduce_motion(true);
    });
    let opening = cx.update(|cx| {
        let options = ShellOptions {
            settings: AppSettings {
                window_size: saved,
                language: Some(Language::English.code().into()),
                ..AppSettings::default()
            },
            show_unfinished,
            store,
        };
        gpui_kit::open_window(window_size::options(saved, cx), cx, move |window, cx| {
            cx.new(|cx| Shell::new(options, window, cx))
        })
    });
    cx.run_until_parked();
    ready(opening).expect("window opens")
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>) {
    open_with(cx, true, None, None)
}

fn title_focused(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) -> bool {
    cx.update_window(handle, |_, window, cx| {
        shell.read(cx).title_focus().is_focused(window)
    })
    .unwrap()
}

fn route(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<Route> {
    cx.read(|cx| shell.read(cx).route())
}

#[gpui_kit::test]
fn unfinished_screens_are_hidden_from_users(cx: &mut TestAppContext) {
    let (handle, shell) = open_with(cx, false, None, None);
    let hidden: Vec<Route> = Route::ALL.into_iter().filter(|r| !r.ready()).collect();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for route in &hidden {
            assert!(
                window.try_find(format!("nav-{}", route.area())).is_none(),
                "{route:?} is listed"
            );
        }
        if Route::visible(false).next().is_none() {
            window.find(states::label("shell", StateKind::Empty));
        }
    })
    .unwrap();
    if Route::visible(false).next().is_none() {
        assert_eq!(route(cx, &shell), None);
    }
}

#[gpui_kit::test]
fn the_first_screen_opens_with_focus_on_its_title(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    assert_eq!(route(cx, &shell), Some(Route::Connect));
    assert!(title_focused(cx, handle, &shell));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let title = window.find(shell::TITLE_ID);
        assert_eq!(title.role(), Some(Role::Heading));
        assert_eq!(title.label(), Some(i18n::text("connect.title").as_ref()));
        let sidebar = window.find(shell::SIDEBAR_ID);
        assert_eq!(sidebar.role(), Some(Role::Navigation));
        for route in Route::ALL {
            window.find(format!("nav-{}", route.area()));
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn ctrl_tab_moves_between_screens_and_focus_follows(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    cx.update_window(handle, |_, window, cx| window.press("ctrl-tab", cx))
        .unwrap();
    assert_eq!(route(cx, &shell), Some(Route::Files));
    assert!(title_focused(cx, handle, &shell));
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-shift-tab", cx);
        window.press("ctrl-shift-tab", cx);
    })
    .unwrap();
    assert_eq!(route(cx, &shell), Some(Route::AppSettings));
    assert!(title_focused(cx, handle, &shell));
}

#[gpui_kit::test]
fn tab_and_enter_open_a_screen_from_the_sidebar(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    let reached = cx
        .update_window(handle, |_, window, cx| {
            for _ in 0..40 {
                window.press("tab", cx);
                if window.find("nav-firmware").try_focused() == Ok(Some(true)) {
                    window.press("enter", cx);
                    return true;
                }
            }
            false
        })
        .unwrap();
    assert!(reached, "Tab never reached the Firmware row");
    cx.run_until_parked();
    assert_eq!(route(cx, &shell), Some(Route::Firmware));
    assert!(title_focused(cx, handle, &shell));
}

#[gpui_kit::test]
fn focus_returns_to_the_title_after_a_dialog(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    let confirmed = Rc::new(Cell::new(false));
    cx.update_window(handle, |_, window, cx| {
        let confirmed = confirmed.clone();
        dialogs::confirm(
            window,
            cx,
            i18n::text("common.states.error.message"),
            i18n::text("common.states.offline.message"),
            i18n::text("common.states.error.next_step"),
            move |_, _| confirmed.set(true),
        );
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        !title_focused(cx, handle, &shell),
        "focus moves into the dialog"
    );
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let dialog = window.find_by_label(i18n::text("common.states.error.message").as_ref());
        assert_eq!(dialog.role(), Some(Role::Dialog));
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();
    assert!(!confirmed.get(), "Escape cancels");
    assert!(title_focused(cx, handle, &shell));
}

#[gpui_kit::test]
fn the_idle_window_asks_for_no_frames(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    let notified = Rc::new(Cell::new(0));
    let _watch = cx.update(|cx| {
        let notified = notified.clone();
        cx.observe(&shell, move |_, _| notified.set(notified.get() + 1))
    });
    let renders = cx.read(|cx| shell.read(cx).renders());
    for _ in 0..30 {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let frames = cx
            .update_window(handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        assert_eq!(frames, 0, "something asked for an animation frame");
    }
    assert_eq!(notified.get(), 0, "the shell changed while idle");
    assert_eq!(cx.read(|cx| shell.read(cx).renders()), renders);
    // The watch itself works: a change is seen.
    cx.update(|cx| shell.update(cx, |_, cx| cx.notify()));
    assert_eq!(notified.get(), 1);
}

#[gpui_kit::test]
fn closing_the_window_saves_its_size(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("studio.sqlite3");
    let mut store = Store::open(&path).unwrap();
    let mut settings = AppSettings {
        saved_addresses: vec!["192.168.4.1".into()],
        ..AppSettings::default()
    };
    store.save_app_settings(&settings).unwrap();
    let saved = WindowSize {
        width: 900,
        height: 600,
    };
    let (handle, _) = open_with(cx, true, Some(store), Some(saved));
    let mut window_cx = VisualTestContext::from_window(handle, cx);
    assert!(window_cx.simulate_close());
    let reopened = Store::open(&path).unwrap().app_settings().unwrap();
    settings.window_size = Some(saved);
    assert_eq!(reopened, settings, "only the size changes");
}

fn open_dialog(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    on_action: impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) {
    cx.update_window(handle, |_, window, cx| {
        dialogs::confirm(
            window,
            cx,
            i18n::text("common.states.error.message"),
            i18n::text("common.states.offline.message"),
            i18n::text("common.states.error.next_step"),
            on_action,
        );
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Tabs to the primary action of the open dialog and presses Enter there.
fn confirm_with_keys(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    let reached = cx
        .update_window(handle, |_, window, cx| {
            for _ in 0..20 {
                if window.find("dialog-action").try_focused() == Ok(Some(true)) {
                    window.press("enter", cx);
                    return true;
                }
                window.press("tab", cx);
            }
            false
        })
        .unwrap();
    assert!(reached, "Tab never reached the dialog action");
    cx.run_until_parked();
}

#[gpui_kit::test]
fn enter_runs_the_dialog_action(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    let confirmed = Rc::new(Cell::new(false));
    let seen = confirmed.clone();
    open_dialog(cx, handle, move |_, _| seen.set(true));
    confirm_with_keys(cx, handle);
    assert!(confirmed.get(), "Enter on the action confirms");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();
    assert!(title_focused(cx, handle, &shell));
}

#[gpui_kit::test]
fn a_dialog_action_can_navigate(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    open_dialog(cx, handle, |window, cx| {
        shell::navigate(Route::Sync, window, cx)
    });
    confirm_with_keys(cx, handle);
    assert_eq!(route(cx, &shell), Some(Route::Sync));
}

#[gpui_kit::test]
fn notifications_show_in_the_window(cx: &mut TestAppContext) {
    let (handle, _) = open(cx);
    let message = i18n::text("common.states.offline.message");
    cx.update_window(handle, |_, window, cx| {
        window.push_notification(Notification::info(message.clone()), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("notification").is_some(), "the toast shows");
    })
    .unwrap();
}

#[gpui_kit::test]
fn focus_lost_to_a_removed_control_comes_back_to_the_title(cx: &mut TestAppContext) {
    let (handle, shell) = open(cx);
    // Focus a control, then draw a frame without it, as when a screen
    // replaces its Retry button.
    cx.update_window(handle, |_, window, cx| {
        let gone = cx.focus_handle();
        window.focus(&gone, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(title_focused(cx, handle, &shell));
    cx.update_window(handle, |_, window, cx| window.press("ctrl-tab", cx))
        .unwrap();
    assert_eq!(route(cx, &shell), Some(Route::Files));
}

#[gpui_kit::test]
fn quitting_saves_the_window_size(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("studio.sqlite3");
    let store = Store::open(&path).unwrap();
    let (handle, _) = open_with(cx, true, Some(store), None);
    let resized = WindowSize {
        width: 1000,
        height: 700,
    };
    VisualTestContext::from_window(handle, cx)
        .simulate_resize(gpui_kit::size(gpui_kit::px(1000.0), gpui_kit::px(700.0)));
    cx.run_until_parked();
    cx.quit();
    let reopened = Store::open(&path).unwrap().app_settings().unwrap();
    assert_eq!(reopened.window_size, Some(resized));
}

#[gpui_kit::test]
fn settings_can_be_read_while_the_shell_updates(cx: &mut TestAppContext) {
    // As a screen does from its `new`, which runs inside the shell update.
    let (handle, shell) = open(cx);
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |_, cx| {
            assert_eq!(shell::settings(cx).language.as_deref(), Some("en"));
            shell::navigate(Route::Fonts, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(route(cx, &shell), Some(Route::Fonts));
}
