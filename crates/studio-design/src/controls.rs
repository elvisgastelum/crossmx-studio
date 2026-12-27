//! Themed controls on top of the gpui-kit components.
//!
//! Every control has a pointer target of at least `tokens::size::TARGET_MIN`,
//! a normal height of `tokens::size::CONTROL_HEIGHT`, a role and an accessible
//! name. Status never rests on colour alone: errors carry an alert icon and
//! words, a selected row carries a check mark, a progress bar carries its value
//! as text.
//!
//! A [`State`] pins a look for the gallery. The rule for every control:
//!
//! - A state the control does not have renders its default look.
//! - Forced Hover and Pressed use exactly the theme colours the kit uses for
//!   that control's live hover and active look (for the button
//!   `button_primary_hover` and `button_primary_active`, for the list row
//!   `list_hover`), never invented ones. The checkbox and the list row have no
//!   pressed look in the kit, so their Pressed is the Default look.
//! - Disabled and Error are also the real states screens use.

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Div, ElementId, Entity, InteractiveElement as _,
    IntoElement, ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement as _,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::{
    TestSupportExt as _,
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, Size, WindowExt as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        dialog::DialogId,
        h_flex,
        input::{Input, InputState},
        list::ListItem,
        notification::Notification,
        progress::Progress,
        select::{Select, SelectState},
        tab::{Tab, TabBar},
        table::{Column, DataTable, TableDelegate, TableState},
        v_flex,
    },
};

use crate::{
    theme::{Appearance, Palette},
    tokens::{border, radius, size, spacing, typography},
};

/// Width of the focus ring band, as the kit draws it.
const RING_WIDTH: f32 = 3.0;
/// Alpha of the focus ring colour, as the kit draws it.
const RING_ALPHA: f32 = 0.5;
/// Height of the table preview: header and three rows.
const TABLE_HEIGHT: f32 = 4.0 * size::CONTROL_HEIGHT + 2.0 * border::HAIRLINE;

/// A look a control can be pinned to. `Default` is the live control that reacts
/// to the pointer and the keyboard; the other values pin a look for the
/// gallery. `Disabled` and `Error` are also the real states screens use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Default,
    Hover,
    Focus,
    Pressed,
    Disabled,
    Error,
}

impl State {
    pub const ALL: [State; 6] = [
        State::Default,
        State::Hover,
        State::Focus,
        State::Pressed,
        State::Disabled,
        State::Error,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            State::Default => "Default",
            State::Hover => "Hover",
            State::Focus => "Focus",
            State::Pressed => "Pressed",
            State::Disabled => "Disabled",
            State::Error => "Error",
        }
    }
}

/// The CrossMX palette that matches the kit theme now in use.
pub fn palette(cx: &App) -> &'static Palette {
    if cx.theme().mode.is_dark() {
        Appearance::Dark.palette()
    } else {
        Appearance::Light.palette()
    }
}

/// Draws the focus ring around `child`: a 3 px band outside its edge in the
/// theme ring colour at 50 % alpha, as the kit draws it. `radius` is the
/// child's corner radius; the ring grows it by the band width. The band
/// overflows the wrapper, so leave room around it and do not clip.
pub fn focus_ring(child: impl IntoElement, radius: Pixels, cx: &App) -> Div {
    let band = px(RING_WIDTH);
    div().relative().child(child).child(
        div()
            .absolute()
            .top(-band)
            .left(-band)
            .right(-band)
            .bottom(-band)
            .border(band)
            .border_color(cx.theme().ring.alpha(RING_ALPHA))
            .rounded(radius + band),
    )
}

/// Danger-coloured text with a leading alert icon, so an error is never shown
/// by colour alone. It is a label node named by its own text. Its element id
/// is `error`, so two errors need parents with different ids.
pub fn error_text(message: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let danger = cx.theme().danger;
    let message = message.into();
    h_flex()
        .id("error")
        .role(Role::Label)
        .test_support()
        .aria_label(message.clone())
        .gap(px(spacing::XS))
        .items_center()
        .text_color(danger)
        .child(
            Icon::new(IconName::TriangleAlert)
                .size(px(size::ICON))
                .flex_none()
                .text_color(danger),
        )
        .child(message)
}

