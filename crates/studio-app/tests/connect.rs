//! The connect screen against fake readers on loopback, in English and
//! Spanish:
//!
//! - one reader: its card, the no-login notice and "add by address"; boards
//!   the app does not support are marked untested;
//! - no reader: the empty view; blocked local network: the error view;
//! - two readers: the choice notice, then the chosen reader in the shell title;
//! - away from Connect, the shell title shows a chosen reader that has gone,
//!   not while a transfer runs, and shows it connected again when it is back;
//! - manage: connected, then stopped answering after the reader closes;
//! - a reader that answers too slowly: busy;
//! - a transfer on the gate shows without any status request;
//! - add by address: not a reader, and not an address; a name such as
//!   localhost adds the reader;
//! - a reader in hotspot mode. The fake reader always reports STA, so this
//!   reader is read once and fed to the screen with `show_found`;
//! - away from Connect, a busy reader is not gone and polls stop after three
//!   busy answers; a busy answer clears "gone";
//! - polling: a reader that goes away shows it, and connects again when back;
//! - add by address: re-adding a failed reader at its address clears the problem.

use std::net::SocketAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, Window, WindowBounds,
    WindowOptions, point, px, size, test::TestWindowExt as _,
};
use studio_app::i18n::{self, Language};
use studio_app::runtime::Runtime;
use studio_app::screens::connect::{self, ConnectScreen};
use studio_app::screens::{Route, StateKind};
use studio_app::services::connection;
use studio_app::services::operations::{OperationKind, ReaderId};
use studio_app::shell::{self, Shell, ShellOptions, states, window_size};
use studio_fake_reader::{FakeReader, FakeReaderBuilder, Fault, FaultRule, Profile};
use studio_protocol::client::ClientOptions;
use studio_protocol::discovery::{self, Probe, identify_address};
use studio_protocol::status::Mode;
use studio_store::{AppSettings, WindowSize};

/// The language is global to the test process.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn client() -> ClientOptions {
    ClientOptions {
        connect_timeout: Duration::from_millis(500),
        timeout: Duration::from_millis(800),
    }
}

/// The app runtime and, apart from it, the one the fake readers run on.
struct Net {
    fakes: tokio::runtime::Runtime,
    _app: Runtime,
    _language: MutexGuard<'static, ()>,
}

impl Net {
    fn new(cx: &mut TestAppContext) -> Self {
        let language = LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner);
        Language::English.apply();
        let app = Runtime::new().expect("runtime");
        let handle = app.handle();
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            shell::init(cx);
            cx.set_global(handle);
        });
        Self {
            fakes: tokio::runtime::Runtime::new().expect("runtime"),
            _app: app,
            _language: language,
        }
    }

    fn fake(&self, n: u8, profile: Profile) -> FakeReader {
        self.start(builder(n, profile))
    }

    /// The same reader as `fake(n, ..)`, back at the same addresses.
    fn fake_at(
        &self,
        n: u8,
        profile: Profile,
        http: SocketAddr,
        discovery: SocketAddr,
    ) -> FakeReader {
        self.start(
            builder(n, profile)
                .bind(http.ip())
                .http_port(http.port())
                .discovery_port(discovery.port()),
        )
    }

    fn start(&self, builder: FakeReaderBuilder) -> FakeReader {
        self.fakes
            .block_on(builder.start())
            .expect("the fake reader starts")
    }
}

fn builder(n: u8, profile: Profile) -> FakeReaderBuilder {
    FakeReader::builder()
        .profile(profile)
        .hostname(&format!("reader-{n}"))
        .device_secret([n; 32])
}

/// Searches only the given fakes, never the real network.
fn use_fakes(cx: &mut TestAppContext, fakes: &[&FakeReader], blocked: bool) {
    let options = connection::Options {
        search: discovery::Options {
            wait: Duration::from_millis(300),
            interfaces: false,
            hotspot: false,
            mdns: false,
            probes: fakes
                .iter()
                .map(|fake| Probe {
                    discovery: fake.discovery_addr(),
                    http_port: fake.http_addr().port(),
                })
                .collect(),
            client: client(),
        },
        client: client(),
        local_network_blocked: if blocked { || true } else { || false },
        poll_every: Duration::from_millis(200),
    };
    cx.update(|cx| cx.set_global(options));
}

