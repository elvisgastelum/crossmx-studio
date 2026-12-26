use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;

/// Counts live holds instead of touching the system.
#[derive(Clone, Default)]
struct FakeInhibitor {
    live: Arc<AtomicUsize>,
    taken: Arc<AtomicUsize>,
}

struct FakeHold(Arc<AtomicUsize>);

impl Drop for FakeHold {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Inhibitor for FakeInhibitor {
    fn hold(&mut self) -> Option<Box<dyn Any>> {
        self.live.fetch_add(1, Ordering::SeqCst);
        self.taken.fetch_add(1, Ordering::SeqCst);
        Some(Box::new(FakeHold(Arc::clone(&self.live))))
    }
}

struct FakeProbe(Result<ReaderId, ProbeError>);

impl IdentityProbe for FakeProbe {
    fn read_identity(&self) -> BoxFuture<'_, Result<ReaderId, ProbeError>> {
        Box::pin(async move { self.0.clone() })
    }
}

fn reader(name: &str) -> ReaderId {
    ReaderId(name.to_owned())
}

fn gate() -> Gate {
    Gate::new(
        reader("reader-a"),
        KeepAwake::with(FakeInhibitor::default()),
    )
}

fn labels(list: &[OperationInfo]) -> Vec<&str> {
    list.iter().map(|info| info.label.as_str()).collect()
}

/// Waits until the queue holds `count` operations.
async fn queued(gate: &Gate, count: usize) {
    let mut snapshot = gate.subscribe();
    let wait = snapshot.wait_for(|now| now.queued.len() == count);
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .expect("queue length reached")
        .expect("gate alive");
}

/// The hold thread applies changes asynchronously; poll for the value.
async fn live_holds(fake: &FakeInhibitor, expected: usize) {
    for _ in 0..500 {
        if fake.live.load(Ordering::SeqCst) == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!(
        "expected {expected} live holds, found {}",
        fake.live.load(Ordering::SeqCst)
    );
}

#[tokio::test]
async fn waiting_operations_run_in_arrival_order() {
    let gate = gate();
    let first = gate.begin(OperationKind::Action, "first").await;
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut tasks = Vec::new();
    for (at, label) in ["second", "third", "fourth"].into_iter().enumerate() {
        let (gate_for_task, order) = (gate.clone(), Arc::clone(&order));
        tasks.push(tokio::spawn(async move {
            let _permit = gate_for_task.begin(OperationKind::Action, label).await;
            order.lock().unwrap().push(label);
        }));
        queued(&gate, at + 1).await;
    }
    let snapshot = gate.snapshot();
    assert_eq!(
        snapshot.running.as_ref().map(|r| r.label.as_str()),
        Some("first")
    );
    assert_eq!(labels(&snapshot.queued), ["second", "third", "fourth"]);

    drop(first);
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(*order.lock().unwrap(), ["second", "third", "fourth"]);
    assert_eq!(gate.snapshot(), GateSnapshot::default());
}

#[tokio::test]
async fn cancelled_waiter_leaves_the_queue() {
    let gate = gate();
    let first = gate.begin(OperationKind::Action, "first").await;
    let waiting = tokio::spawn({
        let gate = gate.clone();
        async move {
            let _permit = gate.begin(OperationKind::Transfer, "cancelled").await;
        }
    });
    queued(&gate, 1).await;
    waiting.abort();
    let _ = waiting.await;
    assert!(gate.snapshot().queued.is_empty());

    drop(first);
    assert_eq!(gate.snapshot(), GateSnapshot::default());
    let next = gate.begin(OperationKind::Action, "next").await;
    assert_eq!(next.info().label, "next");
}

#[tokio::test(flavor = "current_thread")]
async fn waiter_cancelled_after_its_turn_came_passes_it_on() {
    let gate = gate();
    let first = gate.begin(OperationKind::Action, "first").await;
    let spawn_waiter = |label: &'static str| {
        let gate = gate.clone();
        tokio::spawn(async move {
            let _permit = gate.begin(OperationKind::Action, label).await;
        })
    };
    let second = spawn_waiter("second");
    queued(&gate, 1).await;
    let third = spawn_waiter("third");
    queued(&gate, 2).await;

    // On one thread, "second" gets the turn but never runs before the abort.
    drop(first);
    assert_eq!(
        gate.snapshot().running.map(|r| r.label),
        Some("second".to_owned())
    );
    second.abort();
    let _ = second.await;
    third.await.unwrap();
    assert_eq!(gate.snapshot(), GateSnapshot::default());
}

