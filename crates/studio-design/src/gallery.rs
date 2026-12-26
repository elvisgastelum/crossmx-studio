//! A window that shows every themed control in every state, in one grid: a
//! header row with the state names, then one row per control kind.

use gpui::{
    AppContext as _, ClickEvent, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, Role, SharedString, Size, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, size,
};
use gpui_kit::component::{
    ActiveTheme as _, h_flex,
    input::InputState,
    notification::Notification,
    select::{SearchableVec, SelectState},
    table::TableState,
    v_flex,
};

use crate::{
    controls::{self, BookTable, SelectItems, State},
    tokens::{border, spacing, typography},
};

const LABEL_WIDTH: f32 = 128.0;
const CELL_WIDTH: f32 = 288.0;
const PAGE_PADDING: f32 = spacing::XL;
/// Height of the gallery content, measured from the rendered grid.
const CONTENT_HEIGHT: f32 = 1374.0;

/// Name of the checked checkbox that sits below the Default checkbox.
pub const CHECKED_LABEL: &str = "Checkbox Default checked";
/// Name of the selected list row that sits below the Default list row.
pub const SELECTED_LABEL: &str = "List row Default selected";

/// The kinds of control in the gallery, one row each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Button,
    Field,
    Select,
    Checkbox,
    ListRow,
    Table,
    Tabs,
    Dialog,
    Notification,
    Progress,
    Card,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Button,
        Kind::Field,
        Kind::Select,
        Kind::Checkbox,
        Kind::ListRow,
        Kind::Table,
        Kind::Tabs,
        Kind::Dialog,
        Kind::Notification,
        Kind::Progress,
        Kind::Card,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Kind::Button => "Button",
            Kind::Field => "Field",
            Kind::Select => "Select",
            Kind::Checkbox => "Checkbox",
            Kind::ListRow => "List row",
            Kind::Table => "Table",
            Kind::Tabs => "Tabs",
            Kind::Dialog => "Dialog",
            Kind::Notification => "Notification",
            Kind::Progress => "Progress",
            Kind::Card => "Card",
        }
    }

    /// The role of the element named by [`cell_label`].
    pub const fn role(self) -> Role {
        match self {
            Kind::Button => Role::Button,
            Kind::Field => Role::TextInput,
            Kind::Select => Role::ComboBox,
            Kind::Checkbox => Role::CheckBox,
            Kind::ListRow => Role::ListItem,
            Kind::Table => Role::Table,
            Kind::Tabs => Role::Tab,
            Kind::Dialog => Role::Dialog,
            Kind::Notification => Role::Alert,
            Kind::Progress => Role::ProgressIndicator,
            Kind::Card => Role::Group,
        }
    }

    /// Whether the named element takes pointer input, so its target must be
    /// at least `tokens::size::TARGET_MIN` in both directions.
    pub const fn is_interactive(self) -> bool {
        matches!(
            self,
            Kind::Button | Kind::Field | Kind::Select | Kind::Checkbox | Kind::ListRow | Kind::Tabs
        )
    }
}

/// The words the Error look of `kind` shows next to its alert icon, when the
/// kit control cannot carry them itself.
pub const fn error_message(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Field => Some("Enter a name"),
        Kind::Select => Some("Choose a reader"),
        Kind::Checkbox => Some("Accept to continue"),
        Kind::ListRow => Some("Not on reader"),
        Kind::Table => Some("Could not load books"),
        Kind::Tabs => Some("Sync is unavailable"),
        Kind::Progress => Some("Transfer failed"),
        Kind::Card => Some("Something went wrong"),
        // The button and the dialog's action carry an alert icon in the
        // button; the notification is the kit's error notification.
        Kind::Button | Kind::Dialog | Kind::Notification => None,
    }
}

/// The accessible name of the control of `kind` in `state`; unique per cell.
pub fn cell_label(kind: Kind, state: State) -> String {
    format!("{} {}", kind.name(), state.name())
}

/// The name of the primary action button in the dialog preview of `state`.
pub fn dialog_action_label(state: State) -> String {
    format!("Remove {}", state.name())
}

/// The window size that holds the whole gallery.
pub fn window_size() -> Size<Pixels> {
    let width = 2.0 * PAGE_PADDING
        + LABEL_WIDTH
        + State::ALL.len() as f32 * (CELL_WIDTH + spacing::LG)
        + spacing::LG;
    size(px(width), px(CONTENT_HEIGHT + 2.0 * PAGE_PADDING))
}

