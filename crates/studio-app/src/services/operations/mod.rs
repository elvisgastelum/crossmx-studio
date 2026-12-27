//! One task per reader.
//!
//! Every reader has a [`Gate`]. One operation holds it at a time; the others
//! wait in a first-in, first-out queue that the UI can show. Firmware install
//! and transfers are long tasks: they keep the computer awake, and since both
//! need the gate they never run together. A status poll waits until the gate
//! is free and holds it while it runs. Before a write, the gate reads the reader's identity again and
//! stops when a different reader answers.

mod keep_awake;

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{oneshot, watch};

use keep_awake::AwakeGuard;
pub use keep_awake::{Inhibitor, KeepAwake, SystemInhibitor};

/// What a reader says it is. The gate compares it before every write.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReaderId(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperationKind {
    FirmwareInstall,
    Transfer,
    /// A short action, such as deleting or renaming a file.
    Action,
}

impl OperationKind {
    /// Long tasks keep the computer awake while they run.
    pub fn is_long(self) -> bool {
        matches!(self, Self::FirmwareInstall | Self::Transfer)
    }
}

/// Unique within one gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OperationId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationInfo {
    pub id: OperationId,
    pub kind: OperationKind,
    pub label: String,
}

/// What the UI shows for one reader: the running operation and the queue.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GateSnapshot {
    pub running: Option<OperationInfo>,
    /// In the order they will run.
    pub queued: Vec<OperationInfo>,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Asks the reader who it is. The connection to a reader implements it.
pub trait IdentityProbe: Send + Sync {
    fn read_identity(&self) -> BoxFuture<'_, Result<ReaderId, ProbeError>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeError(pub String);

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProbeError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GateError {
    /// Another reader answers at this reader's address.
    DifferentReader { expected: ReaderId, found: ReaderId },
    /// The reader did not say who it is, so nothing was written.
    IdentityUnavailable(ProbeError),
}

impl fmt::Display for GateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DifferentReader { .. } => f.write_str("a different reader answered"),
            Self::IdentityUnavailable(error) => {
                write!(f, "could not check which reader answered: {error}")
            }
        }
    }
}

impl std::error::Error for GateError {}

/// One gate per reader, shared by every screen.
pub struct Gates {
    awake: Arc<KeepAwake>,
    gates: Mutex<HashMap<ReaderId, Gate>>,
}

impl Gates {
    pub fn new(awake: Arc<KeepAwake>) -> Self {
        Self {
            awake,
            gates: Mutex::new(HashMap::new()),
        }
    }

    /// The reader's gate, created on first use.
    pub fn gate(&self, reader: &ReaderId) -> Gate {
        let mut gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        gates
            .entry(reader.clone())
            .or_insert_with(|| Gate::new(reader.clone(), Arc::clone(&self.awake)))
            .clone()
    }

    /// The operations running now, one per busy reader.
    pub fn running(&self) -> Vec<(ReaderId, OperationInfo)> {
        let gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        gates
            .iter()
            .filter_map(|(id, gate)| gate.snapshot().running.map(|info| (id.clone(), info)))
            .collect()
    }
}

/// The one-task-at-a-time rule for one reader. Clones share the same gate.
#[derive(Clone)]
pub struct Gate {
    inner: Arc<Inner>,
}

struct Inner {
    reader: ReaderId,
    awake: Arc<KeepAwake>,
    queue: Mutex<Queue>,
    snapshot: watch::Sender<GateSnapshot>,
}

#[derive(Default)]
struct Queue {
    next_id: u64,
    running: Option<OperationInfo>,
    waiting: VecDeque<Waiter>,
    /// A status poll holds the gate; it is not shown in the snapshot.
    polling: bool,
}

struct Waiter {
    info: OperationInfo,
    grant: oneshot::Sender<()>,
}

impl Gate {
    /// Private: every gate comes from [`Gates::gate`], so a reader has one.
    fn new(reader: ReaderId, awake: Arc<KeepAwake>) -> Self {
        Self {
            inner: Arc::new(Inner {
                reader,
                awake,
                queue: Mutex::new(Queue::default()),
                snapshot: watch::Sender::new(GateSnapshot::default()),
            }),
        }
    }

    pub fn reader(&self) -> &ReaderId {
        &self.inner.reader
    }

    pub fn snapshot(&self) -> GateSnapshot {
        self.inner.snapshot.borrow().clone()
    }

    /// Changes whenever an operation starts, ends, joins or leaves the queue.
    pub fn subscribe(&self) -> watch::Receiver<GateSnapshot> {
        self.inner.snapshot.subscribe()
    }

