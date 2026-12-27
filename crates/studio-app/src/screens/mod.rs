//! App screens and the route table.
//!
//! Each screen is one module here, one service module in `services/` and one
//! translation folder `locales/<area>/` with `en.json` and `es.json`, whose
//! only top-level key is the area. A screen ticket changes only those three
//! places and flips `READY` in its module when users may see it.
//!
//! A screen module provides:
//! - `pub const READY: bool`: the sidebar hides the screen while it is false;
//! - `pub fn new(window, cx) -> Entity<impl Render>`: the body under the title;
//! - `pub fn state(kind) -> StateText`: the words of the shared empty,
//!   loading, error and offline views (see `shell::states`).

pub mod app_settings;
pub mod connect;
pub mod files;
pub mod firmware;
pub mod fonts;
pub mod highlights;
pub mod screenshots;
pub mod settings;
pub mod stats;
pub mod sync;
pub mod transfers;

use gpui::{AnyView, App, SharedString, Window};

use crate::i18n;

/// Every screen, in sidebar order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    Connect,
    Files,
    Transfers,
    Firmware,
    Screenshots,
    Settings,
    Fonts,
    Stats,
    Highlights,
    Sync,
    AppSettings,
}

impl Route {
    pub const ALL: [Route; 11] = [
        Route::Connect,
        Route::Files,
        Route::Transfers,
        Route::Firmware,
        Route::Screenshots,
        Route::Settings,
        Route::Fonts,
        Route::Stats,
        Route::Highlights,
        Route::Sync,
        Route::AppSettings,
    ];

    /// The module name, the `locales/<area>/` folder and the key prefix.
    pub const fn area(self) -> &'static str {
        match self {
            Route::Connect => "connect",
            Route::Files => "files",
            Route::Transfers => "transfers",
            Route::Firmware => "firmware",
            Route::Screenshots => "screenshots",
            Route::Settings => "settings",
            Route::Fonts => "fonts",
            Route::Stats => "stats",
            Route::Highlights => "highlights",
            Route::Sync => "sync",
            Route::AppSettings => "app_settings",
        }
    }

    /// The module in `services/` that does the screen's work.
    pub const fn service(self) -> &'static str {
        match self {
            Route::Connect => "connection",
            Route::AppSettings => "updates",
            other => other.area(),
        }
    }

    /// Whether users may see the screen.
    pub const fn ready(self) -> bool {
        match self {
            Route::Connect => connect::READY,
            Route::Files => files::READY,
            Route::Transfers => transfers::READY,
            Route::Firmware => firmware::READY,
            Route::Screenshots => screenshots::READY,
            Route::Settings => settings::READY,
            Route::Fonts => fonts::READY,
            Route::Stats => stats::READY,
            Route::Highlights => highlights::READY,
            Route::Sync => sync::READY,
            Route::AppSettings => app_settings::READY,
        }
    }

    /// The screen name in the sidebar and the title area.
    pub fn title(self) -> SharedString {
        i18n::text(&format!("{}.title", self.area()))
    }

    /// The routes the sidebar lists: the ready ones, or all of them when
    /// unfinished screens are shown (`CROSSMX_STUDIO_PREVIEW=1`).
    pub fn visible(show_unfinished: bool) -> impl Iterator<Item = Route> {
        Self::ALL
            .into_iter()
            .filter(move |route| show_unfinished || route.ready())
    }

    /// The words of the shared views on this screen.
    pub fn state(self, kind: StateKind) -> StateText {
        match self {
            Route::Connect => connect::state(kind),
            Route::Files => files::state(kind),
            Route::Transfers => transfers::state(kind),
            Route::Firmware => firmware::state(kind),
            Route::Screenshots => screenshots::state(kind),
            Route::Settings => settings::state(kind),
            Route::Fonts => fonts::state(kind),
            Route::Stats => stats::state(kind),
            Route::Highlights => highlights::state(kind),
            Route::Sync => sync::state(kind),
            Route::AppSettings => app_settings::state(kind),
        }
    }

    /// Builds the screen body. The shell drops it when the user leaves, which
    /// cancels the screen's running work.
    pub fn build(self, window: &mut Window, cx: &mut App) -> AnyView {
        match self {
            Route::Connect => connect::new(window, cx).into(),
            Route::Files => files::new(window, cx).into(),
            Route::Transfers => transfers::new(window, cx).into(),
            Route::Firmware => firmware::new(window, cx).into(),
            Route::Screenshots => screenshots::new(window, cx).into(),
            Route::Settings => settings::new(window, cx).into(),
            Route::Fonts => fonts::new(window, cx).into(),
            Route::Stats => stats::new(window, cx).into(),
            Route::Highlights => highlights::new(window, cx).into(),
            Route::Sync => sync::new(window, cx).into(),
            Route::AppSettings => app_settings::new(window, cx).into(),
        }
    }
}

/// The shared views every screen has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateKind {
    Empty,
    Loading,
    Error,
    Offline,
}

impl StateKind {
    pub const ALL: [StateKind; 4] = [
        StateKind::Empty,
        StateKind::Loading,
        StateKind::Error,
        StateKind::Offline,
    ];

    /// The key segment under `<area>.states.` and `common.states.`.
    pub const fn key(self) -> &'static str {
        match self {
            StateKind::Empty => "empty",
            StateKind::Loading => "loading",
            StateKind::Error => "error",
            StateKind::Offline => "offline",
        }
    }
}

/// Translation keys of one shared view: what happened and the next step,
/// which is the label of the view's one action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateText {
    pub message: String,
    pub next_step: String,
}

impl StateText {
    /// The general words in `locales/common/`, for screens that have no
    /// words of their own yet.
    pub fn common(kind: StateKind) -> Self {
        Self::keys("common", kind)
    }

    /// `<prefix>.states.<kind>.message` and `.next_step`.
    pub fn keys(prefix: &str, kind: StateKind) -> Self {
        let base = format!("{prefix}.states.{}", kind.key());
        Self {
            message: format!("{base}.message"),
            next_step: format!("{base}.next_step"),
        }
    }
}

/// Test helper: panics unless `state` gives every shared view a message and a
/// next step that exist in every language.
pub fn assert_screen_states(area: &str, state: impl Fn(StateKind) -> StateText) {
    for kind in StateKind::ALL {
        let text = state(kind);
        for language in i18n::Language::ALL {
            for key in [&text.message, &text.next_step] {
                assert!(
                    i18n::has(key, language),
                    "{area}: the {kind:?} view has no {} text for {key}",
                    language.code()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
