//! CrossMX Studio desktop app.

// Every `locales/<area>/<language>.json` file. English fills a missing key.
rust_i18n::i18n!("../../locales", fallback = "en");

pub mod i18n;
pub mod runtime;
pub mod screens;
pub mod services;
pub mod shell;
/// The third-party Rust libraries compiled into the app and their licences.
/// `scripts/third-party-licences.py` writes it; CI checks it is current.
mod third_party;
