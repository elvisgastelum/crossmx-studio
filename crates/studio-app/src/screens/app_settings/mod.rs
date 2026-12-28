//! The app settings screen: look and language, the cleaned log, the update
//! check and the licences. Its network work runs in `services::updates`; its
//! words are in `locales/app_settings/`.
//!
//! Theme, font and language go through `shell::update_settings`, which saves
//! them and applies them at once. The screen keeps only what it shows: the
//! last log copy, the last update check and the open licence.
//!
//! The third-party Rust libraries come from `crate::third_party`.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, Window, div, point, px,
};
use gpui_kit::{
    TestSupportExt as _,
    base::A11yDisabledExt as _,
    component::{
        ActiveTheme as _, live_region::LiveRegion, scroll::ScrollableElement as _, v_flex,
    },
};
use studio_design::{
    UiFont,
    controls::{self, State},
    fonts,
    tokens::{spacing, typography},
};
use studio_store::{Font, Theme};

use crate::i18n::{self, Language};
use crate::runtime::{Handle, Work};
use crate::screens::{StateKind, StateText};
use crate::services::{logs, updates};
use crate::shell;
use crate::third_party;

pub const READY: bool = true;

/// Element id of the update check result, used by tests.
pub const UPDATE_STATUS_ID: &str = "app-settings-update-status";
/// Element id of the log copy result, used by tests.
pub const LOG_STATUS_ID: &str = "app-settings-log-status";
/// Element id of the no-usage-data statement, used by tests.
pub const NO_USAGE_DATA_ID: &str = "app-settings-no-usage-data";
/// Element id of the app version line, used by tests.
pub const VERSION_ID: &str = "app-settings-version";
/// Element id of the button that shows the third-party libraries.
pub const LIBRARIES_ID: &str = "app-settings-libraries";

/// Where the screen reads the log and asks for releases. The app uses the
/// defaults; tests set this global to a temporary folder and a local address.
#[derive(Clone)]
pub struct Sources {
    pub log_dir: Option<PathBuf>,
    pub release_url: String,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            log_dir: logs::default_dir(),
            release_url: updates::LATEST_RELEASE_URL.to_owned(),
        }
    }
}

impl Global for Sources {}

/// A licence the About part lists.
struct Licence {
    /// What it covers: the app, a font family or a library and its version.
    covers: SharedString,
    name: &'static str,
    text: &'static str,
}

fn licences() -> impl Iterator<Item = Licence> {
    let app = Licence {
        covers: i18n::text("shell.app_name"),
        name: updates::APP_LICENCE,
        text: updates::APP_LICENCE_TEXT,
    };
    std::iter::once(app).chain(fonts::LICENCES.iter().map(|licence| Licence {
        covers: licence.fonts.into(),
        name: licence.name,
        text: licence.text,
    }))
}

/// The third-party Rust libraries, shown after [`licences`] on request.
fn library_licences() -> impl Iterator<Item = Licence> {
    third_party::LIBRARIES.iter().map(|&(library, licence)| {
        let (name, text) = third_party::LICENCES[licence];
        Licence {
            covers: library.into(),
            name,
            text,
        }
    })
}

enum LogCopy {
    Copied,
    Failed,
}

enum UpdateCheck {
    Idle,
    Checking,
    Done(updates::Outcome),
}

pub struct AppSettingsScreen {
    sources: Sources,
    log: Option<LogCopy>,
    copying: Option<Task<()>>,
    update: UpdateCheck,
    checking: Option<Work>,
    /// The index in [`licences`] followed by [`library_licences`] whose text
    /// is shown.
    open_licence: Option<usize>,
    /// Whether the third-party libraries are listed.
    show_libraries: bool,
    /// Focus and scroll position of the shown licence text.
    licence_focus: FocusHandle,
    licence_scroll: ScrollHandle,
}

pub fn new(_window: &mut Window, cx: &mut App) -> Entity<AppSettingsScreen> {
    let sources = cx.try_global::<Sources>().cloned().unwrap_or_default();
    cx.new(|cx| AppSettingsScreen {
        sources,
        log: None,
        copying: None,
        update: UpdateCheck::Idle,
        checking: None,
        open_licence: None,
        show_libraries: false,
        licence_focus: cx.focus_handle().tab_stop(true),
        licence_scroll: ScrollHandle::new(),
    })
}

pub fn state(kind: StateKind) -> StateText {
    StateText::common(kind)
}

