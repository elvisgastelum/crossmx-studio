//! Finds readers, reads their status and remembers the reader the user chose.
//!
//! Status requests go through the reader's gate (`services::operations`): a
//! running transfer is the live signal, so no status request is sent while one
//! runs (`docs/webserver-endpoints.md` in crossmx-reader, "Transfer progress
//! and status polling"). The reader serves one request at a time and answers
//! nothing else during a transfer.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global};
use studio_protocol::client::{ClientOptions, Error};
use studio_protocol::discovery::{self, Identity, Reader, Source};
use studio_protocol::status::{Mode, Status};

use crate::services::operations::{
    BoxFuture, Gate, Gates, IdentityProbe, KeepAwake, OperationInfo, OperationKind, ProbeError,
    ReaderId,
};

/// How the app searches and talks to readers. A global; tests replace it.
#[derive(Clone)]
pub struct Options {
    pub search: discovery::Options,
    pub client: ClientOptions,
    /// Whether the system blocks this app from the local network.
    pub local_network_blocked: fn() -> bool,
    /// How often the chosen reader is asked for its status.
    pub poll_every: Duration,
}

/// How often the chosen reader is asked for its status. A reader that closes
/// File Transfer, sleeps or loses Wi-Fi leaves the network, so the next poll
/// fails at the connect timeout (3 s): it shows as gone within 8 s. If it
/// leaves while answering a poll, that poll first ends as busy (5 s request
/// timeout) and the next one finds it gone, within about 13 s. One small
/// request every 5 s leaves the reader free for other work.
pub const POLL_EVERY: Duration = Duration::from_secs(5);

/// Polls stop after this many busy answers in a row, until a check by the
/// user gets an answer. A reader busy with a transfer from elsewhere accepts
/// each poll but answers none, and it queues at most 4 connections; a fifth
/// would fail as if the reader were gone. Meanwhile it shows as busy, even if
/// it then leaves.
pub const MAX_UNANSWERED: u8 = 3;

impl Default for Options {
    fn default() -> Self {
        Self {
            search: discovery::Options::default(),
            client: ClientOptions::default(),
            local_network_blocked,
            poll_every: POLL_EVERY,
        }
    }
}

impl Global for Options {}

/// The options in use: the global, or the defaults.
pub fn options(cx: &App) -> Options {
    cx.try_global::<Options>().cloned().unwrap_or_default()
}

/// The reader the user chose to manage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub id: ReaderId,
    pub name: String,
    /// As last seen, so a reader busy with a transfer keeps its card.
    pub reader: Reader,
}

/// The app's readers: one gate each, and the chosen one.
struct Connections {
    gates: Arc<Gates>,
    selected: Option<Selected>,
    /// The chosen reader stopped answering at its last check.
    gone: bool,
    /// Checks of the chosen reader in a row that got no answer: busy, still
    /// running or dropped. A busy reader may have queued each one.
    unanswered: u8,
}

impl Default for Connections {
    fn default() -> Self {
        Self {
            gates: Arc::new(Gates::new(KeepAwake::system())),
            selected: None,
            gone: false,
            unanswered: 0,
        }
    }
}

impl Global for Connections {}

/// Every reader's gate, shared by all screens.
pub fn gates(cx: &mut App) -> Arc<Gates> {
    Arc::clone(&cx.default_global::<Connections>().gates)
}

/// The reader action screens work on, if the user chose one.
pub fn selected(cx: &App) -> Option<Selected> {
    cx.try_global::<Connections>()
        .and_then(|connections| connections.selected.clone())
}

/// Choosing the same reader again keeps what its checks found, so the busy
/// count still limits the requests it queues.
pub fn select(reader: &Reader, cx: &mut App) {
    let id = reader_id(reader);
    let connections = cx.default_global::<Connections>();
    if connections
        .selected
        .as_ref()
        .is_none_or(|selected| selected.id != id)
    {
        connections.gone = false;
        connections.unanswered = 0;
    }
    connections.selected = Some(Selected {
        id,
        name: name(reader),
        reader: reader.clone(),
    });
}

/// Whether the chosen reader stopped answering at its last check.
pub fn gone(cx: &App) -> bool {
    cx.try_global::<Connections>()
        .is_some_and(|connections| connections.selected.is_some() && connections.gone)
}

/// Whether polls of the chosen reader wait for a check by the user
/// ([`MAX_UNANSWERED`]).
pub fn polls_paused(cx: &App) -> bool {
    cx.try_global::<Connections>()
        .is_some_and(|connections| connections.unanswered >= MAX_UNANSWERED)
}

/// Counts a check of `id` as unanswered until it gets an answer, so a check
/// dropped while a busy reader holds its connection still counts.
pub fn checking(id: &ReaderId, cx: &mut App) {
    let connections = cx.default_global::<Connections>();
    if connections
        .selected
        .as_ref()
        .is_some_and(|selected| selected.id == *id)
    {
        connections.unanswered = connections.unanswered.saturating_add(1);
    }
}

