//! The connect screen: the readers found on the network, one card each, and
//! "add by address". Its work runs in `services::connection`; its words are in
//! `locales/connect/`.

use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use gpui_kit::{
    TestSupportExt as _,
    component::{Icon, IconName, input::InputState, scroll::ScrollableElement as _, v_flex},
};
use studio_design::{
    controls::{self, State},
    tokens::{size, spacing, typography},
};
use studio_protocol::discovery::Reader;
use studio_protocol::status::{Board, Support};

use crate::i18n;
use crate::runtime::{Handle, Work};
use crate::screens::{StateKind, StateText};
use crate::services::connection::{self, Check, Problem, Signal};
use crate::services::operations::{OperationInfo, ReaderId};
use crate::shell::states;

pub const READY: bool = true;

/// Widest the content gets, so lines stay readable.
const CONTENT_WIDTH: f32 = 640.0;
/// Height of a shared state view inside the scrolling content.
const STATE_HEIGHT: f32 = 240.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Searching,
    Done,
}

enum Link {
    Found,
    Checking,
    Connected,
    Transferring(String),
    Failed(Problem),
}

struct Card {
    reader: Reader,
    id: ReaderId,
    link: Link,
    /// The status request in flight, if any.
    check: Option<Work>,
    /// Checks in a row that ended as busy.
    unanswered: u8,
    /// Follows the reader's gate, to show transfers.
    _watch: Option<Work>,
}

pub struct ConnectScreen {
    phase: Phase,
    cards: Vec<Card>,
    search_problem: Option<Problem>,
    address: Entity<InputState>,
    add_problem: Option<Problem>,
    adding: bool,
    search: Option<Work>,
    add: Option<Work>,
    /// Repaints when any reader starts or ends an operation, since Search
    /// again and Add wait for every reader.
    _busy_watch: Option<Work>,
    /// Asks the chosen reader for its status on a timer, so a reader that
    /// goes away shows it, and one that comes back connects again.
    _poll: Option<Work>,
}

/// How often the screen looks whether any reader is busy.
const BUSY_EVERY: Duration = Duration::from_millis(500);
/// Polls stop after this many busy answers in a row, until a check by the
/// user gets an answer. A reader busy with a transfer from elsewhere accepts
/// each poll but answers none, and it queues at most 4 connections; a fifth
/// would fail as if the reader were gone. Meanwhile the card stays busy, even
/// if the reader then leaves.
const MAX_UNANSWERED: u8 = 3;

pub fn new(window: &mut Window, cx: &mut App) -> Entity<ConnectScreen> {
    let placeholder = i18n::text("connect.add.placeholder");
    let address = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
    cx.new(|cx| {
        let mut screen = ConnectScreen {
            phase: Phase::Done,
            cards: Vec::new(),
            search_problem: None,
            address,
            add_problem: None,
            adding: false,
            search: None,
            add: None,
            _busy_watch: None,
            _poll: None,
        };
        // A reader answers nothing during a transfer, so a search would
        // drop it: keep its card and search later.
        if connection::busy(cx) {
            if let Some(selected) = connection::selected(cx) {
                let gate = connection::gates(cx).gate(&selected.id);
                let link = match connection::transfer(&gate) {
                    Some(running) => Link::Transferring(running.label),
                    None => Link::Found,
                };
                let card = screen.card(selected.reader, selected.id, cx);
                screen.cards.push(Card { link, ..card });
            }
        } else {
            screen.start_search(cx);
        }
        screen._busy_watch = screen.watch_busy(cx);
        screen._poll = screen.poll_selected(cx);
        screen
    })
}

pub fn state(kind: StateKind) -> StateText {
    StateText::keys("connect", kind)
}

/// The runtime for network work. Without one, nothing is asked.
fn runtime(cx: &App) -> Option<Handle> {
    cx.try_global::<Handle>().cloned()
}

impl ConnectScreen {
    /// Adds the readers a search found.
    pub fn show_found(&mut self, readers: Vec<Reader>, cx: &mut Context<Self>) {
        self.phase = Phase::Done;
        for reader in readers {
            self.upsert(reader, cx);
        }
        cx.notify();
    }