/// Changes how often the screens opened from now on poll.
fn set_poll(cx: &mut TestAppContext, every: Duration) {
    cx.update(|cx| {
        let mut options = connection::options(cx);
        options.poll_every = every;
        cx.set_global(options);
    });
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ConnectScreen>) {
    // Tall enough that nothing has to scroll into view.
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(900.0), px(1600.0)),
        ))),
        ..Default::default()
    };
    let opening = cx.update(|cx| gpui_kit::open_window(options, cx, connect::new));
    cx.run_until_parked();
    ready(opening).expect("window opens")
}

/// The output of a task the executor already finished.
fn ready<T: 'static>(task: gpui_kit::Task<T>) -> T {
    use std::future::Future as _;
    let mut task = std::pin::pin!(task);
    match task
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the task has not finished"),
    }
}

fn frame<T>(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    read: impl FnOnce(&mut Window, &mut gpui_kit::App) -> T,
) -> T {
    cx.update_window(handle, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        read(window, cx)
    })
    .unwrap()
}

/// Waits for background work until `done` holds.
fn wait(cx: &mut TestAppContext, handle: AnyWindowHandle, done: impl Fn(&Window) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if frame(cx, handle, |window, _| done(window)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the screen never got there");
}

fn label(window: &Window, id: &str) -> Option<String> {
    window
        .try_find(id.to_string())
        .and_then(|element| element.label().map(str::to_string))
}

fn shows(id: &'static str, key: &'static str) -> impl Fn(&Window) -> bool {
    move |window| label(window, id) == Some(i18n::text(key).to_string())
}

fn value_row(label: &str, value: &str) -> String {
    format!("{}: {value}", i18n::text(label))
}

/// Draws the window in each language and runs `check` there.
fn in_both(cx: &mut TestAppContext, handle: AnyWindowHandle, check: impl Fn(&Window, Language)) {
    for language in Language::ALL {
        language.apply();
        frame(cx, handle, |window, _| check(window, language));
    }
    Language::English.apply();
}

/// Asserts the element is named by the text of `key`.
fn assert_text(window: &Window, id: &str, key: &str, language: Language) {
    assert_eq!(
        label(window, id),
        Some(i18n::text_in(key, language).to_string()),
        "{id} in {language:?}"
    );
}

fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &'static str) {
    frame(cx, handle, |window, cx| window.click(id, cx));
    cx.run_until_parked();
}

/// Waits until nothing listens at `addr`: a stopped fake closes its socket a
/// little later, and a connection in between is reset instead of refused.
fn wait_closed(addr: SocketAddr) {
    for _ in 0..300 {
        if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{addr} still accepts connections");
}

fn found(window: &Window) -> bool {
    window.try_find("connect-reader-0").is_some()
}

#[gpui_kit::test]
fn one_reader_shows_its_card(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let boards = [
        (Profile::x3(), Some("connect.board.x3")),
        (Profile::x4(), Some("connect.board.x4")),
        (Profile::x4_pro(), Some("connect.board.x4_pro")),
        (Profile::unknown(), None),
    ];
    for (n, (profile, model)) in boards.into_iter().enumerate() {
        let fake = net.fake(n as u8 + 1, profile.clone());
        use_fakes(cx, &[&fake], false);
        let (handle, _) = open(cx);
        wait(cx, handle, found);
        in_both(cx, handle, |window, language| {
            let model = match model {
                Some(key) => i18n::text(key).to_string(),
                None => profile.device.clone(),
            };
            assert_eq!(
                label(window, "connect-reader-0-model"),
                Some(value_row("connect.card.model", &model))
            );
            assert_eq!(
                label(window, "connect-reader-0-firmware"),
                Some(value_row("connect.card.firmware", "2.1.0"))
            );
            assert_eq!(
                label(window, "connect-reader-0-signal"),
                Some(value_row(
                    "connect.card.signal",
                    &i18n::text("connect.signal.strong")
                ))
            );
            assert_text(
                window,
                "connect-notice-no-login",
                "connect.notices.no_login",
                language,
            );
            window.find("connect-address");
            window.find("connect-add");
            window.find("connect-search-again");
            assert_eq!(
                window.try_find("connect-reader-0-untested").is_some(),
                profile == Profile::unknown()
            );
        });
    }
}

#[gpui_kit::test]
fn no_reader_shows_the_empty_view(cx: &mut TestAppContext) {
    let _net = Net::new(cx);
    use_fakes(cx, &[], false);
    let (handle, _) = open(cx);
    let empty = states::label("connect", StateKind::Empty);
    wait(cx, handle, |window| {
        window.try_find(empty.clone()).is_some()
    });
    in_both(cx, handle, |window, language| {
        assert_text(window, &empty, "connect.states.empty.message", language);
        window.find("connect-address");
    });
}

#[gpui_kit::test]
fn a_blocked_local_network_shows_the_error_view(cx: &mut TestAppContext) {
    let _net = Net::new(cx);
    use_fakes(cx, &[], true);
    let (handle, _) = open(cx);
    let error = states::label("connect", StateKind::Error);
    wait(cx, handle, |window| {
        window.try_find(error.clone()).is_some()
    });
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            &error,
            "connect.problems.local_network_blocked.message",
            language,
        );
    });
}