/// Notes what a check of `id` found when it is the chosen reader, so every
/// screen sees it. A busy reader or a running transfer is not gone. Returns
/// whether [`gone`] changed.
pub fn record(id: &ReaderId, check: &Check, cx: &mut App) -> bool {
    let connections = cx.default_global::<Connections>();
    if !connections
        .selected
        .as_ref()
        .is_some_and(|selected| selected.id == *id)
    {
        return false;
    }
    let was = connections.gone;
    match check {
        Check::Answered(now) if reader_id(now) == *id => {
            connections.gone = false;
            connections.unanswered = 0;
        }
        // Another reader answers at the address; the caller forgets the choice.
        Check::Answered(_) => {}
        Check::Transferring(_) => connections.unanswered = 0,
        // It accepted the connection, so it is there. [`checking`] counted it.
        Check::Failed(Problem::Busy) => connections.gone = false,
        Check::Failed(_) => {
            connections.gone = true;
            connections.unanswered = 0;
        }
    }
    was != connections.gone
}

/// The gate key of a reader: what its status says it is. The MAC in a
/// discovery hostname is not used, since the probe cannot read it again. A
/// reader with neither is known by its address; its probe then fails, so
/// nothing is written to it.
pub fn reader_id(reader: &Reader) -> ReaderId {
    status_id(&reader.status).unwrap_or_else(|| ReaderId(format!("address:{}", reader.http)))
}

fn status_id(status: &Status) -> Option<ReaderId> {
    let identity = match (&status.device_id, &status.serial) {
        (Some(id), _) => Identity::DeviceId(id.clone()),
        (None, Some(serial)) => Identity::Serial(serial.clone()),
        (None, None) => return None,
    };
    Some(ReaderId(identity.to_string()))
}

/// Whether any reader runs an operation now. A busy reader answers nothing
/// else, so searches and typed addresses wait until it ends.
pub fn busy(cx: &mut App) -> bool {
    !gates(cx).running().is_empty()
}

/// Makes `reader` the chosen one again when it is, for its newer address.
pub fn refresh_selected(reader: &Reader, cx: &mut App) {
    let Some(selected) = selected(cx).filter(|selected| selected.id == reader_id(reader)) else {
        return;
    };
    // A typed address knows less than discovery did.
    let mut reader = reader.clone();
    if reader.hostname.is_none() {
        reader.hostname = selected.reader.hostname;
    }
    reader.ws_port = reader.ws_port.or(selected.reader.ws_port);
    select(&reader, cx);
    // It just answered.
    let connections = cx.default_global::<Connections>();
    connections.gone = false;
    connections.unanswered = 0;
}

/// Clears the choice when it is `id`, for a reader that no longer answers
/// at its address.
pub fn forget_selected(id: &ReaderId, cx: &mut App) {
    let connections = cx.default_global::<Connections>();
    if connections
        .selected
        .as_ref()
        .is_some_and(|selected| selected.id == *id)
    {
        connections.selected = None;
    }
}

/// The name the reader gives itself on the network, else its address.
pub fn name(reader: &Reader) -> String {
    reader
        .hostname
        .clone()
        .unwrap_or_else(|| reader.http.ip().to_string())
}

/// The computer reaches the reader through the reader's own hotspot, which
/// has no internet.
pub fn on_hotspot(reader: &Reader) -> bool {
    reader.status.mode == Some(Mode::Hotspot) || reader.sources.contains(&Source::Hotspot)
}

/// Wi-Fi signal strength, from the reader's `rssi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Strong,
    Good,
    Weak,
    /// Hotspot mode reports 0; older firmware sends nothing.
    Unknown,
}

pub fn signal(reader: &Reader) -> Signal {
    match reader.status.rssi {
        Some(0) | None => Signal::Unknown,
        Some(dbm) if dbm >= -60 => Signal::Strong,
        Some(dbm) if dbm >= -70 => Signal::Good,
        Some(_) => Signal::Weak,
    }
}

/// What went wrong, as the user can act on it. Each one has a message and a
/// next step in `locales/connect/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A reader that answered before cannot be reached. Back on the reader,
    /// sleep and lost Wi-Fi all look the same, so one message names all three.
    StoppedAnswering,
    /// The connection broke in another way.
    ConnectionLost,
    /// The reader accepted the connection but did not answer in time.
    Busy,
    /// Something answered at a typed address, but not as a reader does.
    NotAReader,
    /// Nothing answered at a typed address.
    NoAnswer,
    /// The typed text is not an address.
    InvalidAddress,
    /// macOS Local Network privacy blocks the app.
    LocalNetworkBlocked,
}

impl Problem {
    /// The key segment under `connect.problems.`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::StoppedAnswering => "stopped_answering",
            Self::ConnectionLost => "connection_lost",
            Self::Busy => "busy",
            Self::NotAReader => "not_a_reader",
            Self::NoAnswer => "no_answer",
            Self::InvalidAddress => "invalid_address",
            Self::LocalNetworkBlocked => "local_network_blocked",
        }
    }

    pub const ALL: [Problem; 7] = [
        Self::StoppedAnswering,
        Self::ConnectionLost,
        Self::Busy,
        Self::NotAReader,
        Self::NoAnswer,
        Self::InvalidAddress,
        Self::LocalNetworkBlocked,
    ];
}

