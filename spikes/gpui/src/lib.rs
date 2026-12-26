//! GCA-8 spike: one window with the parts CrossMX Studio needs from GPUI.
//!
//! The window has kit buttons, a kit text field, a 5,000-row virtual list, a
//! file drop zone, a file dialog, an animation, and a tokio task that reports
//! back through a channel and `cx.spawn`. See REPORT.md for the results.

use std::{
    cell::Cell,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use futures::StreamExt as _;
use gpui_kit::{
    Animation, AnimationExt as _, App, AppContext as _, Context, Entity, ExternalPaths,
    PathPromptOptions, Pixels, Render, Role, SharedString, TestSupportExt as _,
    UniformListScrollHandle, Window,
    component::{
        ActiveTheme as _,
        button::{Button, ButtonVariants as _},
        input::{Input, InputState},
    },
    div, point,
    prelude::*,
    px, uniform_list,
};

pub const ROW_COUNT: usize = 5_000;
pub const ROW_HEIGHT: f32 = 28.;

/// Accessible names the tests and the owner's screen reader check look for.
pub const BUTTON_LABEL: &str = "Choose files";
pub const FIELD_LABEL: &str = "Reader name";
pub const LIST_LABEL: &str = "Books";

pub fn row_label(ix: usize) -> String {
    format!("Book {}", ix + 1)
}

/// A scripted scroll used to measure frame times without a human on the trackpad.
struct AutoScroll {
    started: Instant,
    /// Pixels per second.
    speed: f32,
}

pub struct Spike {
    name: Entity<InputState>,
    list: UniformListScrollHandle,
    tokio: Option<tokio::runtime::Handle>,
    dropped: Vec<PathBuf>,
    picked: Option<String>,
    worker: Vec<SharedString>,
    /// Bumped to replay the one-shot animation.
    pulse: usize,
    auto_scroll: Option<AutoScroll>,
    /// Root renders, a second count of frames besides the gpui profiler.
    pub renders: Rc<Cell<u64>>,
}

impl Spike {
    pub fn new(
        tokio: Option<tokio::runtime::Handle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            name: cx.new(|cx| InputState::new(window, cx).placeholder("My X4")),
            list: UniformListScrollHandle::new(),
            tokio,
            dropped: Vec::new(),
            picked: None,
            worker: Vec::new(),
            pulse: 0,
            auto_scroll: None,
            renders: Rc::default(),
        }
    }

    pub fn dropped(&self) -> &[PathBuf] {
        &self.dropped
    }

    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    pub fn worker_messages(&self) -> &[SharedString] {
        &self.worker
    }

    pub fn scroll_offset(&self) -> Pixels {
        -self.list.0.borrow().base_handle.offset().y
    }

    pub fn scroll_to(&self, ix: usize, strategy: gpui_kit::ScrollStrategy) {
        self.list.scroll_to_item(ix, strategy);
    }

    /// Starts a scripted scroll down the list at `speed` pixels per second.
    pub fn start_auto_scroll(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.auto_scroll = Some(AutoScroll {
            started: Instant::now(),
            speed,
        });
        cx.notify();
    }

    pub fn stop_auto_scroll(&mut self, cx: &mut Context<Self>) {
        self.auto_scroll = None;
        cx.notify();
    }

    pub fn play_animation(&mut self, cx: &mut Context<Self>) {
        self.pulse += 1;
        cx.notify();
    }

    /// Runs a task on the tokio runtime and shows each message it sends.
    ///
    /// Tokio owns the work; the futures channel is runtime-agnostic, so
    /// gpui's foreground executor can await the receiver in `cx.spawn`.
    pub fn start_worker(&mut self, cx: &mut Context<Self>) {
        let Some(tokio) = self.tokio.clone() else {
            return;
        };
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<SharedString>();
        tokio.spawn(async move {
            for step in 1..=3 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let thread = std::thread::current();
                let name = thread.name().unwrap_or("unnamed").to_owned();
                let message = format!("tokio step {step} of 3 on thread {name}");
                if tx.unbounded_send(message.into()).is_err() {
                    return;
                }
            }
        });
        self.worker.clear();
        cx.spawn(async move |this, cx| {
            while let Some(message) = rx.next().await {
                let alive = this.update(cx, |this, cx| {
                    this.worker.push(message);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn choose_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let text = match paths.await {
                Ok(Ok(Some(paths))) => format!("{} file(s): {}", paths.len(), join(&paths)),
                Ok(Ok(None)) => "cancelled".to_owned(),
                Ok(Err(error)) => format!("dialog failed: {error}"),
                Err(_) => "dialog closed without an answer".to_owned(),
            };
            this.update(cx, |this, cx| {
                this.picked = Some(text);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn advance_auto_scroll(&mut self, window: &mut Window) {
        let Some(auto) = &self.auto_scroll else {
            return;
        };
        let max = self.list.0.borrow().base_handle.max_offset().y;
        let travel = auto.started.elapsed().as_secs_f32() * auto.speed;
        // Bounce between the top and the bottom so a long run keeps scrolling.
        let span = f32::from(max).max(1.);
        let phase = travel % (2. * span);
        let y = if phase <= span {
            phase
        } else {
            2. * span - phase
        };
        self.list
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-y)));
        window.request_animation_frame();
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let theme = cx.theme();
        range
            .map(|ix| {
                div()
                    .id(("row", ix))
                    .role(Role::ListItem)
                    .test_support()
                    .aria_label(row_label(ix))
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .when(ix % 2 == 1, |row| row.bg(theme.muted))
                    .child(row_label(ix))
                    .child(format!("{} KB", 120 + (ix * 37) % 900))
                    .into_any_element()
            })
            .collect()
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        self.advance_auto_scroll(window);
        let theme = cx.theme();
        let reduce = cx.reduce_motion();
        let dropped = if self.dropped.is_empty() {
            "Drop files here".to_owned()
        } else {
            format!("Dropped {}: {}", self.dropped.len(), join(&self.dropped))
        };

        let bar = div().h(px(6.)).rounded_full().bg(theme.primary);
        let animated = if self.pulse == 0 {
            bar.w(px(240.)).into_any_element()
        } else {
            bar.with_animation(
                ("pulse", self.pulse),
                Animation::new(Duration::from_millis(800)),
                |bar, delta| bar.w(px(24. + 216. * delta)),
            )
            .into_any_element()
        };

        div()
            .id("spike")
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Input::new(&self.name)
                            .id("name")
                            .aria_label(FIELD_LABEL)
                            .w(px(220.)),
                    )
                    .child(
                        Button::new("choose")
                            .primary()
                            .label(BUTTON_LABEL)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_files(cx))),
                    )
                    .child(
                        Button::new("animate")
                            .label("Play animation")
                            .on_click(cx.listener(|this, _, _, cx| this.play_animation(cx))),
                    )
                    .child(
                        Button::new("worker")
                            .label("Run tokio task")
                            .on_click(cx.listener(|this, _, _, cx| this.start_worker(cx))),
                    ),
            )
            .child(animated)
            .child(format!(
                "Reduced motion (from the system): {}",
                if reduce { "on" } else { "off" }
            ))
            .child(
                div()
                    .id("drop")
                    .test_support()
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_dashed()
                    .border_color(theme.border)
                    .rounded_md()
                    .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().accent))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        this.dropped = paths.paths().to_vec();
                        cx.notify();
                    }))
                    .child(dropped),
            )
            .child(format!(
                "Dialog: {}",
                self.picked.as_deref().unwrap_or("not used yet")
            ))
            .child(format!(
                "Worker: {}",
                self.worker.last().map_or("not run yet", |m| m.as_ref())
            ))
            .child(
                div()
                    .id("list")
                    .role(Role::List)
                    .test_support()
                    .aria_label(LIST_LABEL)
                    .flex_1()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .child(
                        uniform_list("rows", ROW_COUNT, cx.processor(Self::rows))
                            .track_scroll(&self.list)
                            .size_full(),
                    ),
            )
    }
}

fn join(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| {
            path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Window size used by the app and the tests.
pub fn window_size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(px(720.), px(560.))
}

/// Opens the spike window through the kit, which wraps it in its Root.
pub fn open(
    tokio: Option<tokio::runtime::Handle>,
    options: gpui_kit::WindowOptions,
    cx: &mut App,
) -> gpui_kit::Task<gpui_kit::Result<(gpui_kit::AnyWindowHandle, Entity<Spike>)>> {
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Spike::new(tokio, window, cx))
    })
}