/// Opens the shell, which starts on the connect screen.
fn open_shell(cx: &mut TestAppContext) -> AnyWindowHandle {
    let saved = WindowSize {
        width: 1100,
        height: 1600,
    };
    let opening = cx.update(|cx| {
        let options = ShellOptions {
            settings: AppSettings {
                language: Some(Language::English.code().into()),
                ..AppSettings::default()
            },
            show_unfinished: true,
            store: None,
        };
        gpui_kit::open_window(
            window_size::options(Some(saved), cx),
            cx,
            move |window, cx| cx.new(|cx| Shell::new(options, window, cx)),
        )
    });
    cx.run_until_parked();
    let (handle, _): (_, Entity<Shell>) = ready(opening).expect("window opens");
    handle
}

fn go_to(cx: &mut TestAppContext, handle: AnyWindowHandle, route: Route) {
    cx.update_window(handle, |_, window, cx| shell::navigate(route, window, cx))
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_chosen_of_two_readers_shows_in_the_shell(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let (first, second) = (net.fake(1, Profile::x4()), net.fake(2, Profile::x3()));
    use_fakes(cx, &[&first, &second], false);
    let handle = open_shell(cx);
    wait(cx, handle, |window| {
        window.try_find("connect-reader-1").is_some()
    });
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-notice-readers",
            "connect.notices.two_readers",
            language,
        );
    });
    let name = frame(cx, handle, |window, _| label(window, "connect-reader-0"))
        .expect("the card has a name");
    click(cx, handle, "connect-reader-0-manage");
    frame(cx, handle, |window, _| {
        assert!(window.try_find("connect-notice-readers").is_none());
        assert!(window.try_find("shell-selected-reader").is_none());
    });
    go_to(cx, handle, Route::Files);
    in_both(cx, handle, |window, language| {
        let prefix = i18n::text_in("connect.selected_reader", language);
        assert_eq!(
            label(window, "shell-selected-reader"),
            Some(format!("{prefix}: {name}"))
        );
    });
}

#[gpui_kit::test]
fn the_shell_shows_a_chosen_reader_that_leaves_and_returns(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let handle = open_shell(cx);
    wait(cx, handle, found);
    let name = frame(cx, handle, |window, _| label(window, "connect-reader-0"))
        .expect("the card has a name");
    click(cx, handle, "connect-reader-0-manage");
    let connected = value_row(
        "connect.card.connection",
        &i18n::text("connect.connection.connected"),
    );
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(connected.clone())
    });
    go_to(cx, handle, Route::Files);
    let here = |language| {
        format!(
            "{}: {name}",
            i18n::text_in("connect.selected_reader", language)
        )
    };
    let gone = |language| {
        format!(
            "{} ({})",
            here(language),
            i18n::text_in("connect.selected_reader_gone", language)
        )
    };
    let header_is = |text: String| {
        move |window: &Window| label(window, "shell-selected-reader") == Some(text.clone())
    };
    wait(cx, handle, header_is(here(Language::English)));

    // A transfer is the live signal: no status is asked, so the reader is
    // not reported as gone while it runs.
    let gate = cx.update(|cx| {
        let id = connection::selected(cx).expect("a chosen reader").id;
        connection::gates(cx).gate(&id)
    });
    let permit = net
        .fakes
        .block_on(gate.begin(OperationKind::Transfer, "book.epub"));
    let (http, discovery) = (fake.http_addr(), fake.discovery_addr());
    drop(fake);
    wait_closed(http);
    // Several poll intervals.
    std::thread::sleep(Duration::from_secs(1));
    cx.run_until_parked();
    frame(cx, handle, |window, _| {
        assert_eq!(
            label(window, "shell-selected-reader"),
            Some(here(Language::English))
        );
    });

    drop(permit);
    wait(cx, handle, header_is(gone(Language::English)));
    in_both(cx, handle, |window, language| {
        assert_eq!(label(window, "shell-selected-reader"), Some(gone(language)));
    });

    let _back = net.fake_at(1, Profile::x4(), http, discovery);
    wait(cx, handle, header_is(here(Language::English)));
    in_both(cx, handle, |window, language| {
        assert_eq!(label(window, "shell-selected-reader"), Some(here(language)));
    });
}

