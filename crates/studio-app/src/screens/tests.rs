use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use super::*;
use crate::i18n::{self, Language};

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

#[test]
fn every_route_has_a_screen_a_service_and_translations() {
    let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    for route in Route::ALL {
        let area = route.area();
        assert!(
            src().join("screens").join(area).join("mod.rs").is_file(),
            "screens/{area}"
        );
        let service = route.service();
        assert!(
            src()
                .join("services")
                .join(service)
                .join("mod.rs")
                .is_file(),
            "services/{service}"
        );
        for language in Language::ALL {
            assert!(
                locales
                    .join(area)
                    .join(format!("{}.json", language.code()))
                    .is_file(),
                "locales/{area}/{}.json",
                language.code()
            );
            assert!(
                i18n::has(&format!("{area}.title"), language),
                "{area}.title in {}",
                language.code()
            );
        }
    }
}

#[test]
fn every_screen_has_all_four_shared_views() {
    for route in Route::ALL {
        assert_screen_states(route.area(), |kind| route.state(kind));
    }
}

#[test]
#[should_panic(expected = "has no")]
fn the_state_helper_fails_on_a_missing_text() {
    assert_screen_states("broken", |kind| StateText::keys("broken", kind));
}

#[test]
fn unfinished_screens_are_hidden_unless_asked_for() {
    assert!(Route::visible(false).all(Route::ready));
    assert_eq!(Route::visible(true).count(), Route::ALL.len());
    let not_ready = Route::ALL.iter().filter(|route| !route.ready()).count();
    assert_eq!(Route::visible(false).count(), Route::ALL.len() - not_ready);
}

/// String literals that read as words: with a capital letter or a space.
/// Ids, translation keys and key bindings are lower case without spaces, so a
/// single lower-case word is not caught. Log, panic and assert messages are
/// for developers and are skipped, also over several lines.
fn fixed_texts(source: &str) -> Vec<(usize, String)> {
    let literal = Regex::new(r#""((?:[^"\\]|\\.)*)""#).unwrap();
    let developer = Regex::new(r"log::|panic!|expect\(|unreachable!|assert").unwrap();
    // Unit tests at the end of a file may use any text.
    let code = source.split("#[cfg(test)]").next().unwrap_or_default();
    let mut found = Vec::new();
    // Open parentheses of a developer message call still running.
    let mut open: i32 = 0;
    for (number, line) in code.lines().enumerate() {
        let line = line.split("//").next().unwrap_or_default();
        let depth = line.matches('(').count() as i32 - line.matches(')').count() as i32;
        if open > 0 {
            open = (open + depth).max(0);
            continue;
        }
        if developer.is_match(line) {
            open = depth.max(0);
            continue;
        }
        for capture in literal.captures_iter(line) {
            let text = &capture[1];
            let words = text.chars().any(char::is_alphabetic)
                && text.chars().any(|c| c.is_uppercase() || c == ' ');
            if words {
                found.push((number + 1, text.to_string()));
            }
        }
    }
    found
}

/// Text the user reads must come from the translation files.
#[test]
fn screens_and_the_shell_have_no_fixed_text() {
    let mut checked = 0;
    for dir in ["screens", "shell"] {
        let mut files = Vec::new();
        collect(&src().join(dir), &mut files);
        for file in files {
            if file.file_name().is_some_and(|name| name == "tests.rs") {
                continue;
            }
            let source = fs::read_to_string(&file).unwrap();
            let found = fixed_texts(&source);
            assert!(
                found.is_empty(),
                "{}: fixed text, use a key from locales/: {found:?}",
                file.display()
            );
            checked += 1;
        }
    }
    assert!(
        checked >= Route::ALL.len(),
        "the fixed text check found no files"
    );
}

#[test]
fn the_fixed_text_check_catches_a_literal() {
    for fixed in [
        r#"div().child("Hello")"#,
        r#"controls::button("save", "Save", State::Default, save, cx)"#,
        "div().child(\n    \"long text\",\n)",
        r#"dialogs::confirm(window, cx, "Remove?".into(), m, a, f)"#,
        r#"Notification::error("Connection lost")"#,
    ] {
        assert!(!fixed_texts(fixed).is_empty(), "missed: {fixed}");
    }
    for allowed in [
        r#"div().id("shell-main")"#,
        r#"div().child(i18n::text("shell.app_name"))"#,
        r#"KeyBinding::new("ctrl-shift-tab", PreviousScreen, Some(CONTEXT))"#,
        r#"format!("{area}-{}-view", kind.key())"#,
        r#"log::warn!("settings not saved: {error}");"#,
        r#"// A comment with "Quoted Words"."#,
        "assert!(\n    ok,\n    \"{area}: Missing text\"\n);",
    ] {
        assert!(fixed_texts(allowed).is_empty(), "flagged: {allowed}");
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}