impl AppSettingsScreen {
    /// Copies the cleaned log to the clipboard. The files are read and
    /// cleaned off the UI thread.
    fn copy_log(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.sources.log_dir.clone() else {
            self.log = Some(LogCopy::Failed);
            cx.notify();
            return;
        };
        let reading = cx.background_spawn(async move { logs::export(&dir) });
        self.copying = Some(cx.spawn(async move |this, cx| {
            let result = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.log = Some(match result {
                    Ok(log) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(log));
                        LogCopy::Copied
                    }
                    Err(error) => {
                        log::warn!("log not copied: {error}");
                        LogCopy::Failed
                    }
                });
                cx.notify();
            });
        }));
    }

    /// Asks GitHub for the newest release once. Leaving the screen cancels it.
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateCheck::Checking) {
            return;
        }
        let Some(runtime) = cx.try_global::<Handle>().cloned() else {
            self.update = UpdateCheck::Done(updates::Outcome::Failed);
            cx.notify();
            return;
        };
        let url = self.sources.release_url.clone();
        let current = updates::current_version();
        self.update = UpdateCheck::Checking;
        self.checking = Some(runtime.run_for(
            cx,
            move |sender| async move {
                let _ = sender.send(updates::check(&url, &current).await);
            },
            |this, outcome, cx| {
                this.update = UpdateCheck::Done(outcome);
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn look(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let settings = shell::settings(cx);
        let themes = [
            (
                Theme::System,
                "system",
                i18n::text("app_settings.theme.system"),
            ),
            (
                Theme::Light,
                "light",
                i18n::text("app_settings.theme.light"),
            ),
            (Theme::Dark, "dark", i18n::text("app_settings.theme.dark")),
        ]
        .map(|(theme, id, label)| {
            option(
                format!("app-settings-theme-{id}"),
                label,
                settings.theme == theme,
                move |settings| settings.theme = theme,
                window,
                cx,
            )
        });
        let fonts = [
            (Font::UbuntuSans, UiFont::UbuntuSans, "ubuntu-sans"),
            (Font::Inter, UiFont::Inter, "inter"),
        ]
        .map(|(font, ui_font, id)| {
            option(
                format!("app-settings-font-{id}"),
                ui_font.family(),
                settings.font == font,
                move |settings| settings.font = font,
                window,
                cx,
            )
        });
        let chosen = settings.language.as_deref().and_then(Language::from_code);
        let mut languages = vec![option(
            "app-settings-language-system",
            i18n::text("app_settings.language.system"),
            chosen.is_none(),
            |settings| settings.language = None,
            window,
            cx,
        )];
        languages.extend(Language::ALL.map(|language| {
            option(
                format!("app-settings-language-{}", language.code()),
                language.native_name(),
                chosen == Some(language),
                move |settings| settings.language = Some(language.code().into()),
                window,
                cx,
            )
        }));
        let body = v_flex()
            .gap(px(spacing::LG))
            .child(group(
                "app-settings-theme",
                i18n::text("app_settings.theme.label"),
                themes,
                cx,
            ))
            .child(group(
                "app-settings-font",
                i18n::text("app_settings.font.label"),
                fonts,
                cx,
            ))
            .child(group(
                "app-settings-language",
                i18n::text("app_settings.language.label"),
                languages,
                cx,
            ));
        controls::card(
            "app-settings-look",
            i18n::text("app_settings.look.title"),
            body,
            State::Default,
            SharedString::default(),
            cx,
        )
    }

    fn privacy(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let status = self.log.as_ref().map(|log| match log {
            LogCopy::Copied => (i18n::text("app_settings.privacy.log_copied"), false),
            LogCopy::Failed => (i18n::text("app_settings.privacy.log_failed"), true),
        });
        let body = v_flex()
            .gap(px(spacing::MD))
            .child(paragraph(
                NO_USAGE_DATA_ID,
                i18n::text("app_settings.privacy.no_usage_data"),
                cx,
            ))
            .child(controls::button(
                "app-settings-copy-log",
                i18n::text("app_settings.privacy.copy_log"),
                State::Default,
                move |_, _, cx| {
                    let _ = this.update(cx, |screen, cx| screen.copy_log(cx));
                },
                cx,
            ))
            .children(status.map(|(message, failed)| result(LOG_STATUS_ID, message, failed, cx)));
        controls::card(
            "app-settings-privacy",
            i18n::text("app_settings.privacy.title"),
            body,
            State::Default,
            SharedString::default(),
            cx,
        )
    }

    fn updates(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let checking = matches!(self.update, UpdateCheck::Checking);
        let status = match &self.update {
            UpdateCheck::Idle => None,
            UpdateCheck::Checking => Some((i18n::text("app_settings.updates.checking"), false)),
            UpdateCheck::Done(updates::Outcome::Newer(release)) => Some((
                rust_i18n::t!(
                    "app_settings.updates.newer",
                    version = release.version.to_string()
                )
                .to_string()
                .into(),
                false,
            )),
            UpdateCheck::Done(updates::Outcome::UpToDate) => {
                Some((i18n::text("app_settings.updates.up_to_date"), false))
            }
            // No connection is a normal state, not an error.
            UpdateCheck::Done(updates::Outcome::Offline) => {
                Some((i18n::text("app_settings.updates.offline"), false))
            }
            UpdateCheck::Done(updates::Outcome::Failed) => {
                Some((i18n::text("app_settings.updates.failed"), true))
            }
        };
        let page = match &self.update {
            UpdateCheck::Done(updates::Outcome::Newer(release)) => Some(release.page.clone()),
            _ => None,
        };
        let body = v_flex()
            .gap(px(spacing::MD))
            .child(paragraph(
                "app-settings-updates-manual",
                i18n::text("app_settings.updates.manual"),
                cx,
            ))
            .child(controls::button(
                "app-settings-check-updates",
                i18n::text("app_settings.updates.check"),
                if checking {
                    State::Disabled
                } else {
                    State::Default
                },
                move |_, _, cx| {
                    let _ = this.update(cx, |screen, cx| screen.check_updates(cx));
                },
                cx,
            ))
            .children(status.map(|(message, failed)| result(UPDATE_STATUS_ID, message, failed, cx)))
            .children(page.map(|page| {
                controls::button(
                    "app-settings-open-release",
                    i18n::text("app_settings.updates.open_page"),
                    State::Default,
                    move |_, _, cx| cx.open_url(&page),
                    cx,
                )
            }));
        controls::card(
            "app-settings-updates",
            i18n::text("app_settings.updates.title"),
            body,
            State::Default,
            SharedString::default(),
            cx,
        )
    }

    fn about(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let caption = typography::BODY_MEDIUM;
        let version = rust_i18n::t!(
            "app_settings.about.version",
            version = updates::current_version().to_string()
        )
        .to_string();
        let mut body = v_flex()
            .gap(px(spacing::MD))
            .child(paragraph(VERSION_ID, version, cx))
            .child(
                div()
                    .text_size(px(caption.size))
                    .line_height(px(caption.line_height))
                    .font_weight(caption.weight)
                    .child(gpui::Text::new(
                        "app-settings-licences-title".into(),
                        i18n::text("app_settings.about.licences"),
                    )),
            );
        let own = licences().count();
        for (index, licence) in licences().enumerate() {
            body = self.licence_row(body, index, licence, window, cx);
        }
        let this = cx.weak_entity();
        let show = !self.show_libraries;
        let count = third_party::LIBRARY_COUNT;
        let label = if show {
            rust_i18n::t!("app_settings.about.show_libraries", count = count)
        } else {
            rust_i18n::t!("app_settings.about.hide_libraries", count = count)
        };
        body = body.child(controls::button(
            LIBRARIES_ID,
            label.to_string(),
            State::Default,
            move |_, _, cx| {
                let _ = this.update(cx, |screen, cx| {
                    screen.show_libraries = show;
                    if !show && screen.open_licence.is_some_and(|open| open >= own) {
                        screen.open_licence = None;
                    }
                    cx.notify();
                });
            },
            cx,
        ));
        if self.show_libraries {
            for (index, licence) in library_licences().enumerate() {
                body = self.licence_row(body, own + index, licence, window, cx);
            }
        }
        controls::card(
            "app-settings-about",
            i18n::text("app_settings.about.title"),
            body,
            State::Default,
            SharedString::default(),
            cx,
        )
    }
}

impl AppSettingsScreen {
    /// Adds the name of a licence, its show or hide button and, when open,
    /// its text.
    fn licence_row(
        &self,
        body: gpui::Div,
        index: usize,
        licence: Licence,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let open = self.open_licence == Some(index);
        let this = cx.weak_entity();
        let toggle = if open {
            rust_i18n::t!("app_settings.about.hide", name = licence.covers)
        } else {
            rust_i18n::t!("app_settings.about.show", name = licence.covers)
        }
        .to_string();
        let body = body
            .child(paragraph(
                format!("app-settings-licence-{index}-name"),
                format!("{}: {}", licence.covers, licence.name),
                cx,
            ))
            .child(controls::button(
                format!("app-settings-licence-{index}"),
                toggle,
                State::Default,
                move |_, _, cx| {
                    let _ = this.update(cx, |screen, cx| {
                        screen.open_licence = if open { None } else { Some(index) };
                        screen.licence_scroll.set_offset(point(px(0.0), px(0.0)));
                        cx.notify();
                    });
                },
                cx,
            ));
        if open {
            body.child(self.licence_text(index, &licence, window, cx))
        } else {
            body
        }
    }

    /// The text of the open licence. It is a Tab stop, so keyboard users can
    /// scroll it with the arrows, Page Up, Page Down, Home and End.
    fn licence_text(
        &self,
        index: usize,
        licence: &Licence,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let small = typography::CAPTION;
        let p = controls::palette(cx);
        let scroll = self.licence_scroll.clone();
        let text = div()
            .id(format!("app-settings-licence-{index}-text"))
            .role(Role::Document)
            .test_support()
            .track_focus(&self.licence_focus)
            .aria_label(SharedString::from(licence.name))
            .on_key_down(move |event, window, cx| {
                if scroll_by_key(&scroll, &event.keystroke.key, small.line_height) {
                    window.refresh();
                    cx.stop_propagation();
                }
            })
            .max_h(px(LICENCE_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.licence_scroll)
            .p(px(spacing::SM))
            .bg(p.background.hsla())
            .text_size(px(small.size))
            .line_height(px(small.line_height))
            .child(
                div()
                    .id(format!("app-settings-licence-{index}-body"))
                    .test_support()
                    .child(gpui::Text::new(
                        format!("app-settings-licence-{index}-body-text").into(),
                        licence.text.into(),
                    )),
            )
            // Registers the box as a control, so the page reveals it on focus.
            .a11y_disabled(false);
        if self.licence_focus.is_focused(window) && window.last_input_was_keyboard() {
            controls::focus_ring(text, px(0.0), cx).into_any_element()
        } else {
            text.into_any_element()
        }
    }
}

/// Most height of the licence text box.
const LICENCE_HEIGHT: f32 = 240.0;

/// Scrolls `scroll` for a navigation key: a line for the arrows, a box for
/// the page keys, the ends for Home and End. Returns whether `key` scrolled.
fn scroll_by_key(scroll: &ScrollHandle, key: &str, line: f32) -> bool {
    let offset = scroll.offset();
    let max = scroll.max_offset().y;
    let page = (scroll.bounds().size.height - px(line)).max(px(line));
    let y = match key {
        "up" => offset.y + px(line),
        "down" => offset.y - px(line),
        "pageup" => offset.y + page,
        "pagedown" => offset.y - page,
        "home" => px(0.0),
        "end" => -max,
        _ => return false,
    };
    scroll.set_offset(point(offset.x, y.clamp(-max, px(0.0))));
    true
}

/// One choice row; picking it changes the settings through the shell.
fn option(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    change: impl Fn(&mut studio_store::AppSettings) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id: SharedString = id.into();
    let row = controls::list_row(
        id.clone(),
        label,
        selected,
        State::Default,
        SharedString::default(),
        move |_, window, cx| shell::update_settings(window, cx, change.clone()),
        window,
        cx,
    );
    // Registers the row as a control, so the page reveals it on focus.
    div()
        .id(SharedString::from(format!("{id}-control")))
        .w_full()
        .child(row)
        .a11y_disabled(false)
        .into_any_element()
}

/// A labelled list of choice rows; the selected row carries a check mark.
fn group(
    id: &'static str,
    label: SharedString,
    rows: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> AnyElement {
    let style = typography::BODY_MEDIUM;
    let p = controls::palette(cx);
    v_flex()
        .id(id)
        .role(Role::List)
        .test_support()
        .aria_label(label.clone())
        .gap(px(spacing::XS))
        .child(
            div()
                .text_size(px(style.size))
                .line_height(px(style.line_height))
                .font_weight(style.weight)
                .text_color(p.text.hsla())
                .child(label),
        )
        .children(rows)
        .into_any_element()
}

/// A paragraph that screen readers read as a label and tests find by `id`.
fn paragraph(
    id: impl Into<SharedString>,
    message: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let (id, message) = (id.into(), message.into());
    let body = typography::BODY;
    div()
        .id(id.clone())
        .test_support()
        .aria_label(message.clone())
        .text_size(px(body.size))
        .line_height(px(body.line_height))
        .text_color(controls::palette(cx).text.hsla())
        .child(gpui::Text::new(format!("{id}-text").into(), message))
        .into_any_element()
}

/// The words of a finished action, announced when they change. A failure
/// says so in words and interrupts; colour only repeats it.
fn result(id: &'static str, message: SharedString, failed: bool, cx: &App) -> AnyElement {
    let body = typography::BODY;
    let live = LiveRegion::new(format!("{id}-live"), message.clone())
        .text_size(px(body.size))
        .line_height(px(body.line_height));
    let live = if failed {
        live.assertive().text_color(cx.theme().danger)
    } else {
        live
    };
    div()
        .id(id)
        .test_support()
        .aria_label(message)
        .child(live)
        .into_any_element()
}

impl Render for AppSettingsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The scrollbar container scrolls the focused control into view.
        div()
            .id("app-settings")
            .test_support()
            .aria_label(i18n::text("app_settings.title"))
            .size_full()
            .child(
                div().size_full().overflow_y_scrollbar().child(
                    v_flex()
                        .p(px(spacing::XL))
                        .gap(px(spacing::LG))
                        .child(self.look(window, cx))
                        .child(self.privacy(cx))
                        .child(self.updates(cx))
                        .child(self.about(window, cx)),
                ),
            )
    }
}