    fn start_search(&mut self, cx: &mut Context<Self>) {
        let Some(runtime) = runtime(cx) else {
            return;
        };
        if connection::busy(cx) {
            return;
        }
        self.search_problem = None;
        self.search = None;
        self.cards.clear();
        self.phase = Phase::Searching;
        let options = connection::options(cx);
        self.search = Some(runtime.run_for(
            cx,
            move |sender| async move {
                let _ = sender.send(connection::search(&options).await);
            },
            |this, result, cx| match result {
                Ok(readers) => this.show_found(readers, cx),
                Err(problem) => {
                    this.phase = Phase::Done;
                    this.search_problem = Some(problem);
                    cx.notify();
                }
            },
        ));
        cx.notify();
    }

    fn watch_busy(&self, cx: &mut Context<Self>) -> Option<Work> {
        let runtime = runtime(cx)?;
        let gates = connection::gates(cx);
        Some(runtime.run_for(
            cx,
            move |sender| async move {
                let mut was = None;
                loop {
                    let now = !gates.running().is_empty();
                    if was != Some(now) {
                        was = Some(now);
                        if sender.send(()).is_err() {
                            break;
                        }
                    }
                    tokio::time::sleep(BUSY_EVERY).await;
                }
            },
            |_, (), cx| cx.notify(),
        ))
    }

    fn poll_selected(&self, cx: &mut Context<Self>) -> Option<Work> {
        let runtime = runtime(cx)?;
        let every = connection::options(cx).poll_every;
        Some(runtime.run_for(
            cx,
            move |sender| async move {
                loop {
                    tokio::time::sleep(every).await;
                    if sender.send(()).is_err() {
                        break;
                    }
                }
            },
            |this, (), cx| this.poll(cx),
        ))
    }