pub struct Gallery {
    inputs: Vec<Entity<InputState>>,
    selects: Vec<Entity<SelectState<SelectItems>>>,
    tables: Vec<Entity<TableState<BookTable>>>,
    notifications: Vec<Entity<Notification>>,
    checked: [bool; 6],
    /// The second checkbox of the Default cell, checked at start.
    kept_checked: bool,
    tab: [usize; 6],
    progress: f32,
    activated: Option<SharedString>,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let items: Vec<SharedString> =
            vec!["Desk X4".into(), "Travel X4".into(), "Kitchen X3".into()];
        Self {
            inputs: State::ALL
                .iter()
                .map(|_| cx.new(|cx| InputState::new(window, cx).placeholder("Reader name")))
                .collect(),
            selects: State::ALL
                .iter()
                .map(|_| {
                    let items = items.clone();
                    cx.new(|cx| SelectState::new(SearchableVec::new(items), None, window, cx))
                })
                .collect(),
            tables: State::ALL
                .iter()
                .map(|_| controls::table_state(window, cx))
                .collect(),
            notifications: State::ALL
                .iter()
                .map(|state| controls::new_notification(notification_text(*state), *state, cx))
                .collect(),
            checked: [false; 6],
            // The Default cell also shows a checked box and a selected row,
            // so both looks are in the picture.
            kept_checked: true,
            tab: [0; 6],
            progress: 60.0,
            activated: None,
        }
    }

    /// The name of the button or list row activated last, by click or key.
    pub fn activated(&self) -> Option<&str> {
        self.activated.as_deref()
    }

    /// Sets the value, from 0 to 100, of every progress bar.
    pub fn set_progress(&mut self, value: f32, cx: &mut Context<Self>) {
        self.progress = value;
        cx.notify();
    }

    /// A click handler that records `name` as the last activated control.
    fn activating(
        name: SharedString,
    ) -> impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static {
        move |this, _, _, cx| {
            this.activated = Some(name.clone());
            cx.notify();
        }
    }

    fn cell(
        &mut self,
        kind: Kind,
        state: State,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let label = cell_label(kind, state);
        let id: SharedString = label.clone().into();
        let message = |kind| error_message(kind).unwrap_or_default();
        match kind {
            Kind::Button => {
                let on_click = cx.listener(Self::activating(id.clone()));
                controls::button(id, label, state, on_click, cx)
            }
            Kind::Field => controls::field(id, label, &self.inputs[ix], state, message(kind), cx),
            Kind::Select => {
                controls::select(id, label, &self.selects[ix], state, message(kind), cx)
            }
            Kind::Checkbox => {
                let live = controls::checkbox(
                    id,
                    label,
                    self.checked[ix],
                    state,
                    message(kind),
                    cx.listener(move |this, checked: &bool, _, cx| {
                        this.checked[ix] = *checked;
                        cx.notify();
                    }),
                    cx,
                );
                if state != State::Default {
                    return live;
                }
                let kept = controls::checkbox(
                    CHECKED_LABEL,
                    CHECKED_LABEL,
                    self.kept_checked,
                    State::Default,
                    "",
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.kept_checked = *checked;
                        cx.notify();
                    }),
                    cx,
                );
                v_flex()
                    .gap(px(spacing::XS))
                    .child(live)
                    .child(kept)
                    .into_any_element()
            }
            Kind::ListRow => {
                let on_click = cx.listener(Self::activating(id.clone()));
                let live = controls::list_row(
                    id,
                    label,
                    false,
                    state,
                    message(kind),
                    on_click,
                    window,
                    cx,
                );
                if state != State::Default {
                    return live;
                }
                let on_click = cx.listener(Self::activating(SELECTED_LABEL.into()));
                let selected = controls::list_row(
                    SELECTED_LABEL,
                    SELECTED_LABEL,
                    true,
                    State::Default,
                    "",
                    on_click,
                    window,
                    cx,
                );
                v_flex()
                    .w_full()
                    .gap(px(spacing::XS))
                    .child(live)
                    .child(selected)
                    .into_any_element()
            }
            Kind::Table => controls::table(id, label, &self.tables[ix], state, message(kind), cx),
            Kind::Tabs => controls::tabs(
                id,
                label,
                self.tab[ix],
                state,
                message(kind),
                cx.listener(move |this, selected: &usize, _, cx| {
                    this.tab[ix] = *selected;
                    cx.notify();
                }),
                cx,
            ),
            Kind::Dialog => controls::dialog_preview(
                id,
                label,
                "Remove book?",
                "The book stays on the computer.",
                dialog_action_label(state),
                state,
                cx,
            ),
            Kind::Notification => controls::notification(id, label, &self.notifications[ix]),
            Kind::Progress => {
                controls::progress(id, label, self.progress, state, message(kind), cx)
            }
            Kind::Card => controls::card(id, label, "Desk X4, 12 books", state, message(kind), cx),
        }
    }
}

fn notification_text(state: State) -> &'static str {
    if state == State::Error {
        "Transfer failed"
    } else {
        "Transfer finished"
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = controls::palette(cx);
        let heading = typography::BODY_MEDIUM;
        let font = cx.theme().font_family.clone();
        let header = h_flex()
            .gap(px(spacing::LG))
            .child(div().w(px(LABEL_WIDTH)).flex_none())
            .children(State::ALL.iter().map(|state| {
                div()
                    .w(px(CELL_WIDTH))
                    .flex_none()
                    .px(px(spacing::SM))
                    .text_color(p.text_secondary.hsla())
                    .font_weight(heading.weight)
                    .child(state.name())
            }));
        let rows: Vec<_> = Kind::ALL
            .iter()
            .map(|kind| {
                let cells: Vec<_> = State::ALL
                    .iter()
                    .enumerate()
                    .map(|(ix, state)| {
                        v_flex()
                            .id(SharedString::from(format!(
                                "cell {}",
                                cell_label(*kind, *state)
                            )))
                            .w(px(CELL_WIDTH))
                            .flex_none()
                            .items_start()
                            .p(px(spacing::SM))
                            .child(self.cell(*kind, *state, ix, window, cx))
                    })
                    .collect();
                h_flex()
                    .gap(px(spacing::LG))
                    .items_start()
                    .pt(px(spacing::SM))
                    .border_t(px(border::HAIRLINE))
                    .border_color(p.divider.hsla())
                    .child(
                        div()
                            .w(px(LABEL_WIDTH))
                            .flex_none()
                            .py(px(spacing::SM))
                            .font_weight(heading.weight)
                            .child(kind.name()),
                    )
                    .children(cells)
            })
            .collect();
        div()
            .id("gallery")
            .size_full()
            .overflow_scroll()
            .bg(p.background.hsla())
            .text_color(p.text.hsla())
            .font_family(font)
            .text_size(px(typography::BODY.size))
            .p(px(PAGE_PADDING))
            .child(
                v_flex()
                    .flex_none()
                    .gap(px(spacing::SM))
                    .child(header)
                    .children(rows),
            )
    }
}
