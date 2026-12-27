//! The app languages. All user-facing text comes from `locales/<area>/`
//! through `rust_i18n::t!`; the language is one global for the whole app.

use gpui::SharedString;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::Spanish];

    /// The code of the locale files: `locales/<area>/<code>.json`.
    pub const fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Spanish => "es",
        }
    }

    /// The language a stored code or a system locale such as `es_MX.UTF-8`
    /// names, if the app has it.
    pub fn from_code(code: &str) -> Option<Self> {
        let base = code.split(['_', '-', '.']).next()?.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|language| language.code() == base)
    }

    /// The saved choice, else the first system language the app has, else
    /// English. The system list comes from the OS settings on macOS and
    /// Windows and from the locale variables on Linux, so the app follows
    /// the system language however it was started.
    pub fn resolve(saved: Option<&str>) -> Self {
        Self::resolve_from(saved, sys_locale::get_locales())
    }

    /// [`Self::resolve`] with the system languages given, most preferred first.
    pub fn resolve_from(saved: Option<&str>, system: impl IntoIterator<Item = String>) -> Self {
        saved
            .and_then(Self::from_code)
            .or_else(|| system.into_iter().find_map(|code| Self::from_code(&code)))
            .unwrap_or_default()
    }

    /// The language's name in itself, for the language choice.
    pub const fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Spanish => "Español",
        }
    }

    /// Makes this the language of every later `t!` call.
    pub fn apply(self) {
        rust_i18n::set_locale(self.code());
    }
}

/// The text of `key` in the current language.
pub fn text(key: &str) -> SharedString {
    rust_i18n::t!(key).to_string().into()
}

/// The text of `key` in `language`, whatever the current language is.
pub fn text_in(key: &str, language: Language) -> SharedString {
    rust_i18n::t!(key, locale = language.code())
        .to_string()
        .into()
}

/// Whether `language` has its own text for `key`, without the English fallback.
pub fn has(key: &str, language: Language) -> bool {
    crate::_rust_i18n_backend()
        .translate(language.code(), key)
        .is_some_and(|value| !value.trim().is_empty())
}

/// Every key `language` has, sorted.
pub fn keys(language: Language) -> Vec<String> {
    let mut keys: Vec<String> = crate::_rust_i18n_backend()
        .messages_for_locale(language.code())
        .unwrap_or_default()
        .into_iter()
        .map(|(key, _)| key.into_owned())
        .collect();
    keys.sort();
    keys
}

#[cfg(test)]
mod tests;