    /// Checks the chosen reader without showing "Checking…", so its card
    /// keeps the last state until the answer comes.
    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = connection::selected(cx) else {
            return;
        };
        // A reader answers nothing else while an operation runs. A transfer
        // shows on the card, and the gate watch checks again when it ends.
        let gate = connection::gates(cx).gate(&selected.id);
        if gate.snapshot().running.is_some() {
            return;
        }
        let Some(card) = self.card_mut(&selected.id) else {
            return;
        };
        if card.check.is_some()
            || card.unanswered >= MAX_UNANSWERED
            || matches!(card.link, Link::Transferring(_))
        {
            return;
        }
        self.ask(&selected.id, false, cx);
    }

    fn stop_search(&mut self, cx: &mut Context<Self>) {
        self.search = None;
        self.phase = Phase::Done;
        cx.notify();
    }

    /// Adds a card, or gives the card of the same reader its new status.
    fn upsert(&mut self, mut reader: Reader, cx: &mut Context<Self>) {
        let id = connection::reader_id(&reader);
        // Another reader's old card at this address is out of date.
        self.cards
            .retain(|card| card.id == id || card.reader.http != reader.http);
        match self.card_mut(&id) {
            Some(card) => {
                // A typed address knows less than discovery did.
                let old = &card.reader;
                if reader.hostname.is_none() {
                    reader.hostname.clone_from(&old.hostname);
                }
                reader.ws_port = reader.ws_port.or(old.ws_port);
                // How it was found only holds at the same address.
                if old.http == reader.http {
                    reader.sources.extend(old.sources.iter().copied());
                    reader.sources.sort();
                    reader.sources.dedup();
                }
                card.reader = reader.clone();
                if !matches!(card.link, Link::Transferring(_)) {
                    card.check = None;
                    card.link = Link::Found;
                    card.unanswered = 0;
                }
            }
            None => {
                let card = self.card(reader.clone(), id, cx);
                self.cards.push(card);
            }
        }
        connection::refresh_selected(&reader, cx);
    }

    fn card(&self, reader: Reader, id: ReaderId, cx: &mut Context<Self>) -> Card {
        let watch = runtime(cx).map(|runtime| {
            let gate = connection::gates(cx).gate(&id);
            let mut changes = gate.subscribe();
            let id = id.clone();
            runtime.run_for(
                cx,
                move |sender| async move {
                    loop {
                        if sender.send(connection::transfer(&gate)).is_err()
                            || changes.changed().await.is_err()
                        {
                            break;
                        }
                    }
                },
                move |this: &mut Self, running, cx| this.transfer_changed(&id, running, cx),
            )
        });
        Card {
            reader,
            id,
            link: Link::Found,
            check: None,
            unanswered: 0,
            _watch: watch,
        }
    }

    fn card_mut(&mut self, id: &ReaderId) -> Option<&mut Card> {
        self.cards.iter_mut().find(|card| card.id == *id)
    }

    /// A running transfer is the live signal. Once it ends, the status is
    /// asked again.
    fn transfer_changed(
        &mut self,
        id: &ReaderId,
        running: Option<OperationInfo>,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.card_mut(id) else {
            return;
        };
        match running {
            Some(running) => {
                card.check = None;
                card.link = Link::Transferring(running.label);
                cx.notify();
            }
            None if matches!(card.link, Link::Transferring(_)) => self.check(id, cx),
            None => {}
        }
    }

    fn manage(&mut self, id: &ReaderId, cx: &mut Context<Self>) {
        let Some(card) = self.card_mut(id) else {
            return;
        };
        connection::select(&card.reader, cx);
        self.check(id, cx);
        cx.notify();
    }

    fn check(&mut self, id: &ReaderId, cx: &mut Context<Self>) {
        self.ask(id, true, cx);
    }

    /// Asks the reader for its status. `show` shows "Checking…" meanwhile.
    fn ask(&mut self, id: &ReaderId, show: bool, cx: &mut Context<Self>) {
        let Some(runtime) = runtime(cx) else {
            return;
        };
        let options = connection::options(cx).client;
        let gate = connection::gates(cx).gate(id);
        let Some(card) = self.card_mut(id) else {
            return;
        };
        cx.notify();
        if let Some(running) = connection::transfer(&gate) {
            card.check = None;
            card.link = Link::Transferring(running.label);
            return;
        }
        if show {
            card.link = Link::Checking;
        }
        let reader = card.reader.clone();
        let id = id.clone();
        card.check = Some(runtime.run_for(
            cx,
            move |sender| async move {
                let _ = sender.send(connection::check(&reader, &gate, &options).await);
            },
            move |this: &mut Self, result, cx| this.checked(&id, result, cx),
        ));
    }

    fn checked(&mut self, id: &ReaderId, result: Check, cx: &mut Context<Self>) {
        let running = connection::transfer(&connection::gates(cx).gate(id));
        let Some(card) = self.card_mut(id) else {
            return;
        };
        // No check runs any more, so the next poll may start.
        card.check = None;
        cx.notify();
        if let Some(running) = running {
            card.link = Link::Transferring(running.label);
            return;
        }
        card.unanswered = match result {
            Check::Failed(Problem::Busy) => card.unanswered.saturating_add(1),
            _ => 0,
        };
        match result {
            // Another reader took this address: its card replaces this one.
            Check::Answered(now) if connection::reader_id(&now) != *id => {
                // Only the address and status belong to the new reader.
                let now = Reader {
                    hostname: None,
                    ws_port: None,
                    sources: Vec::new(),
                    ..*now
                };
                connection::forget_selected(id, cx);
                self.upsert(now, cx);
            }
            Check::Answered(now) => {
                card.reader = *now;
                card.link = Link::Connected;
            }
            // It ended before this result arrived.
            Check::Transferring(_) => self.check(id, cx),
            Check::Failed(problem) => card.link = Link::Failed(problem),
        }
    }

    fn add_by_address(&mut self, cx: &mut Context<Self>) {
        let Some(runtime) = runtime(cx) else {
            return;
        };
        if self.adding || connection::busy(cx) {
            return;
        }
        let text = self.address.read(cx).value();
        let options = connection::options(cx);
        self.add_problem = None;
        self.adding = true;
        self.add = Some(runtime.run_for(
            cx,
            move |sender| async move {
                let _ = sender.send(connection::add(&text, &options).await);
            },
            |this, result, cx| {
                this.adding = false;
                match result {
                    Ok(reader) => this.upsert(reader, cx),
                    Err(problem) => this.add_problem = Some(problem),
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn notices(&self, cx: &App) -> Vec<AnyElement> {
        let mut notices = vec![notice(
            "connect-notice-no-login",
            "connect.notices.no_login",
            cx,
        )];
        if self
            .cards
            .iter()
            .any(|card| connection::on_hotspot(&card.reader))
        {
            notices.push(notice(
                "connect-notice-hotspot",
                "connect.notices.hotspot",
                cx,
            ));
        }
        let selected = connection::selected(cx);
        let chosen = selected.is_some_and(|sel| self.cards.iter().any(|card| card.id == sel.id));
        if self.cards.len() > 1 && !chosen {
            let key = if self.cards.len() == 2 {
                "connect.notices.two_readers"
            } else {
                "connect.notices.several_readers"
            };
            notices.push(notice("connect-notice-readers", key, cx));
        }
        notices
    }

    /// The shared view shown while there is no card.
    fn state_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let search_again = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.start_search(cx));
        };
        let view = if self.phase == Phase::Searching {
            let this = cx.weak_entity();
            states::view(
                "connect",
                StateKind::Loading,
                &state(StateKind::Loading),
                move |_, cx| {
                    let _ = this.update(cx, |this, cx| this.stop_search(cx));
                },
                cx,
            )
        } else if let Some(problem) = self.search_problem {
            let key = problem.key();
            let text = StateText {
                message: format!("connect.problems.{key}.message"),
                next_step: format!("connect.problems.{key}.next_step"),
            };
            states::view("connect", StateKind::Error, &text, search_again, cx)
        } else {
            states::view(
                "connect",
                StateKind::Empty,
                &state(StateKind::Empty),
                search_again,
                cx,
            )
        };
        div()
            .w_full()
            .h(px(STATE_HEIGHT))
            .flex_none()
            .child(view)
            .into_any_element()
    }

    fn card_view(&self, i: usize, card: &Card, cx: &mut Context<Self>) -> AnyElement {
        let reader = &card.reader;
        let prefix = format!("connect-reader-{i}");
        let model = match reader.board() {
            Board::X3 => i18n::text("connect.board.x3"),
            Board::X4 => i18n::text("connect.board.x4"),
            Board::X4Pro => i18n::text("connect.board.x4_pro"),
            Board::Other(name) => name.into(),
            Board::Unknown => i18n::text("connect.card.unknown_model"),
        };
        let firmware = match &reader.status.version {
            Some(version) => version.clone().into(),
            None => i18n::text("connect.card.unknown_version"),
        };
        let connection_text = match &card.link {
            Link::Found if connection::on_hotspot(reader) => {
                Some(i18n::text("connect.connection.found_hotspot"))
            }
            Link::Found => Some(i18n::text("connect.connection.found")),
            Link::Checking => Some(i18n::text("connect.connection.checking")),
            Link::Connected => Some(i18n::text("connect.connection.connected")),
            Link::Transferring(label) => Some(
                format!(
                    "{}: {}",
                    i18n::text("connect.connection.transferring"),
                    label
                )
                .into(),
            ),
            Link::Failed(_) => None,
        };
        let signal = i18n::text(match connection::signal(reader) {
            Signal::Strong => "connect.signal.strong",
            Signal::Good => "connect.signal.good",
            Signal::Weak => "connect.signal.weak",
            Signal::Unknown => "connect.signal.unknown",
        });

        let mut body = v_flex()
            .w_full()
            .gap(px(spacing::SM))
            .child(row(format!("{prefix}-model"), "connect.card.model", model))
            .child(row(
                format!("{prefix}-firmware"),
                "connect.card.firmware",
                firmware,
            ));
        if let Some(value) = connection_text {
            body = body.child(row(
                format!("{prefix}-connection"),
                "connect.card.connection",
                value,
            ));
        }
        body = body.child(row(
            format!("{prefix}-signal"),
            "connect.card.signal",
            signal,
        ));
        if reader.support() == Support::FilesOnly {
            let text = i18n::text("connect.card.untested");
            body = body.child(
                div()
                    .id(SharedString::from(format!("{prefix}-untested")))
                    .role(Role::Label)
                    .test_support()
                    .aria_label(text.clone())
                    .child(text),
            );
        }
        if let Link::Failed(problem) = card.link {
            let key = problem.key();
            let id = card.id.clone();
            body = body
                .child(alert(
                    format!("{prefix}-problem"),
                    &format!("connect.problems.{key}.message"),
                    cx,
                ))
                .child(div().child(controls::button(
                    SharedString::from(format!("{prefix}-retry")),
                    i18n::text(&format!("connect.problems.{key}.next_step")),
                    State::Default,
                    cx.listener(move |this, _, _, cx| this.check(&id, cx)),
                    cx,
                )));
        }
        let managing = connection::selected(cx).is_some_and(|sel| sel.id == card.id);
        let label = i18n::text(if managing {
            "connect.actions.managing"
        } else {
            "connect.actions.manage"
        });
        let id = card.id.clone();
        body = body.child(div().child(controls::button(
            SharedString::from(format!("{prefix}-manage")),
            label,
            State::Default,
            cx.listener(move |this, _, _, cx| this.manage(&id, cx)),
            cx,
        )));
        controls::card(
            SharedString::from(prefix),
            connection::name(reader),
            body,
            State::Default,
            "",
            cx,
        )
    }

    fn add_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let title = typography::TITLE;
        let (label, state) = if self.adding {
            ("connect.add.adding", State::Disabled)
        } else if connection::busy(cx) {
            ("connect.add.button", State::Disabled)
        } else {
            ("connect.add.button", State::Default)
        };
        let mut section = v_flex()
            .w_full()
            .gap(px(spacing::SM))
            .child(
                div()
                    .text_size(px(title.size))
                    .line_height(px(title.line_height))
                    .font_weight(title.weight)
                    .child(i18n::text("connect.add.title")),
            )
            .child(controls::field(
                "connect-address",
                i18n::text("connect.add.label"),
                &self.address,
                State::Default,
                "",
                cx,
            ))
            .child(
                div()
                    .text_color(controls::palette(cx).text_muted.hsla())
                    .child(i18n::text("connect.add.hint")),
            );
        if let Some(problem) = self.add_problem {
            section = section.child(alert(
                "connect-add-problem".into(),
                &format!("connect.problems.{}.message", problem.key()),
                cx,
            ));
        }
        section
            .child(div().child(controls::button(
                "connect-add",
                i18n::text(label),
                state,
                cx.listener(|this, _, _, cx| this.add_by_address(cx)),
                cx,
            )))
            .into_any_element()
    }
}

