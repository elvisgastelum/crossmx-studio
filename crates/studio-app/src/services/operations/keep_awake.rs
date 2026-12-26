//! Keeps the computer awake while at least one long task runs.
//!
//! The system hold is taken and released on one dedicated thread: on Windows
//! it is a per-thread setting, and on Linux taking it is a blocking D-Bus
//! call that must not run on an async worker.

use std::any::Any;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

/// Takes a system hold that keeps the computer awake until it is dropped.
pub trait Inhibitor: Send + 'static {
    /// Returns `None` when the system refused; the task then runs anyway.
    fn hold(&mut self) -> Option<Box<dyn Any>>;
}

/// The real hold on macOS, Windows and Linux.
pub struct SystemInhibitor;

impl Inhibitor for SystemInhibitor {
    fn hold(&mut self) -> Option<Box<dyn Any>> {
        let created = keepawake::Builder::default()
            .idle(true)
            .reason("A reader task is running")
            .app_name("CrossMX Studio")
            .app_reverse_domain("io.github.elvisgastelum.crossmx-studio")
            .create();
        match created {
            Ok(awake) => Some(Box::new(awake)),
            Err(error) => {
                log::warn!("could not keep the computer awake: {error}");
                None
            }
        }
    }
}

/// Counts long tasks across all readers and holds the system awake while
/// the count is above zero.
pub struct KeepAwake {
    /// Long tasks running now, and the channel to the hold thread.
    state: Mutex<State>,
}

struct State {
    running: usize,
    /// `None` when the hold thread could not start.
    hold: Option<mpsc::Sender<bool>>,
}

impl KeepAwake {
    pub fn system() -> Arc<Self> {
        Self::with(SystemInhibitor)
    }

    pub fn with(mut inhibitor: impl Inhibitor) -> Arc<Self> {
        let (sender, wanted) = mpsc::channel::<bool>();
        let started = std::thread::Builder::new()
            .name("studio-keep-awake".into())
            .spawn(move || {
                let mut held = None;
                // Ends when the KeepAwake drops its sender.
                while let Ok(awake) = wanted.recv() {
                    if !awake {
                        held = None;
                    } else if held.is_none() {
                        held = inhibitor.hold();
                    }
                }
            });
        let hold = match started {
            Ok(_) => Some(sender),
            Err(error) => {
                log::warn!("keep-awake thread did not start: {error}");
                None
            }
        };
        Arc::new(Self {
            state: Mutex::new(State { running: 0, hold }),
        })
    }

    /// Marks one long task as running until the returned guard drops.
    pub(super) fn begin(self: &Arc<Self>) -> AwakeGuard {
        self.change(|running| running + 1);
        AwakeGuard(Arc::clone(self))
    }

    fn change(&self, update: impl FnOnce(usize) -> usize) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let before = state.running;
        state.running = update(before);
        let wanted = match (before, state.running) {
            (0, 1) => true,
            (1, 0) => false,
            _ => return,
        };
        // Sent under the lock, so the thread sees changes in order.
        if let Some(hold) = &state.hold {
            let _ = hold.send(wanted);
        }
    }
}

/// One running long task.
pub(super) struct AwakeGuard(Arc<KeepAwake>);

impl Drop for AwakeGuard {
    fn drop(&mut self) {
        self.0.change(|running| running.saturating_sub(1));
    }
}