#[gpui_kit::test]
fn a_reader_that_closes_stops_answering(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let (handle, _) = open(cx);
    wait(cx, handle, found);
    click(cx, handle, "connect-reader-0-manage");
    let connected = || {
        value_row(
            "connect.card.connection",
            &i18n::text("connect.connection.connected"),
        )
    };
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(connected())
    });
    in_both(cx, handle, |window, _| {
        assert_eq!(
            label(window, "connect-reader-0-connection"),
            Some(connected())
        );
    });
    let addr = fake.http_addr();
    drop(fake);
    wait_closed(addr);
    click(cx, handle, "connect-reader-0-manage");
    wait(
        cx,
        handle,
        shows(
            "connect-reader-0-problem",
            "connect.problems.stopped_answering.message",
        ),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-reader-0-problem",
            "connect.problems.stopped_answering.message",
            language,
        );
        assert_text(
            window,
            "connect-reader-0-retry",
            "connect.problems.stopped_answering.next_step",
            language,
        );
        assert!(window.try_find("connect-reader-0-connection").is_none());
    });
}

#[gpui_kit::test]
fn a_reader_that_goes_away_and_returns_reconnects(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let (handle, _) = open(cx);
    wait(cx, handle, found);
    click(cx, handle, "connect-reader-0-manage");
    let connected = || {
        value_row(
            "connect.card.connection",
            &i18n::text("connect.connection.connected"),
        )
    };
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(connected())
    });
    let (http, discovery) = (fake.http_addr(), fake.discovery_addr());
    drop(fake);
    wait_closed(http);
    wait(
        cx,
        handle,
        shows(
            "connect-reader-0-problem",
            "connect.problems.stopped_answering.message",
        ),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-reader-0-problem",
            "connect.problems.stopped_answering.message",
            language,
        );
        assert_text(
            window,
            "connect-reader-0-retry",
            "connect.problems.stopped_answering.next_step",
            language,
        );
    });

    let _back = net.fake_at(1, Profile::x4(), http, discovery);
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(connected())
    });
    frame(cx, handle, |window, _| {
        assert!(window.try_find("connect-reader-0-problem").is_none());
        assert!(window.try_find("connect-reader-1").is_none());
    });
}

#[gpui_kit::test]
fn re_adding_a_reader_that_failed_at_its_address_clears_the_problem(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    // Only the user's actions ask the reader.
    set_poll(cx, Duration::from_secs(3600));
    let (handle, _) = open(cx);
    wait(cx, handle, found);
    let (http, discovery) = (fake.http_addr(), fake.discovery_addr());
    drop(fake);
    wait_closed(http);
    click(cx, handle, "connect-reader-0-manage");
    wait(
        cx,
        handle,
        shows(
            "connect-reader-0-problem",
            "connect.problems.stopped_answering.message",
        ),
    );

    let _back = net.fake_at(1, Profile::x4(), http, discovery);
    let typed = http.to_string();
    click(cx, handle, "connect-address");
    frame(cx, handle, |window, cx| window.input(&typed, cx));
    click(cx, handle, "connect-add");
    let found_row = || {
        value_row(
            "connect.card.connection",
            &i18n::text("connect.connection.found"),
        )
    };
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(found_row())
    });
    frame(cx, handle, |window, _| {
        assert!(window.try_find("connect-reader-0-problem").is_none());
        assert!(window.try_find("connect-reader-1").is_none());
        assert!(window.try_find("connect-add-problem").is_none());
    });
}

