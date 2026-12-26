//! File drop and file dialog wiring, through gpui's test platform. These
//! prove the app side; the OS drag session and the native dialog need the
//! manual checks in REPORT.md.

use std::path::PathBuf;

use gpui_kit::{
    AppContext as _, ExternalPaths, FileDropEvent, InputEvent as _, PathPromptOptions,
    TestAppContext, WindowBounds, WindowOptions,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use gpui_spike::{BUTTON_LABEL, window_size};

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

fn open(
    cx: &mut TestAppContext,
) -> (
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<gpui_spike::Spike>,
) {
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
    ready(opening).expect("window opens")
}

#[gpui_kit::test]
fn dropped_files_reach_the_drop_zone(cx: &mut TestAppContext) {
    let (handle, spike) = open(cx);
    let paths = vec![
        PathBuf::from("/books/a.epub"),
        PathBuf::from("/books/b.epub"),
    ];
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let position = window.find("drop").bounds().center();
        window.dispatch_event(
            FileDropEvent::Entered {
                position,
                paths: ExternalPaths(paths.iter().cloned().collect()),
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(FileDropEvent::Submit { position }.to_platform_input(), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.read_entity(&spike, |spike, _| {
        assert_eq!(spike.dropped(), paths.as_slice())
    });
}

#[gpui_kit::test]
fn the_file_dialog_answer_reaches_the_window(cx: &mut TestAppContext) {
    let (handle, spike) = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find_by_label(BUTTON_LABEL).visible());
        window.click("choose", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        cx.did_prompt_for_paths(),
        "the button opens the file dialog"
    );
    cx.simulate_path_prompt_response(|options: &PathPromptOptions| {
        assert!(options.files && options.multiple && !options.directories);
        Some(vec![PathBuf::from("/books/c.epub")])
    });
    cx.run_until_parked();
    cx.read_entity(&spike, |spike, _| {
        assert_eq!(spike.picked(), Some("1 file(s): c.epub"));
    });
}
