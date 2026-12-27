//! The sync screen. Its work runs in `services::sync`; its words
//! are in `locales/sync/`. Not built yet: it shows the shared empty view.

use gpui::{App, AppContext as _, Context, Entity, IntoElement, Render, Window};

use crate::screens::{Route, StateKind, StateText};
use crate::shell::{self, states};

/// Hidden from users until the screen is finished.
pub const READY: bool = false;

pub struct SyncScreen;

pub fn new(_window: &mut Window, cx: &mut App) -> Entity<SyncScreen> {
    cx.new(|_| SyncScreen)
}

pub fn state(kind: StateKind) -> StateText {
    StateText::common(kind)
}

impl Render for SyncScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        states::view(
            "sync",
            StateKind::Empty,
            &state(StateKind::Empty),
            |window, cx| shell::navigate(Route::Connect, window, cx),
            cx,
        )
    }
}