fn theme_radius(cx: &App) -> Pixels {
    cx.theme().radius
}

fn ringed(child: impl IntoElement, state: State, radius: Pixels, cx: &App) -> AnyElement {
    if state == State::Focus {
        focus_ring(child, radius, cx).into_any_element()
    } else {
        child.into_any_element()
    }
}

/// A primary button named `label`. Error is the danger variant plus an alert
/// icon. `on_click` runs on a pointer click and on Enter or Space when the
/// button has focus; a disabled button never runs it.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    state: State,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let button = Button::new(id)
        .primary()
        .with_size(Size::Medium)
        .min_w(px(size::TARGET_MIN))
        .label(label)
        .on_click(on_click);
    let button = match state {
        State::Hover => button.bg(theme.button_primary_hover),
        State::Pressed => button.bg(theme.button_primary_active),
        State::Focus => button.border_color(theme.ring),
        State::Disabled => button.disabled(true),
        State::Error => button.danger().icon(IconName::TriangleAlert),
        State::Default => button,
    };
    ringed(button, state, theme_radius(cx), cx)
}

/// A text field with its visible `label` above and the same text as its
/// accessible name. Error is a danger border and `error` below it. The kit
/// input has no accessible description, so the error is a separate label node.
pub fn field(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    input: &Entity<InputState>,
    state: State,
    error: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let label = label.into();
    let control = Input::new(input)
        .id(id)
        .aria_label(label.clone())
        .with_size(Size::Medium)
        .disabled(state == State::Disabled)
        .when(state == State::Focus, |this| this.border_color(theme.ring))
        .when(state == State::Error, |this| {
            this.border_color(theme.danger)
        });
    v_flex()
        .w_full()
        .gap(px(spacing::XS))
        .child(label)
        .child(ringed(control, state, theme_radius(cx), cx))
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}

/// The items of a [`select`].
pub type SelectItems = gpui_kit::component::select::SearchableVec<SharedString>;

/// A drop-down over a few items, labelled like [`field`]; its error is a
/// separate label node for the same reason.
pub fn select(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    select: &Entity<SelectState<SelectItems>>,
    state: State,
    error: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let label = label.into();
    let control = Select::new(select)
        .id(id)
        .accessibility_label(label.clone())
        .with_size(Size::Medium)
        .disabled(state == State::Disabled)
        .when(state == State::Focus, |this| this.border_color(theme.ring))
        .when(state == State::Error, |this| {
            this.border_color(theme.danger)
        });
    v_flex()
        .w_full()
        .gap(px(spacing::XS))
        .child(label)
        .child(ringed(control, state, theme_radius(cx), cx))
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}

/// A checkbox with its label. The whole row is the pointer target. Error adds
/// `error` below it.
pub fn checkbox(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    state: State,
    error: impl Into<SharedString>,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let control = Checkbox::new(id)
        .label(label.into())
        .checked(checked)
        .disabled(state == State::Disabled)
        .on_change(on_change)
        .min_h(px(size::CONTROL_HEIGHT))
        .min_w(px(size::TARGET_MIN))
        .items_center();
    v_flex()
        .gap(px(spacing::XS))
        .child(ringed(control, state, theme_radius(cx) * 0.5, cx))
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}

/// A focusable list row named `label`. Selected rows carry a check mark.
/// Hover uses the kit's list hover colour; Error shows `error` on the right.
/// The row has no pressed look. `on_click` runs on a pointer click and on
/// Enter or Space when the row has focus; a disabled row never runs it. The
/// live keyboard focus draws [`focus_ring`].
// Same argument order as the other controls, plus the click handler and window.
#[allow(clippy::too_many_arguments)]
pub fn list_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    state: State,
    error: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = id.into();
    let label = label.into();
    let handle = window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle().tab_stop(true))
        .read(cx)
        .clone();
    let focus_visible = handle.is_focused(window) && window.last_input_was_keyboard();
    let theme = cx.theme();
    let radius = theme_radius(cx);
    let item = ListItem::new("item")
        .h(px(size::CONTROL_HEIGHT))
        .rounded(radius)
        .disabled(state == State::Disabled)
        .when(state == State::Hover, |this| this.bg(theme.list_hover))
        .selected(selected)
        .confirmed(selected)
        .check_icon(IconName::Check)
        .child(
            h_flex()
                .justify_between()
                .gap(px(spacing::SM))
                .child(label.clone())
                .when(state == State::Error, |this| {
                    this.child(error_text(error, cx))
                }),
        );
    let row = div()
        .id(id)
        .role(Role::ListItem)
        .test_support()
        .track_focus(&handle)
        .aria_label(label)
        .aria_selected(selected)
        .w_full()
        .h(px(size::CONTROL_HEIGHT))
        .rounded(radius)
        .when(state != State::Disabled, |this| this.on_click(on_click))
        .child(item);
    if state == State::Focus || focus_visible {
        focus_ring(row, radius, cx).into_any_element()
    } else {
        row.into_any_element()
    }
}