#[gpui_kit::test]
fn polls_stop_after_three_busy_answers(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[], false);
    let (handle, screen) = open(cx);
    // Accepts every connection and answers none, as a reader busy with a
    // transfer from another computer does.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    {
        let (silent, accepted) = (silent.try_clone().expect("clone"), accepted.clone());
        std::thread::spawn(move || {
            let mut open = Vec::new();
            for stream in silent.incoming().flatten() {
                accepted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                open.push(stream);
            }
        });
    }
    let mut reader = net
        .fakes
        .block_on(identify_address(&fake.http_addr().to_string(), &client()))
        .expect("the fake answers");
    reader.http = silent.local_addr().expect("addr");
    screen.update(cx, |screen, cx| screen.show_found(vec![reader], cx));
    click(cx, handle, "connect-reader-0-manage");
    let count = || accepted.load(std::sync::atomic::Ordering::SeqCst);
    wait(cx, handle, |_| count() >= 3);
    // Polls would go on every 200 ms; each busy one takes 800 ms.
    for _ in 0..200 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count(), 3);
    wait(
        cx,
        handle,
        shows("connect-reader-0-problem", "connect.problems.busy.message"),
    );
    // A busy retry takes the last queue slot and polls stay stopped.
    click(cx, handle, "connect-reader-0-manage");
    for _ in 0..200 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count(), 4);
}

#[gpui_kit::test]
fn away_from_connect_a_busy_reader_is_not_gone_and_polls_stop(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[], false);
    let handle = open_shell(cx);
    // Accepts every connection and answers none, as a reader busy with a
    // transfer from another computer does.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    {
        let (silent, accepted) = (silent.try_clone().expect("clone"), accepted.clone());
        std::thread::spawn(move || {
            let mut open = Vec::new();
            for stream in silent.incoming().flatten() {
                accepted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                open.push(stream);
            }
        });
    }
    let mut reader = net
        .fakes
        .block_on(identify_address(&fake.http_addr().to_string(), &client()))
        .expect("the fake answers");
    reader.http = silent.local_addr().expect("addr");
    let name = connection::name(&reader);
    cx.update(|cx| connection::select(&reader, cx));
    go_to(cx, handle, Route::Files);
    let count = || accepted.load(std::sync::atomic::Ordering::SeqCst);
    // Going to Connect drops a check in flight; it still counts, since the
    // reader may have queued it.
    for sent in 1..=2 {
        wait(cx, handle, |_| count() >= sent);
        go_to(cx, handle, Route::Connect);
        go_to(cx, handle, Route::Files);
    }
    wait(cx, handle, |_| count() >= 3);
    // Choosing it again keeps the busy count, so no request is added.
    cx.update(|cx| connection::select(&reader, cx));
    // Polls would go on every 200 ms; each busy one takes 800 ms.
    for _ in 0..200 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count(), 3);
    in_both(cx, handle, |window, language| {
        let prefix = i18n::text_in("connect.selected_reader", language);
        assert_eq!(
            label(window, "shell-selected-reader"),
            Some(format!("{prefix}: {name}"))
        );
    });
}

#[gpui_kit::test]
fn a_busy_answer_means_the_chosen_reader_is_back(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    let reader = net
        .fakes
        .block_on(identify_address(&fake.http_addr().to_string(), &client()))
        .expect("the fake answers");
    let id = connection::reader_id(&reader);
    cx.update(|cx| {
        connection::select(&reader, cx);
        let lost = connection::Check::Failed(connection::Problem::StoppedAnswering);
        assert!(connection::record(&id, &lost, cx));
        assert!(connection::gone(cx));
        let busy = connection::Check::Failed(connection::Problem::Busy);
        assert!(connection::record(&id, &busy, cx));
        assert!(!connection::gone(cx));
        // Another reader's result changes nothing.
        let other = ReaderId("someone-else".into());
        assert!(!connection::record(&other, &lost, cx));
        assert!(!connection::gone(cx));
    });
}

#[gpui_kit::test]
fn a_slow_reader_is_busy(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let (handle, _) = open(cx);
    wait(cx, handle, found);
    fake.inject(FaultRule::new(Fault::Slow(Duration::from_secs(10))));
    click(cx, handle, "connect-reader-0-manage");
    wait(
        cx,
        handle,
        shows("connect-reader-0-problem", "connect.problems.busy.message"),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-reader-0-problem",
            "connect.problems.busy.message",
            language,
        );
    });
}