#[tokio::test]
async fn firmware_install_and_transfer_lock_each_other_out() {
    let gate = gate();
    let install = gate.begin(OperationKind::FirmwareInstall, "install").await;
    let transfer = tokio::spawn({
        let gate = gate.clone();
        async move { gate.begin(OperationKind::Transfer, "transfer").await }
    });
    queued(&gate, 1).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(
        !transfer.is_finished(),
        "transfer started during the install"
    );

    drop(install);
    let transfer = transfer.await.unwrap();
    assert_eq!(transfer.info().kind, OperationKind::Transfer);
    let blocked = tokio::time::timeout(
        Duration::from_millis(20),
        gate.begin(OperationKind::FirmwareInstall, "install again"),
    )
    .await;
    assert!(blocked.is_err(), "install started during the transfer");
}

#[tokio::test]
async fn write_checks_the_identity_first() {
    let gate = gate();
    let same = FakeProbe(Ok(reader("reader-a")));
    let permit = gate
        .begin_write(OperationKind::Action, "rename", &same)
        .await
        .expect("same reader");
    drop(permit);

    let other = FakeProbe(Ok(reader("reader-b")));
    let refused = gate
        .begin_write(OperationKind::Transfer, "upload", &other)
        .await;
    assert_eq!(
        refused.err(),
        Some(GateError::DifferentReader {
            expected: reader("reader-a"),
            found: reader("reader-b"),
        })
    );
    assert_eq!(gate.snapshot(), GateSnapshot::default(), "gate freed");

    let silent = FakeProbe(Err(ProbeError("timed out".into())));
    let refused = gate
        .begin_write(OperationKind::Action, "delete", &silent)
        .await;
    assert!(matches!(refused, Err(GateError::IdentityUnavailable(_))));
}

#[tokio::test]
async fn long_task_stops_when_the_reader_changes_mid_way() {
    let gate = gate();
    let permit = gate
        .begin_write(
            OperationKind::Transfer,
            "upload",
            &FakeProbe(Ok(reader("reader-a"))),
        )
        .await
        .unwrap();
    let swapped = FakeProbe(Ok(reader("reader-b")));
    assert!(matches!(
        permit.confirm_identity(&swapped).await,
        Err(GateError::DifferentReader { .. })
    ));
}

#[tokio::test]
async fn status_polling_waits_while_the_gate_is_held() {
    let gate = gate();
    drop(gate.begin_poll().await);

    let permit = gate.begin(OperationKind::Transfer, "upload").await;
    let paused = tokio::time::timeout(Duration::from_millis(20), gate.begin_poll()).await;
    assert!(paused.is_err(), "polling ran during a task");

    let poll = tokio::spawn({
        let gate = gate.clone();
        async move { drop(gate.begin_poll().await) }
    });
    drop(permit);
    tokio::time::timeout(Duration::from_secs(5), poll)
        .await
        .expect("polling resumed")
        .unwrap();
}

#[tokio::test]
async fn task_started_during_a_poll_waits_for_it() {
    let gate = gate();
    let poll = gate.begin_poll().await;
    let install = tokio::spawn({
        let gate = gate.clone();
        async move { gate.begin(OperationKind::FirmwareInstall, "install").await }
    });
    queued(&gate, 1).await;
    assert!(gate.snapshot().running.is_none(), "poll is not shown");
    let second_poll = tokio::time::timeout(Duration::from_millis(20), gate.begin_poll()).await;
    assert!(second_poll.is_err(), "a second poll ran beside the first");

    drop(poll);
    let install = tokio::time::timeout(Duration::from_secs(5), install)
        .await
        .expect("install started after the poll")
        .unwrap();
    assert_eq!(install.info().label, "install");
}

#[tokio::test]
async fn computer_stays_awake_only_during_long_tasks() {
    let fake = FakeInhibitor::default();
    let gates = Gates::new(KeepAwake::with(fake.clone()));
    let (a, b) = (gates.gate(&reader("a")), gates.gate(&reader("b")));

    let action = a.begin(OperationKind::Action, "rename").await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    live_holds(&fake, 0).await;
    drop(action);

    let install = a.begin(OperationKind::FirmwareInstall, "install").await;
    let transfer = b.begin(OperationKind::Transfer, "upload").await;
    live_holds(&fake, 1).await;
    drop(install);
    tokio::time::sleep(Duration::from_millis(20)).await;
    live_holds(&fake, 1).await;
    drop(transfer);
    live_holds(&fake, 0).await;
    assert_eq!(
        fake.taken.load(Ordering::SeqCst),
        1,
        "one hold for both tasks"
    );
}

#[test]
fn each_reader_has_its_own_gate() {
    let gates = Gates::new(KeepAwake::with(FakeInhibitor::default()));
    let a = gates.gate(&reader("a"));
    assert!(Arc::ptr_eq(&a.inner, &gates.gate(&reader("a")).inner));
    assert!(!Arc::ptr_eq(&a.inner, &gates.gate(&reader("b")).inner));
}
