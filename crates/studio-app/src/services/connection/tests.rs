use std::any::Any;
use std::time::Duration;

use studio_fake_reader::{FakeReader, Fault, FaultRule, Profile};
use studio_protocol::discovery::{Found, Probe, identify};
use studio_protocol::status::Status;

use super::*;
use crate::services::operations::Inhibitor;

/// Takes no system hold.
struct NoHold;

impl Inhibitor for NoHold {
    fn hold(&mut self) -> Option<Box<dyn Any>> {
        None
    }
}

fn gates() -> Gates {
    Gates::new(KeepAwake::with(NoHold))
}

fn client() -> ClientOptions {
    ClientOptions {
        connect_timeout: Duration::from_millis(500),
        timeout: Duration::from_millis(800),
    }
}

/// Only asks the fake reader's discovery port, never the real network.
fn options_for(fakes: &[&FakeReader]) -> Options {
    Options {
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
        local_network_blocked: || false,
        poll_every: POLL_EVERY,
    }
}

async fn known(fake: &FakeReader) -> Reader {
    identify(
        Found {
            http: fake.http_addr(),
            hostname: Some("CrossPoint-Reader-AABBCCDDEEFF".into()),
            ws_port: None,
            source: Source::Udp,
        },
        &client(),
    )
    .await
    .expect("the fake reader answers")
}

fn reader_with(status: Status, sources: Vec<Source>) -> Reader {
    Reader {
        http: "192.168.4.1:80".parse().unwrap(),
        hostname: None,
        ws_port: None,
        sources,
        status,
    }
}