/// The problem a request error means. `known` is true for a reader that
/// answered before.
pub fn problem(error: &Error, known: bool) -> Problem {
    match error {
        Error::FileScreenClosed => Problem::StoppedAnswering,
        Error::Timeout if known => Problem::Busy,
        Error::Timeout | Error::Unreachable | Error::NameNotFound(_) => Problem::NoAnswer,
        // A known reader that answers with an error is still a reader.
        Error::HttpStatus(_) | Error::Network(_) if known => Problem::ConnectionLost,
        // A closed port answered: the host is up, but no reader listens.
        Error::Refused | Error::NotAReader(_) | Error::HttpStatus(_) => Problem::NotAReader,
        Error::InvalidAddress(_) => Problem::InvalidAddress,
        Error::Network(_) => Problem::NoAnswer,
    }
}

/// Searches with `options`. When nothing is found and the system blocks the
/// local network, says so instead of "no reader".
pub async fn search(options: &Options) -> Result<Vec<Reader>, Problem> {
    let readers = discovery::find_readers(&options.search).await;
    if readers.is_empty() && (options.local_network_blocked)() {
        return Err(Problem::LocalNetworkBlocked);
    }
    Ok(readers)
}

/// Reads the reader at a typed address or name.
pub async fn add(text: &str, options: &Options) -> Result<Reader, Problem> {
    discovery::identify_address(text, &options.client)
        .await
        .map_err(|error| match problem(&error, false) {
            Problem::NoAnswer if (options.local_network_blocked)() => Problem::LocalNetworkBlocked,
            other => other,
        })
}

/// The result of one connection check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The reader answered with its current status.
    Answered(Box<Reader>),
    /// A transfer runs: it is the live signal, so nothing was asked.
    Transferring(OperationInfo),
    Failed(Problem),
}

/// The transfer running on the gate, if any.
pub fn transfer(gate: &Gate) -> Option<OperationInfo> {
    gate.snapshot()
        .running
        .filter(|running| running.kind == OperationKind::Transfer)
}

/// Asks a known reader for its status once, while holding its gate.
pub async fn check(reader: &Reader, gate: &Gate, options: &ClientOptions) -> Check {
    if let Some(running) = transfer(gate) {
        return Check::Transferring(running);
    }
    let client = match reader.client(options) {
        Ok(client) => client,
        Err(error) => return Check::Failed(problem(&error, true)),
    };
    // Another operation may hold the gate; wait at most one request time.
    let Ok(_poll) = tokio::time::timeout(options.timeout, gate.begin_poll()).await else {
        return match transfer(gate) {
            Some(running) => Check::Transferring(running),
            None => Check::Failed(Problem::Busy),
        };
    };
    match client.status().await {
        Ok(status) => {
            let mut now = reader.clone();
            now.status = status;
            Check::Answered(Box::new(now))
        }
        Err(error) => Check::Failed(problem(&error, true)),
    }
}

/// Reads a reader's identity for the gate's check before each write.
pub struct ReaderProbe {
    reader: Reader,
    options: ClientOptions,
}

impl ReaderProbe {
    pub fn new(reader: Reader, options: ClientOptions) -> Self {
        Self { reader, options }
    }
}

impl IdentityProbe for ReaderProbe {
    fn read_identity(&self) -> BoxFuture<'_, Result<ReaderId, ProbeError>> {
        Box::pin(async move {
            let client = self
                .reader
                .client(&self.options)
                .map_err(|error| ProbeError(error.to_string()))?;
            let status = client
                .status()
                .await
                .map_err(|error| ProbeError(error.to_string()))?;
            status_id(&status).ok_or_else(|| ProbeError("the reader did not say who it is".into()))
        })
    }
}

/// macOS answers a broadcast with "No route to host" (`EHOSTUNREACH`) when
/// Local Network privacy blocks the app (Apple TN3179 and developer forum
/// thread 765285). A broadcast needs no reply and no route lookup, so on an
/// allowed network it is sent. The first send can report success, so try twice.
#[cfg(target_os = "macos")]
fn local_network_blocked() -> bool {
    const EHOSTUNREACH: i32 = 65;
    let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") else {
        return false;
    };
    if socket.set_broadcast(true).is_err() {
        return false;
    }
    let target = (std::net::Ipv4Addr::BROADCAST, discovery::DISCOVERY_PORT);
    (0..2).any(|_| {
        socket
            .send_to(discovery::DISCOVERY_REQUEST, target)
            .is_err_and(|error| error.raw_os_error() == Some(EHOSTUNREACH))
    })
}

#[cfg(not(target_os = "macos"))]
fn local_network_blocked() -> bool {
    false
}

#[cfg(test)]
mod tests;
