//! Roles, names, target sizes, focus and motion of the gallery controls,
//! read from the AccessKit properties gpui gives the platform. Runs on every
//! system with the kit test platform.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, MouseButton, Role, TestAppContext, WindowBounds,
    WindowOptions,
    component::{WindowExt as _, notification::Notification},
    test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _},
};
use studio_design::{
    Appearance, UiFont,
    controls::{self, State},
    gallery::{self, Gallery, Kind},
    kit,
    tokens::size::TARGET_MIN,
};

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

fn open(cx: &mut TestAppContext, reduce_motion: bool) -> (AnyWindowHandle, Entity<Gallery>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        kit::apply(cx, Appearance::Light, UiFont::UbuntuSans);
        cx.set_reduce_motion(reduce_motion);
    });
    let opening = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds {
                    origin: Default::default(),
                    size: gallery::window_size(),
                })),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Gallery::new(window, cx)),
        )
    });
    cx.run_until_parked();
    ready(opening).expect("window opens")
}

fn at_least_target(label: &str, width: f32, height: f32) {
    let min = TARGET_MIN;
    assert!(
        width >= min && height >= min,
        "{label}: target is {width} x {height} px, below {min} px"
    );
}

#[gpui_kit::test]
fn every_cell_has_a_role_a_name_and_a_big_enough_target(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for kind in Kind::ALL {
            for state in State::ALL {
                let label = gallery::cell_label(kind, state);
                let control = window.find_by_label(&label);
                assert_eq!(control.role(), Some(kind.role()), "{label}: role");
                assert!(
                    !control.label().unwrap_or_default().is_empty(),
                    "{label}: name"
                );
                if !kind.is_interactive() {
                    continue;
                }
                match kind {
                    // A tab is the target, not the bar around it.
                    Kind::Tabs => {
                        let tabs = window.within(label.clone()).find_all_by_role(Role::Tab);
                        assert_eq!(tabs.len(), 3, "{label}: tabs");
                        for tab in tabs {
                            let b = tab.bounds().size;
                            at_least_target(&label, b.width.into(), b.height.into());
                        }
                    }
                    // The labelled node of a field or select is the text
                    // inside; the frame has the cell label as its id.
                    Kind::Field | Kind::Select => {
                        let b = window.find(label.clone()).bounds().size;
                        at_least_target(&label, b.width.into(), b.height.into());
                    }
                    _ => {
                        let b = control.bounds().size;
                        at_least_target(&label, b.width.into(), b.height.into());
                    }
                }
                if state == State::Disabled && matches!(kind, Kind::Button | Kind::Checkbox) {
                    assert_eq!(control.disabled(), Some(true), "{label}: disabled");
                }
            }
        }
        // The primary action of every dialog preview is a target too.
        for state in State::ALL {
            let label = gallery::dialog_action_label(state);
            let action = window.find_by_label(&label);
            assert_eq!(action.role(), Some(Role::Button), "{label}: role");
            let b = action.bounds().size;
            at_least_target(&label, b.width.into(), b.height.into());
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn an_error_is_never_colour_alone(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for kind in Kind::ALL {
            let Some(message) = gallery::error_message(kind) else {
                continue;
            };
            let shown = window.find_all_by_label(message);
            assert_eq!(shown.len(), 1, "{kind:?}: the error words {message:?}");
            assert_eq!(shown[0].role(), Some(Role::Label));
            // The words sit in the Error column, in line with the control
            // (the labelled node of a field is the text inside its frame).
            let control = window.find_by_label(&gallery::cell_label(kind, State::Error));
            let (a, b) = (shown[0].bounds(), control.bounds());
            let (left, right): (f32, f32) = (b.origin.x.into(), b.right().into());
            let x: f32 = a.origin.x.into();
            assert!(
                x >= left - 24.0 && x <= right,
                "{kind:?}: the error words at {x} px are outside the column {left}..{right}"
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_keyboard_moves_a_real_focus(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let focused = |window: &gpui_kit::Window| -> Vec<String> {
            window
                .elements()
                .into_iter()
                .filter(|e| e.try_focused() == Ok(Some(true)))
                .map(|e| e.label().unwrap_or("(no name)").to_owned())
                .collect()
        };
        assert!(focused(window).is_empty(), "nothing is focused at start");
        window.press("tab", cx);
        window.render_frame(cx);
        let first = focused(window);
        assert_eq!(first, ["Button Default"], "the first tab stop");
        window.press("tab", cx);
        window.render_frame(cx);
        let second = focused(window);
        assert_eq!(second.len(), 1, "one element has focus: {second:?}");
        assert_ne!(first, second, "tab moves the focus");
    })
    .unwrap();
}

#[gpui_kit::test]
fn open_dialog_is_a_named_dialog(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        controls::open_dialog(
            window,
            cx,
            "Remove book?",
            "The book stays on the computer.",
            "Remove",
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let dialog = window.find_by_label("Remove book?");
        assert_eq!(dialog.role(), Some(Role::Dialog));
        assert!(window.try_find_by_label("Remove").is_some(), "its action");
    })
    .unwrap();
}

/// Frames the window still asks for after `rounds` renders.
fn frames_asked(handle: AnyWindowHandle, rounds: usize, cx: &mut TestAppContext) -> usize {
    let mut asked = 0;
    for _ in 0..rounds {
        cx.run_until_parked();
        asked += cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.simulate_next_frame(cx)
            })
            .unwrap();
    }
    asked
}

