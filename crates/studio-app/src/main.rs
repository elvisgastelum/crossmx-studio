//! CrossMX Studio desktop app.

use gpui_kit::TaskExt as _;
use studio_app::runtime::Runtime;
use studio_app::services::logs;
use studio_app::shell::{self, ShellOptions};
use studio_design::{fonts, system_motion};
use studio_store::Store;

fn main() {
    if let Some(dir) = logs::default_dir()
        && let Err(error) = logs::init(&dir, log::LevelFilter::Info)
    {
        eprintln!("logging to a file is off: {error}");
    }
    // Owned for the whole run, outside any async code.
    let runtime = Runtime::new().expect("start the tokio runtime");
    let work = runtime.handle();
    let store = match Store::open_default() {
        Ok(store) => Some(store),
        Err(error) => {
            log::warn!("settings are not kept this run: {error}");
            None
        }
    };
    let settings = store
        .as_ref()
        .and_then(|store| match store.app_settings() {
            Ok(settings) => Some(settings),
            Err(error) => {
                log::warn!("default settings used: {error}");
                None
            }
        })
        .unwrap_or_default();
    let options = ShellOptions {
        settings,
        show_unfinished: std::env::var("CROSSMX_STUDIO_PREVIEW").as_deref() == Ok("1"),
        store,
    };
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            if let Err(error) = fonts::register(cx) {
                log::warn!("bundled fonts not registered: {error}");
            }
            system_motion::apply_system_reduced_motion(cx);
            shell::init(cx);
            cx.set_global(work);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            shell::open(options, cx).detach_and_log_err(cx);
            cx.activate(true);
        });
}