    /// Waits for this operation's turn. Dropping the future leaves the queue.
    pub async fn begin(&self, kind: OperationKind, label: impl Into<String>) -> Permit {
        let (info, granted) = {
            let mut queue = self.inner.lock();
            queue.next_id += 1;
            let info = OperationInfo {
                id: OperationId(queue.next_id),
                kind,
                label: label.into(),
            };
            if queue.is_free() {
                queue.running = Some(info.clone());
                self.inner.publish(&queue);
                drop(queue);
                return self.permit(info);
            }
            let (grant, granted) = oneshot::channel();
            queue.waiting.push_back(Waiter {
                info: info.clone(),
                grant,
            });
            self.inner.publish(&queue);
            (info, granted)
        };
        let mut place = Place {
            inner: &self.inner,
            id: info.id,
            armed: true,
        };
        // The sender is only dropped after a grant or when `place` removes
        // this waiter, so an error here cannot happen while we still wait.
        let _ = granted.await;
        place.armed = false;
        self.permit(info)
    }

    /// Waits for the turn, then checks that the expected reader still
    /// answers. Use it for every operation that writes to the reader.
    pub async fn begin_write(
        &self,
        kind: OperationKind,
        label: impl Into<String>,
        probe: &dyn IdentityProbe,
    ) -> Result<Permit, GateError> {
        let permit = self.begin(kind, label).await;
        permit.confirm_identity(probe).await?;
        Ok(permit)
    }

    /// Waits until no operation runs or waits, then holds the gate for one
    /// status poll. An operation that arrives during the poll waits for the
    /// guard to drop, so give every poll a timeout.
    pub async fn begin_poll(&self) -> PollGuard {
        // Subscribed before the check, so a change after it is not missed.
        let mut changes = self.inner.snapshot.subscribe();
        loop {
            {
                let mut queue = self.inner.lock();
                if queue.is_free() {
                    queue.polling = true;
                    return PollGuard {
                        inner: Arc::clone(&self.inner),
                    };
                }
            }
            // The sender lives in `inner`, which `self` keeps alive.
            let _ = changes.changed().await;
        }
    }

    fn permit(&self, info: OperationInfo) -> Permit {
        let awake = info.kind.is_long().then(|| self.inner.awake.begin());
        Permit {
            inner: Arc::clone(&self.inner),
            info,
            _awake: awake,
        }
    }
}

impl Queue {
    fn is_free(&self) -> bool {
        self.running.is_none() && self.waiting.is_empty() && !self.polling
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn publish(&self, queue: &Queue) {
        self.snapshot.send_replace(GateSnapshot {
            running: queue.running.clone(),
            queued: queue.waiting.iter().map(|w| w.info.clone()).collect(),
        });
    }

    /// Ends the running operation and hands the gate to the next waiter.
    fn finish(&self, queue: &mut Queue) {
        queue.running = None;
        self.grant_next(queue);
    }

    /// Gives a free gate to the first waiter, and always publishes, so a
    /// waiting poll also sees the change.
    fn grant_next(&self, queue: &mut Queue) {
        if queue.polling || queue.running.is_some() {
            self.publish(queue);
            return;
        }
        while let Some(next) = queue.waiting.pop_front() {
            queue.running = Some(next.info);
            if next.grant.send(()).is_ok() {
                break;
            }
            queue.running = None;
        }
        self.publish(queue);
    }
}

/// A place in the queue, given up if the waiting future is dropped.
struct Place<'a> {
    inner: &'a Inner,
    id: OperationId,
    armed: bool,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut queue = self.inner.lock();
        if let Some(at) = queue.waiting.iter().position(|w| w.info.id == self.id) {
            queue.waiting.remove(at);
            self.inner.publish(&queue);
        } else if queue.running.as_ref().is_some_and(|r| r.id == self.id) {
            // Granted, but cancelled before it started: pass the turn on.
            self.inner.finish(&mut queue);
        }
    }
}

/// Holds the gate for one status poll. Dropping it frees the gate.
pub struct PollGuard {
    inner: Arc<Inner>,
}

impl Drop for PollGuard {
    fn drop(&mut self) {
        let mut queue = self.inner.lock();
        queue.polling = false;
        self.inner.grant_next(&mut queue);
    }
}

/// The right to run one operation on the reader. Dropping it frees the gate.
pub struct Permit {
    inner: Arc<Inner>,
    info: OperationInfo,
    _awake: Option<AwakeGuard>,
}

impl Permit {
    pub fn info(&self) -> &OperationInfo {
        &self.info
    }

    /// Reads the reader's identity again. Long tasks call it before each
    /// write, for example before each file of a transfer.
    pub async fn confirm_identity(&self, probe: &dyn IdentityProbe) -> Result<(), GateError> {
        let found = probe
            .read_identity()
            .await
            .map_err(GateError::IdentityUnavailable)?;
        if found == self.inner.reader {
            Ok(())
        } else {
            Err(GateError::DifferentReader {
                expected: self.inner.reader.clone(),
                found,
            })
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut queue = self.inner.lock();
        if queue.running.as_ref().is_some_and(|r| r.id == self.info.id) {
            self.inner.finish(&mut queue);
        }
    }
}

#[cfg(test)]
mod tests;