/// The books a [`table`] shows: Book, Author and Status, with status in words.
pub struct BookTable;

const BOOKS: [[&str; 3]; 3] = [
    ["The Hobbit", "J. R. R. Tolkien", "On reader"],
    ["Dune", "Frank Herbert", "Queued"],
    ["Emma", "Jane Austen", "Not sent"],
];
/// Book, Author and Status widths; they fill the 272 px cell.
const WIDTHS: [f32; 3] = [76.0, 112.0, 84.0];
const COLUMNS: [(&str, &str); 3] = [("book", "Book"), ("author", "Author"), ("status", "Status")];

impl TableDelegate for BookTable {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        BOOKS.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let (key, name) = COLUMNS[col_ix];
        Column::new(key, name).width(px(WIDTHS[col_ix]))
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        _: &mut gpui::Context<TableState<Self>>,
    ) -> impl IntoElement {
        BOOKS[row_ix][col_ix]
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        Some(BOOKS[row_ix][col_ix].into())
    }
}

/// The state behind one [`table`].
pub fn table_state(window: &mut Window, cx: &mut App) -> Entity<TableState<BookTable>> {
    cx.new(|cx| {
        TableState::new(BookTable, window, cx)
            .row_selectable(false)
            .col_selectable(false)
            .cell_selectable(false)
            .col_movable(false)
            .col_resizable(false)
            .sortable(false)
    })
}

/// A small table named `label`. Error adds `error` below it.
pub fn table(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    table: &Entity<TableState<BookTable>>,
    state: State,
    error: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let control = div().id(id).w_full().h(px(TABLE_HEIGHT)).child(
        DataTable::new(table)
            .accessibility_label(label)
            .bordered(true),
    );
    v_flex()
        .w_full()
        .gap(px(spacing::XS))
        .child(ringed(control, state, theme_radius(cx), cx))
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}