/// Waits until nothing listens at `addr`: a stopped fake closes its socket a
/// little later, and a connection in between is reset instead of refused.
fn wait_closed(addr: std::net::SocketAddr) {
    for _ in 0..300 {
        if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{addr} still accepts connections");
}

#[test]
fn errors_map_to_problems() {
    let cases = [
        (Error::FileScreenClosed, true, Problem::StoppedAnswering),
        (Error::Timeout, true, Problem::Busy),
        (Error::Timeout, false, Problem::NoAnswer),
        (Error::Unreachable, false, Problem::NoAnswer),
        (Error::NameNotFound("x".into()), false, Problem::NoAnswer),
        (Error::Refused, false, Problem::NotAReader),
        (Error::NotAReader("html".into()), false, Problem::NotAReader),
        (Error::HttpStatus(500), true, Problem::ConnectionLost),
        (Error::HttpStatus(404), false, Problem::NotAReader),
        (Error::Network("reset".into()), false, Problem::NoAnswer),
        (
            Error::InvalidAddress("a b".into()),
            false,
            Problem::InvalidAddress,
        ),
        (
            Error::Network("reset".into()),
            true,
            Problem::ConnectionLost,
        ),
    ];
    for (error, was_known, expected) in cases {
        assert_eq!(problem(&error, was_known), expected, "{error:?}");
    }
}

#[test]
fn hotspot_and_signal() {
    let hotspot = Status {
        mode: Some(Mode::Hotspot),
        rssi: Some(0),
        ..Status::default()
    };
    let reader = reader_with(hotspot, vec![Source::Udp]);
    assert!(on_hotspot(&reader));
    assert_eq!(signal(&reader), Signal::Unknown);
    assert!(on_hotspot(&reader_with(
        Status::default(),
        vec![Source::Hotspot]
    )));
    for (rssi, expected) in [
        (-50, Signal::Strong),
        (-60, Signal::Strong),
        (-65, Signal::Good),
        (-80, Signal::Weak),
    ] {
        let status = Status {
            mode: Some(Mode::Station),
            rssi: Some(rssi),
            ..Status::default()
        };
        let reader = reader_with(status, vec![Source::Udp]);
        assert!(!on_hotspot(&reader));
        assert_eq!(signal(&reader), expected, "{rssi}");
    }
}

#[test]
fn readers_without_identity_are_known_by_address() {
    let reader = reader_with(Status::default(), vec![Source::Typed]);
    assert_eq!(
        reader_id(&reader),
        ReaderId("address:192.168.4.1:80".into())
    );
    assert_eq!(name(&reader), "192.168.4.1");
}

#[tokio::test]
async fn search_finds_the_fake_reader() {
    let fake = FakeReader::start().await.unwrap();
    let readers = search(&options_for(&[&fake])).await.unwrap();
    assert_eq!(readers.len(), 1);
    assert_eq!(readers[0].http, fake.http_addr());
}

#[tokio::test]
async fn an_empty_search_names_a_blocked_local_network() {
    let mut options = options_for(&[]);
    assert_eq!(search(&options).await, Ok(Vec::new()));
    options.local_network_blocked = || true;
    assert_eq!(search(&options).await, Err(Problem::LocalNetworkBlocked));
}

#[tokio::test]
async fn adding_an_address_that_is_not_a_reader() {
    let fake = FakeReader::start().await.unwrap();
    fake.inject(FaultRule::new(Fault::Status(404)).on("/api/status"));
    let text = fake.http_addr().to_string();
    assert_eq!(
        add(&text, &options_for(&[])).await,
        Err(Problem::NotAReader)
    );
    assert_eq!(
        add("not an address", &options_for(&[])).await,
        Err(Problem::InvalidAddress)
    );
}

#[tokio::test]
async fn adding_an_address() {
    let fake = FakeReader::start().await.unwrap();
    let reader = add(&fake.http_addr().to_string(), &options_for(&[]))
        .await
        .unwrap();
    assert_eq!(reader.status.device.as_deref(), Some("X4"));
}

#[tokio::test]
async fn check_reads_the_status() {
    let fake = FakeReader::builder()
        .profile(Profile::x3())
        .start()
        .await
        .unwrap();
    let reader = known(&fake).await;
    let gate = gates().gate(&reader_id(&reader));
    match check(&reader, &gate, &client()).await {
        Check::Answered(now) => assert_eq!(now.status.device.as_deref(), Some("X3")),
        other => panic!("expected an answer, got {other:?}"),
    }
}

#[tokio::test]
async fn a_running_transfer_is_the_live_signal() {
    let fake = FakeReader::start().await.unwrap();
    let reader = known(&fake).await;
    let gate = gates().gate(&reader_id(&reader));
    let _transfer = gate.begin(OperationKind::Transfer, "book.epub").await;
    // Every request would time out now; none may be sent.
    fake.inject(FaultRule::new(Fault::Slow(Duration::from_secs(10))));
    match check(&reader, &gate, &client()).await {
        Check::Transferring(info) => assert_eq!(info.label, "book.epub"),
        other => panic!("expected the transfer, got {other:?}"),
    }
}

#[tokio::test]
async fn a_closed_file_screen_stops_answering() {
    let fake = FakeReader::start().await.unwrap();
    let reader = known(&fake).await;
    let addr = fake.http_addr();
    drop(fake);
    tokio::task::spawn_blocking(move || wait_closed(addr))
        .await
        .unwrap();
    let gate = gates().gate(&reader_id(&reader));
    assert_eq!(
        check(&reader, &gate, &client()).await,
        Check::Failed(Problem::StoppedAnswering)
    );
}

#[tokio::test]
async fn a_reader_that_connects_but_does_not_answer_is_busy() {
    let fake = FakeReader::start().await.unwrap();
    let reader = known(&fake).await;
    fake.inject(FaultRule::new(Fault::Slow(Duration::from_secs(10))));
    let gate = gates().gate(&reader_id(&reader));
    assert_eq!(
        check(&reader, &gate, &client()).await,
        Check::Failed(Problem::Busy)
    );
}

#[tokio::test]
async fn the_probe_reads_the_same_identity() {
    let fake = FakeReader::start().await.unwrap();
    let reader = known(&fake).await;
    let probe = ReaderProbe::new(reader.clone(), client());
    assert_eq!(probe.read_identity().await, Ok(reader_id(&reader)));
}

#[tokio::test]
async fn the_probe_tells_another_reader_at_the_same_address() {
    // Neither sends a deviceId; the discovery hostname holds the same MAC.
    let first = FakeReader::start().await.unwrap();
    first.inject(FaultRule::new(Fault::MissingDeviceId));
    let other = FakeReader::builder()
        .profile(Profile::x3())
        .start()
        .await
        .unwrap();
    other.inject(FaultRule::new(Fault::MissingDeviceId));
    let reader = known(&first).await;
    let expected = reader_id(&reader);
    let moved = Reader {
        http: other.http_addr(),
        ..reader
    };
    let found = ReaderProbe::new(moved, client())
        .read_identity()
        .await
        .unwrap();
    assert_ne!(found, expected);
}
