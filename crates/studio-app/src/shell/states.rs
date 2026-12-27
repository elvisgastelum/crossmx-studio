//! The shared empty, loading, error and offline views. Each says what
//! happened in words and an icon, never colour alone, and offers one next step.

use gpui::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_kit::{
    TestSupportExt as _,
    component::{Icon, IconName, Sizable as _, v_flex},
};
use studio_design::{
    controls::{self, State},
    tokens::{size, spacing, typography},
};

use crate::i18n;
use crate::screens::{StateKind, StateText};

/// The accessible name of the view of `kind` on `area`, used by tests.
pub fn label(area: &str, kind: StateKind) -> String {
    format!("{area}-{}-view", kind.key())
}

/// One shared view. `on_next` runs the next step from its button.
pub fn view(
    area: &str,
    kind: StateKind,
    text: &StateText,
    on_next: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let p = controls::palette(cx);
    let (icon, role) = match kind {
        StateKind::Empty => (IconName::Inbox, Role::Status),
        StateKind::Loading => (IconName::LoaderCircle, Role::Status),
        StateKind::Error => (IconName::TriangleAlert, Role::Alert),
        StateKind::Offline => (IconName::Network, Role::Status),
    };
    let message = i18n::text(&text.message);
    let body = typography::BODY;
    v_flex()
        .id(label(area, kind))
        .role(role)
        .test_support()
        .aria_label(message.clone())
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(spacing::MD))
        .p(px(spacing::XL))
        .child(
            Icon::new(icon)
                .with_size(px(size::ICON_LG))
                .text_color(p.text_muted.hsla()),
        )
        .child(
            div()
                .max_w(px(420.0))
                .text_center()
                .text_size(px(body.size))
                .line_height(px(body.line_height))
                .text_color(p.text.hsla())
                .child(message),
        )
        .child(controls::button(
            format!("{area}-{}-next", kind.key()),
            i18n::text(&text.next_step),
            State::Default,
            move |_, window, cx| on_next(window, cx),
            cx,
        ))
        .into_any_element()
}