#[gpui_kit::test]
fn a_reader_that_answers_with_an_error_lost_the_connection(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let (handle, _) = open(cx);
    wait(cx, handle, found);
    fake.inject(FaultRule::new(Fault::Status(500)).on("/api/status"));
    click(cx, handle, "connect-reader-0-manage");
    wait(
        cx,
        handle,
        shows(
            "connect-reader-0-problem",
            "connect.problems.connection_lost.message",
        ),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-reader-0-problem",
            "connect.problems.connection_lost.message",
            language,
        );
    });
}

#[gpui_kit::test]
fn a_busy_reader_without_a_card_holds_search_and_add(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let (handle, _) = open(cx);
    wait(cx, handle, found);

    let gate = cx.update(|cx| connection::gates(cx).gate(&ReaderId("elsewhere".into())));
    let permit = net
        .fakes
        .block_on(gate.begin(OperationKind::FirmwareInstall, "firmware"));
    let loading = states::label("connect", StateKind::Loading);
    click(cx, handle, "connect-search-again");
    click(cx, handle, "connect-address");
    frame(cx, handle, |window, cx| window.input("a b", cx));
    click(cx, handle, "connect-add");
    frame(cx, handle, |window, _| {
        assert!(window.try_find(loading.clone()).is_none(), "searched");
        assert!(window.try_find("connect-add-problem").is_none(), "added");
        window.find("connect-reader-0");
    });

    drop(permit);
    // The screen repaints once nothing runs; then Add works again.
    std::thread::sleep(Duration::from_millis(700));
    click(cx, handle, "connect-add");
    wait(
        cx,
        handle,
        shows(
            "connect-add-problem",
            "connect.problems.invalid_address.message",
        ),
    );
}

#[gpui_kit::test]
fn a_reader_name_adds_the_reader(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[], false);
    let (handle, _) = open(cx);
    wait(cx, handle, |window| {
        window.try_find("connect-add").is_some()
    });
    let name = format!("localhost:{}", fake.http_addr().port());
    click(cx, handle, "connect-address");
    frame(cx, handle, |window, cx| window.input(&name, cx));
    click(cx, handle, "connect-add");
    wait(cx, handle, found);
    frame(cx, handle, |window, _| {
        assert!(window.try_find("connect-add-problem").is_none());
    });
}

#[gpui_kit::test]
fn another_reader_at_the_address_replaces_the_card(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let first = net.fake(1, Profile::x4());
    let other = net.fake(2, Profile::x3());
    use_fakes(cx, &[], false);
    let (handle, screen) = open(cx);
    // The first reader as discovery saw it, now answered by the other one.
    let mut seen = net
        .fakes
        .block_on(identify_address(&first.http_addr().to_string(), &client()))
        .expect("the first fake answers");
    seen.hostname = Some("CrossPoint-Reader-AABBCCDDEEFF".into());
    seen.http = other.http_addr();
    screen.update(cx, |screen, cx| screen.show_found(vec![seen], cx));
    click(cx, handle, "connect-reader-0-manage");
    let address = other.http_addr().ip().to_string();
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-model")
            == Some(value_row(
                "connect.card.model",
                &i18n::text("connect.board.x3"),
            ))
    });
    frame(cx, handle, |window, _| {
        assert_eq!(label(window, "connect-reader-0"), Some(address.clone()));
        assert!(window.try_find("connect-reader-1").is_none());
    });
    assert!(cx.read(connection::selected).is_none());
}

