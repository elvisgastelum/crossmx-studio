//! The fonts screen. Its work runs in `services::fonts`; its words
//! are in `locales/fonts/`. Not built yet: it shows the shared empty view.

use gpui::{App, AppContext as _, Context, Entity, IntoElement, Render, Window};

use crate::screens::{Route, StateKind, StateText};
use crate::shell::{self, states};

/// Hidden from users until the screen is finished.
pub const READY: bool = false;

pub struct FontsScreen;

pub fn new(_window: &mut Window, cx: &mut App) -> Entity<FontsScreen> {
    cx.new(|_| FontsScreen)
}

pub fn state(kind: StateKind) -> StateText {
    StateText::common(kind)
}

impl Render for FontsScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        states::view(
            "fonts",
            StateKind::Empty,
            &state(StateKind::Empty),
            |window, cx| shell::navigate(Route::Connect, window, cx),
            cx,
        )
    }
}
