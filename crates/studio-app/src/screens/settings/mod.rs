//! The settings screen. Its work runs in `services::settings`; its words
//! are in `locales/settings/`. Not built yet: it shows the shared empty view.

use gpui::{App, AppContext as _, Context, Entity, IntoElement, Render, Window};

use crate::screens::{Route, StateKind, StateText};
use crate::shell::{self, states};

/// Hidden from users until the screen is finished.
pub const READY: bool = false;

pub struct SettingsScreen;

pub fn new(_window: &mut Window, cx: &mut App) -> Entity<SettingsScreen> {
    cx.new(|_| SettingsScreen)
}

pub fn state(kind: StateKind) -> StateText {
    StateText::common(kind)
}

impl Render for SettingsScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        states::view(
            "settings",
            StateKind::Empty,
            &state(StateKind::Empty),
            |window, cx| shell::navigate(Route::Connect, window, cx),
            cx,
        )
    }
}
