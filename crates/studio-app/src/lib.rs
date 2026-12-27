//! CrossMX Studio desktop app.

// Every `locales/<area>/<language>.json` file. English fills a missing key.
rust_i18n::i18n!("../../locales", fallback = "en");

pub mod i18n;
pub mod runtime;
pub mod screens;
pub mod services;
pub mod shell;