#[gpui_kit::test]
fn a_transfer_is_the_live_signal(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[&fake], false);
    let (handle, _) = open(cx);
    wait(cx, handle, found);
    click(cx, handle, "connect-reader-0-manage");
    let row = |key: &str| value_row("connect.card.connection", &i18n::text(key));
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(row("connect.connection.connected"))
    });

    let gate = cx.update(|cx| {
        let id = connection::selected(cx).expect("a chosen reader").id;
        connection::gates(cx).gate(&id)
    });
    let permit = net
        .fakes
        .block_on(gate.begin(OperationKind::Transfer, "book.epub"));
    // Polling pauses during a transfer; a status request now would hold the
    // fake for 10 s and the last wait would time out.
    fake.inject(FaultRule::new(Fault::Slow(Duration::from_secs(10))));
    let transferring = || format!("{}: book.epub", row("connect.connection.transferring"));
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(transferring())
    });
    // Several poll intervals.
    std::thread::sleep(Duration::from_secs(1));
    click(cx, handle, "connect-reader-0-manage");
    in_both(cx, handle, |window, _| {
        assert_eq!(
            label(window, "connect-reader-0-connection"),
            Some(transferring())
        );
    });

    // Opening Connect again keeps the busy reader instead of searching.
    let (again, _) = open(cx);
    frame(cx, again, |window, _| {
        assert!(
            window
                .try_find(states::label("connect", StateKind::Loading))
                .is_none()
        );
        assert_eq!(
            label(window, "connect-reader-0-connection"),
            Some(transferring())
        );
    });

    fake.clear_faults();
    drop(permit);
    wait(cx, handle, |window| {
        label(window, "connect-reader-0-connection") == Some(row("connect.connection.connected"))
    });
}

#[gpui_kit::test]
fn a_wrong_address_says_why(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    fake.inject(FaultRule::new(Fault::Status(404)).on("/api/status"));
    use_fakes(cx, &[], false);
    let (handle, _) = open(cx);
    let empty = states::label("connect", StateKind::Empty);
    wait(cx, handle, |window| {
        window.try_find(empty.clone()).is_some()
    });

    let typed = fake.http_addr().to_string();
    click(cx, handle, "connect-address");
    frame(cx, handle, |window, cx| window.input(&typed, cx));
    click(cx, handle, "connect-add");
    wait(
        cx,
        handle,
        shows(
            "connect-add-problem",
            "connect.problems.not_a_reader.message",
        ),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-add-problem",
            "connect.problems.not_a_reader.message",
            language,
        );
    });

    click(cx, handle, "connect-address");
    frame(cx, handle, |window, cx| {
        window.press("end", cx);
        for _ in 0..typed.len() {
            window.press("backspace", cx);
        }
        window.input("a b", cx);
    });
    click(cx, handle, "connect-add");
    wait(
        cx,
        handle,
        shows(
            "connect-add-problem",
            "connect.problems.invalid_address.message",
        ),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-add-problem",
            "connect.problems.invalid_address.message",
            language,
        );
    });

    // `.invalid` never resolves (RFC 6761).
    click(cx, handle, "connect-address");
    frame(cx, handle, |window, cx| {
        window.press("end", cx);
        for _ in 0.."a b".len() {
            window.press("backspace", cx);
        }
        window.input("no-reader.invalid", cx);
    });
    click(cx, handle, "connect-add");
    wait(
        cx,
        handle,
        shows("connect-add-problem", "connect.problems.no_answer.message"),
    );
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-add-problem",
            "connect.problems.no_answer.message",
            language,
        );
    });
}

#[gpui_kit::test]
fn three_readers_ask_to_choose_one(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fakes = [
        net.fake(1, Profile::x4()),
        net.fake(2, Profile::x3()),
        net.fake(3, Profile::x4_pro()),
    ];
    use_fakes(cx, &[&fakes[0], &fakes[1], &fakes[2]], false);
    let (handle, _) = open(cx);
    wait(cx, handle, |window| {
        window.try_find("connect-reader-2").is_some()
    });
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-notice-readers",
            "connect.notices.several_readers",
            language,
        );
    });
}

#[gpui_kit::test]
fn a_hotspot_reader_warns_about_no_internet(cx: &mut TestAppContext) {
    let net = Net::new(cx);
    let fake = net.fake(1, Profile::x4());
    use_fakes(cx, &[], false);
    let (handle, screen) = open(cx);
    let mut reader = net
        .fakes
        .block_on(identify_address(&fake.http_addr().to_string(), &client()))
        .expect("the fake reader answers");
    reader.status.mode = Some(Mode::Hotspot);
    cx.update(|cx| screen.update(cx, |screen, cx| screen.show_found(vec![reader], cx)));
    wait(cx, handle, found);
    in_both(cx, handle, |window, language| {
        assert_text(
            window,
            "connect-notice-hotspot",
            "connect.notices.hotspot",
            language,
        );
        let found = i18n::text("connect.connection.found_hotspot");
        assert_eq!(
            label(window, "connect-reader-0-connection"),
            Some(value_row("connect.card.connection", &found))
        );
    });
}