/// Lets every running animation reach its end.
fn settle(handle: AnyWindowHandle, cx: &mut TestAppContext) {
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_secs(2));
        frames_asked(handle, 2, cx);
    }
}

fn click_center(label: &str, scope: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let b = window
        .within(scope.to_owned())
        .find_by_label(label)
        .bounds();
    let at = b.center();
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

/// The four changes the motion tests make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Checkbox,
    Tab,
    Notification,
    Progress,
}

impl Change {
    const ALL: [Change; 4] = [
        Change::Checkbox,
        Change::Tab,
        Change::Notification,
        Change::Progress,
    ];

    fn apply(self, handle: AnyWindowHandle, gallery: &Entity<Gallery>, cx: &mut TestAppContext) {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            match self {
                Change::Checkbox => window.click("Checkbox Default", cx),
                Change::Tab => click_center("Sync", "Tabs Default", window, cx),
                Change::Notification => {
                    window.push_notification(Notification::info("Saved"), cx);
                }
                Change::Progress => gallery.update(cx, |g, cx| g.set_progress(90.0, cx)),
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn with_reduced_motion_nothing_animates(cx: &mut TestAppContext) {
    let (handle, gallery) = open(cx, true);
    // The first frame places the tab indicators; that is layout, asked once.
    frames_asked(handle, 1, cx);
    assert_eq!(frames_asked(handle, 3, cx), 0, "idle gallery");
    for change in Change::ALL {
        change.apply(handle, &gallery, cx);
        let first = frames_asked(handle, 1, cx);
        if change != Change::Tab {
            assert_eq!(first, 0, "{change:?}");
        }
        // A tab change moves the indicator once; nothing follows it.
        assert_eq!(
            frames_asked(handle, 3, cx),
            0,
            "{change:?}: frames after the first"
        );
    }
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find_by_label("Checkbox Default").checked(),
            Some(true)
        );
        let sync = window
            .within("Tabs Default".to_owned())
            .find_by_label("Sync");
        assert_eq!(sync.selected(), Some(true), "the Sync tab is selected");
    })
    .unwrap();
}

/// With motion on, a change keeps asking for frames until its animation ends.
/// The tab indicator is the exception: the test clock never moves its spring
/// (one layout frame, as with reduced motion), so tabs are not part of this
/// check.
#[gpui_kit::test]
fn without_reduced_motion_the_same_changes_animate(cx: &mut TestAppContext) {
    let (handle, gallery) = open(cx, false);
    for change in Change::ALL.into_iter().filter(|c| *c != Change::Tab) {
        settle(handle, cx);
        assert_eq!(
            frames_asked(handle, 2, cx),
            0,
            "{change:?}: a settled gallery is idle"
        );
        change.apply(handle, &gallery, cx);
        frames_asked(handle, 1, cx);
        assert!(
            frames_asked(handle, 2, cx) > 0,
            "{change:?} keeps asking for frames"
        );
    }
}