/// Three tabs; the first is named `label`. Disabled disables the last one,
/// Error adds `error` below the bar.
pub fn tabs(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: usize,
    state: State,
    error: impl Into<SharedString>,
    on_select: impl Fn(&usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let bar = TabBar::new(id)
        .with_size(Size::Medium)
        .selected_index(selected)
        .on_click(on_select)
        .child(Tab::new().label(label))
        .child(Tab::new().label("Sync"))
        .child(
            Tab::new()
                .label("Settings")
                .disabled(state == State::Disabled),
        );
    v_flex()
        .gap(px(spacing::XS))
        .child(ringed(bar, state, theme_radius(cx), cx))
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}

/// The body and footer of a dialog, shared by [`open_dialog`] and the gallery
/// preview.
pub struct DialogParts {
    pub body: AnyElement,
    pub footer: AnyElement,
}

fn close_dialog(_: &ClickEvent, window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
}

/// Body text and a footer with Cancel and the primary `action`. `state`
/// applies to the primary action; both buttons close the open dialog.
pub fn dialog_content(
    message: impl Into<SharedString>,
    action: impl Into<SharedString>,
    state: State,
    cx: &App,
) -> DialogParts {
    let body = div().child(message.into()).into_any_element();
    let footer = h_flex()
        .justify_end()
        .gap(px(spacing::SM))
        .child(
            Button::new("cancel")
                .with_size(Size::Medium)
                .min_w(px(size::TARGET_MIN))
                .label("Cancel")
                .on_click(close_dialog),
        )
        .child(button("action", action, state, close_dialog, cx))
        .into_any_element();
    DialogParts { body, footer }
}

/// A dialog laid out inline, named `label`. The kit dialog renders only in the
/// window's dialog layer, so the gallery shows this preview of its content.
pub fn dialog_preview(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    action: impl Into<SharedString>,
    state: State,
    cx: &App,
) -> AnyElement {
    let p = palette(cx);
    let parts = dialog_content(message, action, state, cx);
    let title_style = typography::TITLE;
    div()
        .id(id)
        .role(Role::Dialog)
        .test_support()
        .aria_label(label)
        .w_full()
        .flex()
        .flex_col()
        .gap(px(spacing::MD))
        .p(px(spacing::LG))
        .bg(p.surface.hsla())
        .border(px(border::HAIRLINE))
        .border_color(p.control_border.hsla())
        .rounded(px(radius::LG))
        .child(
            div()
                .text_size(px(title_style.size))
                .line_height(px(title_style.line_height))
                .font_weight(title_style.weight)
                .child(title.into()),
        )
        .child(parts.body)
        .child(parts.footer)
        .into_any_element()
}

/// Opens a themed kit dialog in the window's dialog layer. The title names it.
pub fn open_dialog(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
    action: impl Into<SharedString>,
) -> DialogId {
    let (title, message, action) = (title.into(), message.into(), action.into());
    window.open_dialog(cx, move |dialog, _, cx| {
        let parts = dialog_content(message.clone(), action.clone(), State::Default, cx);
        dialog
            .title(title.clone())
            .child(parts.body)
            .footer(parts.footer)
    })
}

/// A kit notification for the gallery: info, or the error kind for Error. It
/// stays on screen and has no close button.
pub fn new_notification(
    message: impl Into<SharedString>,
    state: State,
    cx: &mut App,
) -> Entity<Notification> {
    let message = message.into();
    let notification = if state == State::Error {
        Notification::error(message)
    } else {
        Notification::info(message)
    };
    cx.new(|_| notification.autohide(false).closable(false))
}

/// A notification entity laid out inline and named `label`. The kit gives the
/// alert no name of its own, so it sits in a named alert node.
pub fn notification(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    notification: &Entity<Notification>,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::Alert)
        .test_support()
        .aria_label(label)
        .w_full()
        .child(notification.clone())
        .into_any_element()
}

/// A progress bar named `label`, with its value as text. Error draws the bar
/// in the danger colour and adds `error`.
pub fn progress(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    value: f32,
    state: State,
    error: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let label = label.into();
    let theme = cx.theme();
    v_flex()
        .w_full()
        .gap(px(spacing::XS))
        .child(
            h_flex()
                .justify_between()
                .child(label.clone())
                .child(format!("{value:.0} %")),
        )
        .child(
            Progress::new(id)
                .value(value)
                .accessibility_label(label)
                .w_full()
                .color(if state == State::Error {
                    theme.danger
                } else {
                    theme.primary
                }),
        )
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}

/// A surface with a hairline border, `title` and `body`; a group named
/// `title`. Error turns the border danger-coloured and adds `error`.
pub fn card(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    body: impl IntoElement,
    state: State,
    error: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let p = palette(cx);
    let title = title.into();
    let title_style = typography::TITLE;
    let edge = if state == State::Error {
        cx.theme().danger
    } else {
        p.control_border.hsla()
    };
    div()
        .id(id)
        .role(Role::Group)
        .test_support()
        .aria_label(title.clone())
        .w_full()
        .flex()
        .flex_col()
        .gap(px(spacing::SM))
        .p(px(spacing::LG))
        .bg(p.surface.hsla())
        .border(px(border::HAIRLINE))
        .border_color(edge)
        .rounded(px(radius::LG))
        .child(
            div()
                .text_size(px(title_style.size))
                .line_height(px(title_style.line_height))
                .font_weight(title_style.weight)
                .child(title),
        )
        .child(body)
        .when(state == State::Error, |this| {
            this.child(error_text(error, cx))
        })
        .into_any_element()
}
