//! Main window: sidebar, title area, the current screen, and the kit's
//! dialog and notification layers.
//!
//! The shell owns the route, the app settings and the saved window size. It
//! builds the screen body when the user goes to it; leaving drops the body and
//! cancels its work. Focus moves to the screen title on every navigation, and
//! the kit gives focus back when a dialog closes.
//!
//! Screens use [`navigate`], [`settings`] and [`update_settings`]; they start
//! background work with the `runtime::Handle` global.

pub mod dialogs;
pub mod states;
pub mod window_size;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window,
    WindowAppearance, div, px,
};
use gpui_kit::{
    TestSupportExt as _,
    component::{WindowExt as _, h_flex, v_flex},
};
use studio_design::{
    Appearance, UiFont,
    controls::{self, State},
    kit,
    tokens::{border, spacing, typography},
};
use studio_store::{AppSettings, Font, Store, Theme, WindowSize};

use crate::i18n::{self, Language};
use crate::screens::{Route, StateKind, StateText};

gpui::actions!(shell, [NextScreen, PreviousScreen]);

const CONTEXT: &str = "studio_shell";
/// Element id of the sidebar.
pub const SIDEBAR_ID: &str = "shell-sidebar";
/// Element id of the focusable screen title.
pub const TITLE_ID: &str = "shell-screen-title";
const SIDEBAR_WIDTH: f32 = 220.0;

/// Key bindings of the shell. Call once at start, after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-tab", NextScreen, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-tab", PreviousScreen, Some(CONTEXT)),
    ]);
}

/// What the shell starts with.
pub struct ShellOptions {
    pub settings: AppSettings,
    /// Lists unfinished screens too (`CROSSMX_STUDIO_PREVIEW=1`).
    pub show_unfinished: bool,
    /// Where settings and the window size are saved; `None` keeps nothing.
    pub store: Option<Store>,
}

/// The open shell, for the free functions below. The app has one window.
struct ShellHandle(WeakEntity<Shell>);

impl Global for ShellHandle {}

/// The current settings, readable while the shell itself is being updated,
/// such as from a screen's `new`.
struct CurrentSettings(AppSettings);

impl Global for CurrentSettings {}

fn current(cx: &App) -> Option<Entity<Shell>> {
    cx.try_global::<ShellHandle>()
        .and_then(|handle| handle.0.upgrade())
}

/// Shows `route` and moves focus to its title, once the current update ends.
/// Works from any screen, its `new` and a dialog action.
pub fn navigate(route: Route, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        if let Some(shell) = current(cx) {
            shell.update(cx, |shell, cx| shell.navigate(route, window, cx));
        }
    });
}

/// The current app settings.
pub fn settings(cx: &App) -> AppSettings {
    cx.try_global::<CurrentSettings>()
        .map(|current| current.0.clone())
        .unwrap_or_default()
}

/// Changes the app settings once the current update ends: saves them and
/// applies theme, font and language at once.
pub fn update_settings(
    window: &mut Window,
    cx: &mut App,
    change: impl FnOnce(&mut AppSettings) + 'static,
) {
    window.defer(cx, move |window, cx| {
        if let Some(shell) = current(cx) {
            shell.update(cx, |shell, cx| {
                let mut settings = shell.settings.clone();
                change(&mut settings);
                shell.set_settings(settings, window, cx);
            });
        }
    });
}

