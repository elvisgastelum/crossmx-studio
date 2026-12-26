//! CrossMX Studio desktop app.

use studio_app::runtime::Runtime;
use studio_app::services::logs;

fn main() {
    if let Some(dir) = logs::default_dir()
        && let Err(error) = logs::init(&dir, log::LevelFilter::Info)
    {
        eprintln!("logging to a file is off: {error}");
    }
    // Owned for the whole run; the window opens here once the shell exists.
    let _runtime = Runtime::new().expect("start the tokio runtime");
}
