//! The app's one tokio runtime. Network and USB work runs on it; results
//! reach the UI through a channel that a gpui `cx.spawn` task awaits.
//!
//! Work is cancelled when its [`Work`] handle is dropped, so a screen that
//! keeps the handle in a field cancels its work when it closes.

use std::future::Future;
use std::io;

use gpui::{Context, Task};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

/// Owns the tokio runtime. The app creates one at start and keeps it until
/// it quits. Drop it on a thread that is not running async code.
pub struct Runtime {
    inner: tokio::runtime::Runtime,
}

impl Runtime {
    pub fn new() -> io::Result<Self> {
        let inner = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("studio-worker")
            .enable_all()
            .build()?;
        Ok(Self { inner })
    }

    pub fn handle(&self) -> Handle {
        Handle(self.inner.handle().clone())
    }
}

/// A cheap, cloneable way to start work on the runtime. The app sets it as a
/// global at start: screens read it with `cx.global::<Handle>()`.
#[derive(Clone)]
pub struct Handle(tokio::runtime::Handle);

impl gpui::Global for Handle {}

impl Handle {
    /// Runs `future` on the runtime until it ends or the returned handle drops.
    pub fn spawn<F>(&self, future: F) -> Work
    where
        F: Future<Output = ()> + Send + 'static,
    {
        Work {
            abort: self.0.spawn(future).abort_handle(),
            _ui: None,
        }
    }

    /// Runs `work` with a sender; the caller reads what it sends from the
    /// receiver. The receiver ends when the work ends or is cancelled.
    pub fn stream<T, F, Fut>(&self, work: F) -> (Work, mpsc::UnboundedReceiver<T>)
    where
        T: Send + 'static,
        F: FnOnce(mpsc::UnboundedSender<T>) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (sender, receiver) = mpsc::unbounded_channel();
        (self.spawn(work(sender)), receiver)
    }

    /// Runs `work` on the runtime and hands each message it sends to
    /// `on_message` on the UI thread. Keep the returned [`Work`] in the view:
    /// dropping it, or closing the view, stops both sides.
    pub fn run_for<V, T, F, Fut, M>(&self, cx: &mut Context<V>, work: F, mut on_message: M) -> Work
    where
        V: 'static,
        T: Send + 'static,
        F: FnOnce(mpsc::UnboundedSender<T>) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
        M: FnMut(&mut V, T, &mut Context<V>) + 'static,
    {
        let (mut handle, mut receiver) = self.stream(work);
        let ui = cx.spawn(async move |view, cx| {
            while let Some(message) = receiver.recv().await {
                let delivered = view.update(cx, |view, cx| on_message(view, message, cx));
                if delivered.is_err() {
                    break;
                }
            }
        });
        handle._ui = Some(ui);
        handle
    }
}

/// Running work. Dropping it cancels the work at its next `.await`.
#[must_use = "dropping Work cancels it"]
pub struct Work {
    abort: AbortHandle,
    /// The UI side of [`Handle::run_for`]; gpui cancels it on drop.
    _ui: Option<Task<()>>,
}

impl Work {
    pub fn is_finished(&self) -> bool {
        self.abort.is_finished()
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc as std_mpsc;
    use std::time::Duration;

    use super::*;

    /// Reports through a std channel when the task's future is dropped.
    struct DropSignal(std_mpsc::Sender<()>);

    impl Drop for DropSignal {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn dropping_work_cancels_it() {
        let runtime = Runtime::new().expect("runtime");
        let (dropped_tx, dropped) = std_mpsc::channel();
        let (started_tx, started) = std_mpsc::channel();
        let work = runtime.handle().spawn(async move {
            let _signal = DropSignal(dropped_tx);
            let _ = started_tx.send(());
            std::future::pending::<()>().await;
        });
        started.recv_timeout(WAIT).expect("work started");
        drop(work);
        dropped.recv_timeout(WAIT).expect("work cancelled");
    }

    #[test]
    fn stream_delivers_messages_in_order_then_ends() {
        let runtime = Runtime::new().expect("runtime");
        let (work, mut receiver) = runtime.handle().stream(|sender| async move {
            for step in 1..=3 {
                let _ = sender.send(step);
            }
        });
        let received = runtime.inner.block_on(async move {
            let mut all = Vec::new();
            while let Some(step) = receiver.recv().await {
                all.push(step);
            }
            all
        });
        assert_eq!(received, [1, 2, 3]);
        drop(work);
    }

    #[test]
    fn closing_the_owner_ends_the_stream() {
        // A screen keeps its Work; dropping the screen must close the stream.
        struct Screen {
            _work: Work,
        }
        let runtime = Runtime::new().expect("runtime");
        let (work, mut receiver) = runtime.handle().stream(|sender| async move {
            let _ = sender.send("first");
            std::future::pending::<()>().await;
        });
        let screen = Screen { _work: work };
        let first = runtime.inner.block_on(receiver.recv());
        assert_eq!(first, Some("first"));
        drop(screen);
        let after = runtime
            .inner
            .block_on(async { tokio::time::timeout(WAIT, receiver.recv()).await });
        assert_eq!(after, Ok(None));
    }
}
