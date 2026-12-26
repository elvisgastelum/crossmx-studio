//! Opens the control gallery in a real window, light by default.
//!
//! `cargo run -p studio-design --example gallery` or add `-- --dark`.

use gpui_kit::{AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowOptions};
use studio_design::{
    Appearance, UiFont, fonts,
    gallery::{self, Gallery},
    kit, system_motion,
};

fn main() {
    let appearance = if std::env::args().any(|arg| arg == "--dark") {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            fonts::register(cx).expect("the bundled fonts register");
            kit::apply(cx, appearance, UiFont::UbuntuSans);
            system_motion::apply_system_reduced_motion(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    gallery::window_size(),
                    cx,
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Gallery::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
