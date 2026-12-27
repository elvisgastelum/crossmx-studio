//! Dialogs in the kit's dialog layer, with translated buttons. The kit traps
//! focus inside the dialog and gives it back to the opener when it closes.

use std::rc::Rc;

use gpui::{App, ClickEvent, ParentElement as _, SharedString, Styled as _, Window, div, px};
use gpui_kit::component::{
    Sizable as _, Size, WindowExt as _, button::Button, dialog::DialogId, h_flex,
};
use studio_design::{
    controls::{self, State},
    tokens::{size, spacing},
};

use crate::i18n;

type Action = dyn Fn(&mut Window, &mut App);

/// A dialog with Cancel and one primary `action`. Enter presses the focused
/// button (Cancel when it opens) and confirms when no focused control takes
/// it. The dialog closes first, then `on_action` runs, so it may open another
/// dialog or navigate. The title names the dialog for screen readers.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    message: SharedString,
    action: SharedString,
    on_action: impl Fn(&mut Window, &mut App) + 'static,
) -> DialogId {
    let on_action: Rc<Action> = Rc::new(on_action);
    window.open_dialog(cx, move |dialog, _, cx| {
        let run = {
            let on_action = on_action.clone();
            move |window: &mut Window, cx: &mut App| {
                window.close_dialog(cx);
                on_action(window, cx);
            }
        };
        let on_ok = run.clone();
        let footer = h_flex()
            .justify_end()
            .gap(px(spacing::SM))
            .child(
                Button::new("dialog-cancel")
                    .with_size(Size::Medium)
                    .min_w(px(size::TARGET_MIN))
                    .label(i18n::text("common.cancel"))
                    .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx)),
            )
            .child(controls::button(
                "dialog-action",
                action.clone(),
                State::Default,
                move |_, window, cx| run(window, cx),
                cx,
            ));
        dialog
            .title(title.clone())
            .child(div().child(message.clone()))
            .footer(footer)
            // Enter: close here, so the kit does not close a dialog the action opened.
            .on_ok(move |_, window, cx| {
                on_ok(window, cx);
                false
            })
    })
}
