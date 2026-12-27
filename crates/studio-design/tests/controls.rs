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
    gallery::{self, CHECKED_LABEL, Gallery, Kind, SELECTED_LABEL},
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

/// Presses Tab until the element named `label` has focus.
fn tab_to(label: &str, handle: AnyWindowHandle, cx: &mut TestAppContext) {
    for _ in 0..120 {
        let focused = cx
            .update_window(handle, |_, window, cx| {
                window.press("tab", cx);
                window.render_frame(cx);
                window
                    .elements()
                    .into_iter()
                    .any(|e| e.try_focused() == Ok(Some(true)) && e.label() == Some(label))
            })
            .unwrap();
        if focused {
            return;
        }
    }
    panic!("Tab did not reach {label}");
}

fn activated(gallery: &Entity<Gallery>, cx: &mut TestAppContext) -> Option<String> {
    gallery.read_with(cx, |g, _| g.activated().map(str::to_owned))
}

#[gpui_kit::test]
fn pressed_checkbox_and_row_are_the_default_look(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let checkbox = |state| window.find_by_label(&gallery::cell_label(Kind::Checkbox, state));
        let row = |state| window.find_by_label(&gallery::cell_label(Kind::ListRow, state));
        // The checked box and the selected row sit in the Default cell.
        let checked = window.find_by_label(CHECKED_LABEL);
        assert_eq!(checked.role(), Some(Role::CheckBox));
        assert_eq!(checked.checked(), Some(true), "the checked box");
        let selected = window.find_by_label(SELECTED_LABEL);
        assert_eq!(selected.role(), Some(Role::ListItem));
        assert_eq!(selected.selected(), Some(true), "the selected row");
        for state in State::ALL {
            assert_ne!(checkbox(state).checked(), Some(true), "{state:?} checkbox");
            assert_ne!(row(state).selected(), Some(true), "{state:?} row");
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn every_gallery_element_fits_the_window(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let height: f32 = gallery::window_size().height.into();
        let pad = studio_design::tokens::spacing::XL;
        let bottom = window
            .elements()
            .into_iter()
            .map(|e| f32::from(e.bounds().bottom()))
            .fold(0.0, f32::max);
        assert!(
            bottom + pad <= height,
            "content reaches {bottom} px (plus {pad} px padding) of {height}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_button_runs_its_handler_on_click_enter_and_space(cx: &mut TestAppContext) {
    let (handle, gallery) = open(cx, true);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("Button Default", cx);
    })
    .unwrap();
    assert_eq!(activated(&gallery, cx).as_deref(), Some("Button Default"));
    for key in ["enter", "space"] {
        // Activate another control first, so the change is the key's.
        cx.update_window(handle, |_, window, cx| window.click("Button Hover", cx))
            .unwrap();
        assert_eq!(activated(&gallery, cx).as_deref(), Some("Button Hover"));
        tab_to("Button Default", handle, cx);
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        assert_eq!(
            activated(&gallery, cx).as_deref(),
            Some("Button Default"),
            "{key}"
        );
    }
}

#[gpui_kit::test]
fn a_list_row_runs_its_handler_on_click_enter_and_space(cx: &mut TestAppContext) {
    let (handle, gallery) = open(cx, true);
    let row = gallery::cell_label(Kind::ListRow, State::Default);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(row.clone(), cx);
    })
    .unwrap();
    assert_eq!(activated(&gallery, cx).as_deref(), Some(row.as_str()));
    for key in ["enter", "space"] {
        cx.update_window(handle, |_, window, cx| window.click("Button Hover", cx))
            .unwrap();
        assert_eq!(activated(&gallery, cx).as_deref(), Some("Button Hover"));
        tab_to(&row, handle, cx);
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        assert_eq!(
            activated(&gallery, cx).as_deref(),
            Some(row.as_str()),
            "{key}"
        );
    }
    // A disabled row does nothing.
    let disabled = gallery::cell_label(Kind::ListRow, State::Disabled);
    cx.update_window(handle, |_, window, cx| window.click("Button Hover", cx))
        .unwrap();
    cx.update_window(handle, |_, window, cx| window.click(disabled.clone(), cx))
        .unwrap();
    assert_eq!(activated(&gallery, cx).as_deref(), Some("Button Hover"));
}