fn notice(id: &'static str, key: &str, cx: &App) -> AnyElement {
    let text = i18n::text(key);
    div()
        .id(id)
        .role(Role::Label)
        .test_support()
        .aria_label(text.clone())
        .w_full()
        .text_color(controls::palette(cx).text_muted.hsla())
        .child(text)
        .into_any_element()
}

/// One "label: value" line of a card.
fn row(id: String, label: &str, value: SharedString) -> AnyElement {
    let text: SharedString = format!("{}: {}", i18n::text(label), value).into();
    div()
        .id(ElementId::from(SharedString::from(id)))
        .role(Role::Label)
        .test_support()
        .aria_label(text.clone())
        .child(text)
        .into_any_element()
}

/// A problem in words with an alert icon, never colour alone.
fn alert(id: String, key: &str, cx: &App) -> AnyElement {
    let text = i18n::text(key);
    let color = controls::palette(cx).text;
    div()
        .id(ElementId::from(SharedString::from(id)))
        .role(Role::Alert)
        .test_support()
        .aria_label(text.clone())
        .w_full()
        .flex()
        .gap(px(spacing::XS))
        .text_color(color.hsla())
        .child(
            Icon::new(IconName::TriangleAlert)
                .size(px(size::ICON))
                .flex_none(),
        )
        .child(div().flex_1().min_w_0().child(text))
        .into_any_element()
}

impl Render for ConnectScreen {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = v_flex()
            .w_full()
            .max_w(px(CONTENT_WIDTH))
            .gap(px(spacing::LG))
            .p(px(spacing::XL))
            .children(self.notices(cx));
        if self.cards.is_empty() {
            content = content.child(self.state_view(cx));
        } else {
            for (i, card) in self.cards.iter().enumerate() {
                content = content.child(self.card_view(i, card, cx));
            }
            // A search asks every reader for its status, which must not
            // happen while one is busy.
            let state = if connection::busy(cx) {
                State::Disabled
            } else {
                State::Default
            };
            content = content.child(div().child(controls::button(
                "connect-search-again",
                i18n::text("connect.actions.search_again"),
                state,
                cx.listener(|this, _, _, cx| this.start_search(cx)),
                cx,
            )));
        }
        content = content.child(self.add_section(cx));
        // The scrollbar container scrolls the focused control into view.
        div()
            .id("connect-screen")
            .test_support()
            .size_full()
            .child(div().size_full().overflow_y_scrollbar().child(content))
    }
}
