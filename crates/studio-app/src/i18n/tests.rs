use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use super::*;
use crate::screens::Route;

fn locales_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales")
}

/// `prefix.key` → text for every string in a translation file.
fn flatten(prefix: &str, value: &serde_json::Value, out: &mut BTreeMap<String, String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                flatten(&format!("{prefix}.{key}"), value, out);
            }
        }
        serde_json::Value::String(text) => {
            out.insert(prefix.to_string(), text.clone());
        }
        other => panic!("{prefix}: only objects and strings are allowed, found {other}"),
    }
}

fn read_area(dir: &Path, area: &str, language: Language) -> BTreeMap<String, String> {
    let path = dir.join(format!("{}.json", language.code()));
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let top = value
        .as_object()
        .unwrap_or_else(|| panic!("{}: not an object", path.display()));
    let keys: Vec<&String> = top.keys().collect();
    assert_eq!(
        keys,
        [area],
        "{}: the only top-level key must be the folder name",
        path.display()
    );
    let mut out = BTreeMap::new();
    flatten(area, &top[area], &mut out);
    out
}

#[test]
fn every_area_has_the_same_keys_in_english_and_spanish() {
    let mut areas = Vec::new();
    for entry in fs::read_dir(locales_dir()).expect("locales folder") {
        let entry = entry.unwrap();
        if !entry.file_type().unwrap().is_dir() {
            continue;
        }
        let area = entry.file_name().into_string().unwrap();
        let mut files: Vec<String> = fs::read_dir(entry.path())
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        assert_eq!(files, ["en.json", "es.json"], "locales/{area}/");
        let english = read_area(&entry.path(), &area, Language::English);
        let spanish = read_area(&entry.path(), &area, Language::Spanish);
        let only_english: Vec<&String> = english
            .keys()
            .filter(|k| !spanish.contains_key(*k))
            .collect();
        let only_spanish: Vec<&String> = spanish
            .keys()
            .filter(|k| !english.contains_key(*k))
            .collect();
        assert!(
            only_english.is_empty() && only_spanish.is_empty(),
            "locales/{area}: missing in Spanish {only_english:?}, missing in English {only_spanish:?}"
        );
        for (key, text) in english.iter().chain(spanish.iter()) {
            assert!(!text.trim().is_empty(), "{key} is empty");
        }
        areas.push(area);
    }
    for route in Route::ALL {
        assert!(
            areas.iter().any(|area| area == route.area()),
            "locales/{}/ is missing",
            route.area()
        );
    }
    for shared in ["common", "shell"] {
        assert!(areas.iter().any(|area| area == shared), "locales/{shared}/");
    }
}

#[test]
fn the_compiled_languages_have_the_same_keys() {
    assert!(!keys(Language::English).is_empty());
    assert_eq!(keys(Language::English), keys(Language::Spanish));
}

/// Every source file of the crate.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_key_the_source_names_exists_in_both_languages() {
    let call = Regex::new(r#"(?:text|text_in|t!)\(\s*"([a-z_]+(?:\.[a-z_]+)+)""#).unwrap();
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut found = 0;
    for file in files {
        let source = fs::read_to_string(&file).unwrap();
        for key in call.captures_iter(&source).map(|c| c[1].to_string()) {
            found += 1;
            for language in Language::ALL {
                assert!(
                    has(&key, language),
                    "{}: {key} has no {} text",
                    file.display(),
                    language.code()
                );
            }
        }
    }
    assert!(found > 0, "the key search found no keys");
}

#[test]
fn a_missing_key_is_reported_per_language() {
    assert!(has("common.cancel", Language::Spanish));
    assert!(!has("common.no_such_key", Language::English));
}

#[test]
fn codes_name_the_language() {
    assert_eq!(Language::from_code("es"), Some(Language::Spanish));
    assert_eq!(Language::from_code("es_MX.UTF-8"), Some(Language::Spanish));
    assert_eq!(Language::from_code("en-US"), Some(Language::English));
    assert_eq!(Language::from_code("fr_FR"), None);
    assert_eq!(Language::from_code("C"), None);
    assert_eq!(Language::resolve(Some("es")), Language::Spanish);
}

#[test]
fn text_in_reads_the_named_language() {
    assert_eq!(text_in("common.cancel", Language::Spanish), "Cancelar");
    assert_eq!(text_in("common.cancel", Language::English), "Cancel");
}

fn system(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|code| code.to_string()).collect()
}

#[test]
fn the_saved_language_comes_before_the_system_language() {
    let spanish_system = system(&["es-MX"]);
    assert_eq!(
        Language::resolve_from(Some("en"), spanish_system.clone()),
        Language::English
    );
    // An unknown saved value counts as no choice.
    assert_eq!(
        Language::resolve_from(Some("fr"), spanish_system.clone()),
        Language::Spanish
    );
    assert_eq!(
        Language::resolve_from(None, spanish_system),
        Language::Spanish
    );
}

#[test]
fn the_first_system_language_the_app_has_wins() {
    assert_eq!(
        Language::resolve_from(None, system(&["fr-FR", "es-ES", "en-US"])),
        Language::Spanish
    );
    assert_eq!(
        Language::resolve_from(None, system(&["C", "en_GB.UTF-8"])),
        Language::English
    );
}

#[test]
fn english_when_no_system_language_is_known() {
    assert_eq!(
        Language::resolve_from(None, system(&["fr-FR", "de"])),
        Language::English
    );
    assert_eq!(Language::resolve_from(None, system(&[])), Language::English);
}
