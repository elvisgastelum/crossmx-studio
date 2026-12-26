//! Roles and accessible names an automated test can assert, read from the
//! AccessKit properties gpui gives the platform (not from rendered text).

use gpui_kit::{
    AppContext as _, Role, ScrollStrategy, TestAppContext, WindowBounds, WindowOptions, px,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use gpui_spike::{BUTTON_LABEL, FIELD_LABEL, LIST_LABEL, ROW_COUNT, row_label, window_size};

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

#[gpui_kit::test]
fn button_field_and_rows_expose_roles_and_names(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let opening = cx.update(|cx| {
        gpui_spike::open(
            None,
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds {
                    origin: Default::default(),
                    size: window_size(),
                })),
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let (handle, spike) = ready(opening).expect("window opens");

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        let button = window.find_by_label(BUTTON_LABEL);
        assert_eq!(button.role(), Some(Role::Button));

        let field = window.find_by_label(FIELD_LABEL);
        assert_eq!(field.role(), Some(Role::TextInput));
        window.click("name", cx);
        window.input("Desk X4", cx);
        assert_eq!(window.find("name").value(), Some("Desk X4"));

        let list = window.find_by_label(LIST_LABEL);
        assert_eq!(list.role(), Some(Role::List));
        let first = window.find_by_label(&row_label(0));
        assert_eq!(first.role(), Some(Role::ListItem));

        // Only the visible rows exist: the list is virtual.
        let rows = window.find_all_by_role(Role::ListItem).len();
        assert!(
            rows > 0 && rows < 40,
            "{rows} rows rendered out of {ROW_COUNT}"
        );
        assert!(window.try_find_by_label(&row_label(3999)).is_none());
    })
    .unwrap();

    // Scrolling brings far rows into the tree, still by name.
    cx.update_window(handle, |_, window, cx| {
        spike.update(cx, |spike, _| spike.scroll_to(3999, ScrollStrategy::Center));
        window.render_frame(cx);
        window.render_frame(cx);
        let far = window.find_by_label(&row_label(3999));
        assert_eq!(far.role(), Some(Role::ListItem));
        assert!(far.bounds().size.height > px(0.));
        assert!(window.try_find_by_label(&row_label(0)).is_none());
    })
    .unwrap();
}