/// One frame of a 60 Hz display.
const FRAME: Duration = Duration::from_millis(16);

/// Frames the window still asks for over `rounds` renders, each one a frame
/// later than the one before, so springs and transitions really run.
fn frames_asked(handle: AnyWindowHandle, rounds: usize, cx: &mut TestAppContext) -> usize {
    let mut asked = 0;
    for _ in 0..rounds {
        cx.executor().advance_clock(FRAME);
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

fn click_at(
    b: gpui_kit::Bounds<gpui_kit::Pixels>,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    let at = b.center();
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

fn click_center(label: &str, scope: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let b = window
        .within(scope.to_owned())
        .find_by_label(label)
        .bounds();
    click_at(b, window, cx);
}

/// The changes the motion tests make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Checkbox,
    Tab,
    Notification,
    Progress,
    Dialog,
    Select,
}

impl Change {
    const ALL: [Change; 6] = [
        Change::Checkbox,
        Change::Tab,
        Change::Notification,
        Change::Progress,
        Change::Dialog,
        Change::Select,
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
                Change::Dialog => {
                    controls::open_dialog(window, cx, "Remove book?", "Gone.", "Remove");
                }
                Change::Select => {
                    let b = window.find("Select Default".to_owned()).bounds();
                    click_at(b, window, cx);
                }
            }
        })
        .unwrap();
    }

    /// Closes what the change opened, so the next change starts clean.
    fn undo(self, handle: AnyWindowHandle, cx: &mut TestAppContext) {
        cx.update_window(handle, |_, window, cx| match self {
            Change::Dialog => window.close_dialog(cx),
            Change::Select => window.press("escape", cx),
            _ => {}
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn with_reduced_motion_nothing_animates(cx: &mut TestAppContext) {
    let (handle, gallery) = open(cx, true);
    for change in Change::ALL {
        settle(handle, cx);
        assert_eq!(
            frames_asked(handle, 3, cx),
            0,
            "{change:?}: a settled gallery is idle"
        );
        change.apply(handle, &gallery, cx);
        // A tab change asks for one layout frame even with reduced motion: the
        // kit re-renders the bar once when the selected tab is measured away
        // from its indicator (gpui-component-1.1.0 src/tab/tab_bar.rs:830-846).
        // That frame places the indicator; nothing animates after it.
        let layout = usize::from(change == Change::Tab);
        let first = frames_asked(handle, 1, cx);
        assert!(
            first <= layout,
            "{change:?}: {first} frames after the change"
        );
        assert_eq!(
            frames_asked(handle, 3, cx),
            0,
            "{change:?}: frames after the first"
        );
        change.undo(handle, cx);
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

/// With motion on, every change keeps asking for frames until its animation
/// ends.
#[gpui_kit::test]
fn without_reduced_motion_the_same_changes_animate(cx: &mut TestAppContext) {
    let (handle, gallery) = open(cx, false);
    for change in Change::ALL {
        settle(handle, cx);
        assert_eq!(
            frames_asked(handle, 2, cx),
            0,
            "{change:?}: a settled gallery is idle"
        );
        change.apply(handle, &gallery, cx);
        let frames = frames_asked(handle, 3, cx);
        if change == Change::Tab {
            // The default tab variant has no sliding indicator
            // (gpui-component tab_bar.rs:345-348): only its layout frame.
            assert_eq!(frames, 1, "Tab asks for one layout frame only");
        } else {
            assert!(frames > 0, "{change:?} keeps asking for frames");
        }
        change.undo(handle, cx);
    }
}
