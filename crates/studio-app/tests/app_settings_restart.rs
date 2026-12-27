//! The look and language choices of the app settings screen, saved and read
//! back after a restart. Its own test process with one window test, because
//! the language is global.

mod support;

use gpui_kit::{AppContext as _, TestAppContext, component::ActiveTheme as _};
use studio_app::i18n::{self, Language};
use studio_app::shell;
use studio_store::{Font, Store, Theme};

use support::{click, english, label, open};

#[gpui_kit::test]
fn theme_font_and_language_apply_at_once_and_survive_a_restart(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("studio.sqlite3");
    let (handle, _) = open(cx, english(), Some(Store::open(&path).unwrap()));
    for id in [
        "app-settings-theme-dark",
        "app-settings-font-inter",
        "app-settings-language-es",
    ] {
        click(cx, handle, id);
    }
    assert_eq!(
        label(cx, handle, shell::TITLE_ID).as_deref(),
        Some(i18n::text_in("app_settings.title", Language::Spanish).as_ref()),
        "Spanish at once"
    );
    cx.update(|cx| assert!(cx.theme().is_dark(), "dark at once"));

    // A restart reads the store again, as `main` does.
    let saved = Store::open(&path).unwrap().app_settings().unwrap();
    assert_eq!(saved.theme, Theme::Dark);
    assert_eq!(saved.font, Font::Inter);
    assert_eq!(saved.language.as_deref(), Some("es"));
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let (handle, _) = open(cx, saved, None);
    assert_eq!(
        label(cx, handle, shell::TITLE_ID).as_deref(),
        Some(i18n::text_in("app_settings.title", Language::Spanish).as_ref())
    );
    cx.update(|cx| assert!(cx.theme().is_dark()));
    assert_eq!(cx.read(shell::settings).font, Font::Inter);

    // "Same as the system" saves no language; picking one again keeps it.
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let (handle, _) = open(cx, english(), Some(Store::open(&path).unwrap()));
    click(cx, handle, "app-settings-language-system");
    assert_eq!(cx.read(shell::settings).language, None);
    let saved = Store::open(&path).unwrap().app_settings().unwrap();
    assert_eq!(saved.language, None, "follows the system after a restart");
    click(cx, handle, "app-settings-language-en");
    let saved = Store::open(&path).unwrap().app_settings().unwrap();
    assert_eq!(saved.language.as_deref(), Some("en"));
}