pub struct Shell {
    settings: AppSettings,
    show_unfinished: bool,
    store: Option<Store>,
    route: Option<Route>,
    screen: Option<AnyView>,
    title_focus: FocusHandle,
    window_size: WindowSize,
    renders: u64,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(options: ShellOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.settings.theme == Theme::System {
                    this.apply(window, cx);
                }
            }),
            cx.observe_window_bounds(window, |this, window, _| {
                // Maximized and full-screen bounds are not the size to reopen with.
                if let Some(size) = window_size::windowed_size(window.window_bounds()) {
                    this.window_size = size;
                }
            }),
            // Also covers Quit, which closes the window without asking it.
            cx.on_app_quit(|this, _| {
                this.save_window_size();
                async {}
            }),
            // A control that leaves the tree drops focus to the window root,
            // where the shell's keys no longer reach; give it to the title.
            cx.on_focus_lost(window, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    this.title_focus.focus(window, cx);
                }
            }),
        ];
        let window_size = window_size::windowed_size(window.window_bounds())
            .unwrap_or_else(|| window_size::initial_size(options.settings.window_size));
        let mut shell = Self {
            settings: options.settings,
            show_unfinished: options.show_unfinished,
            store: options.store,
            route: None,
            screen: None,
            title_focus: cx.focus_handle(),
            window_size,
            renders: 0,
            _subscriptions: subscriptions,
        };
        let this = cx.weak_entity();
        cx.set_global(ShellHandle(this));
        cx.set_global(CurrentSettings(shell.settings.clone()));
        shell.apply(window, cx);
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = this.update(cx, |shell, _| shell.save_window_size());
            true
        });
        if let Some(first) = shell.visible().next() {
            shell.navigate(first, window, cx);
        } else {
            shell.title_focus.focus(window, cx);
        }
        shell
    }

    /// The current route, if any screen is visible.
    pub fn route(&self) -> Option<Route> {
        self.route
    }

    /// How many times the shell has rendered; a test reads it to prove the
    /// window does not repaint while idle.
    pub fn renders(&self) -> u64 {
        self.renders
    }

    /// The focus handle of the screen title.
    pub fn title_focus(&self) -> &FocusHandle {
        &self.title_focus
    }

    fn visible(&self) -> impl Iterator<Item = Route> + use<> {
        Route::visible(self.show_unfinished)
    }

    /// Shows `route` and moves focus to its title. Hidden routes are ignored.
    pub fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible().any(|visible| visible == route) {
            return;
        }
        if self.route != Some(route) {
            self.route = Some(route);
            self.screen = Some(route.build(window, cx));
            cx.notify();
        }
        self.title_focus.focus(window, cx);
    }

    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let visible: Vec<Route> = self.visible().collect();
        if visible.is_empty() {
            return;
        }
        let at = self
            .route
            .and_then(|route| visible.iter().position(|&r| r == route))
            .unwrap_or(0);
        let next = if forward {
            (at + 1) % visible.len()
        } else {
            (at + visible.len() - 1) % visible.len()
        };
        self.navigate(visible[next], window, cx);
    }

    fn set_settings(&mut self, settings: AppSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        cx.set_global(CurrentSettings(self.settings.clone()));
        if let Some(store) = self.store.as_mut() {
            let mut saved = self.settings.clone();
            saved.window_size = Some(self.window_size);
            if let Err(error) = store.save_app_settings(&saved) {
                log::warn!("settings not saved: {error}");
            }
        }
        self.apply(window, cx);
        cx.notify();
    }

    /// Applies language, window title, theme and font from the settings.
    fn apply(&self, window: &mut Window, cx: &mut App) {
        Language::resolve(self.settings.language.as_deref()).apply();
        window.set_window_title(&i18n::text("shell.app_name"));
        let appearance = match self.settings.theme {
            Theme::Light => Appearance::Light,
            Theme::Dark => Appearance::Dark,
            Theme::System => match window.appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
                WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
            },
        };
        let font = match self.settings.font {
            Font::UbuntuSans => UiFont::UbuntuSans,
            Font::Inter => UiFont::Inter,
        };
        kit::apply(cx, appearance, font);
        window.refresh();
    }

    /// Writes the size into the stored settings without touching the others.
    fn save_window_size(&mut self) {
        let Some(store) = self.store.as_mut() else {
            return;
        };
        let mut settings = match store.app_settings() {
            Ok(settings) => settings,
            Err(error) => {
                log::warn!("window size not saved: {error}");
                return;
            }
        };
        settings.window_size = Some(self.window_size);
        if let Err(error) = store.save_app_settings(&settings) {
            log::warn!("window size not saved: {error}");
        }
    }

    fn sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = controls::palette(cx);
        let heading = typography::BODY_MEDIUM;
        let this = cx.weak_entity();
        let rows: Vec<AnyElement> = self
            .visible()
            .map(|route| {
                let this = this.clone();
                controls::list_row(
                    format!("nav-{}", route.area()),
                    route.title(),
                    self.route == Some(route),
                    State::Default,
                    SharedString::default(),
                    move |_, window, cx| {
                        let _ = this.update(cx, |shell, cx| shell.navigate(route, window, cx));
                    },
                    window,
                    cx,
                )
            })
            .collect();
        v_flex()
            .id(SIDEBAR_ID)
            .role(Role::Navigation)
            .test_support()
            .aria_label(i18n::text("shell.sidebar"))
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .gap(px(spacing::XS))
            .p(px(spacing::SM))
            .bg(p.surface.hsla())
            .border_r(px(border::HAIRLINE))
            .border_color(p.divider.hsla())
            .child(
                div()
                    .px(px(spacing::SM))
                    .py(px(spacing::SM))
                    .text_size(px(heading.size))
                    .line_height(px(heading.line_height))
                    .font_weight(heading.weight)
                    .text_color(p.text.hsla())
                    .child(i18n::text("shell.app_name")),
            )
            .children(rows)
            .into_any_element()
    }

    fn title_area(&self, cx: &App) -> AnyElement {
        let p = controls::palette(cx);
        let style = typography::HEADING;
        let title = match self.route {
            Some(route) => route.title(),
            None => i18n::text("shell.app_name"),
        };
        let selected = self
            .route
            .filter(|route| *route != Route::Connect)
            .and_then(|_| crate::services::connection::selected(cx));
        h_flex()
            .w_full()
            .flex_none()
            .gap(px(spacing::MD))
            .px(px(spacing::XL))
            .py(px(spacing::LG))
            .border_b(px(border::HAIRLINE))
            .border_color(p.divider.hsla())
            .child(
                div()
                    .id(TITLE_ID)
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(title.clone())
                    .track_focus(&self.title_focus)
                    .text_size(px(style.size))
                    .line_height(px(style.line_height))
                    .font_weight(style.weight)
                    .text_color(p.text.hsla())
                    .child(title),
            )
            .children(selected.map(|selected| {
                let text: SharedString = format!(
                    "{}: {}",
                    i18n::text("connect.selected_reader"),
                    selected.name
                )
                .into();
                div()
                    .id("shell-selected-reader")
                    .role(Role::Label)
                    .test_support()
                    .aria_label(text.clone())
                    .text_color(p.text_muted.hsla())
                    .child(text)
            }))
            .into_any_element()
    }

    fn content(&self, cx: &App) -> AnyElement {
        match &self.screen {
            Some(screen) => div().size_full().child(screen.clone()).into_any_element(),
            // No screen is ready in this build.
            None => states::view(
                "shell",
                StateKind::Empty,
                &StateText::keys("shell", StateKind::Empty),
                |_, cx| cx.quit(),
                cx,
            ),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let p = controls::palette(cx);
        h_flex()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &NextScreen, window, cx| this.step(true, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousScreen, window, cx| this.step(false, window, cx)),
            )
            .size_full()
            .bg(p.background.hsla())
            .text_color(p.text.hsla())
            .child(self.sidebar(window, cx))
            .child(
                v_flex()
                    .id("shell-main")
                    .role(Role::Main)
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .child(self.title_area(cx))
                    .child(div().flex_1().min_h_0().child(self.content(cx))),
            )
    }
}

/// Opens the main window with the saved size.
pub fn open(options: ShellOptions, cx: &mut App) -> gpui::Task<gpui::Result<Entity<Shell>>> {
    let window_options = window_size::options(options.settings.window_size, cx);
    let opening = gpui_kit::open_window(window_options, cx, move |window, cx| {
        cx.new(|cx| Shell::new(options, window, cx))
    });
    cx.spawn(async move |_| Ok(opening.await?.1))
}
