//! Finding and identifying readers against the fake reader.

use std::net::SocketAddr;
use std::time::Duration;

use studio_fake_reader::{FakeReader, Fault, FaultRule, Profile};
use studio_protocol::client::{ClientOptions, Error};
use studio_protocol::discovery::{
    Identity, Options, Probe, Source, find_readers, identify_address,
};
use studio_protocol::status::{Board, Support};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const MAC_A: &str = "CrossPoint-Reader-AABBCCDDEE01";
const MAC_B: &str = "CrossPoint-Reader-AABBCCDDEE02";

fn probe(r: &FakeReader) -> Probe {
    Probe {
        discovery: r.discovery_addr(),
        http_port: r.http_addr().port(),
    }
}

/// Options that look only at the given probes.
fn options(probes: Vec<Probe>) -> Options {
    Options {
        wait: Duration::from_millis(500),
        interfaces: false,
        hotspot: false,
        mdns: false,
        probes,
        client: ClientOptions::default(),
    }
}

async fn fake(profile: Profile, hostname: &str, secret: u8) -> FakeReader {
    FakeReader::builder()
        .profile(profile)
        .hostname(hostname)
        .device_secret([secret; 32])
        .start()
        .await
        .unwrap()
}

fn is_hex64(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn typed_opts() -> ClientOptions {
    ClientOptions {
        connect_timeout: Duration::from_secs(10),
        timeout: Duration::from_secs(15),
    }
}

#[tokio::test]
async fn two_readers_are_found_and_told_apart() {
    let a = fake(Profile::x4(), MAC_A, 1).await;
    let b = fake(Profile::x4_pro(), MAC_B, 2).await;
    let readers = find_readers(&options(vec![probe(&a), probe(&b)])).await;
    assert_eq!(readers.len(), 2);
    let ra = readers.iter().find(|r| r.http == a.http_addr()).unwrap();
    let rb = readers.iter().find(|r| r.http == b.http_addr()).unwrap();
    let (Some(Identity::DeviceId(ia)), Some(Identity::DeviceId(ib))) =
        (ra.identity(), rb.identity())
    else {
        panic!("both readers carry a device id");
    };
    assert!(is_hex64(&ia) && is_hex64(&ib));
    assert_ne!(ia, ib);
    assert_eq!(ra.board(), Board::X4);
    assert_eq!(rb.board(), Board::X4Pro);
    for (r, name) in [(ra, MAC_A), (rb, MAC_B)] {
        assert_eq!(r.support(), Support::Supported);
        assert_eq!(r.ws_port, Some(81));
        assert_eq!(r.hostname.as_deref(), Some(name));
        assert_eq!(r.sources, vec![Source::Udp]);
    }
}

#[tokio::test]
async fn the_same_reader_probed_twice_is_one_reader() {
    let a = fake(Profile::x4(), MAC_A, 1).await;
    let readers = find_readers(&options(vec![probe(&a), probe(&a), probe(&a)])).await;
    assert_eq!(readers.len(), 1);
}

#[tokio::test]
async fn readers_without_identity_are_never_merged() {
    let a = fake(Profile::unknown(), "crosspoint", 1).await;
    let b = fake(Profile::unknown(), "crosspoint", 2).await;
    a.inject(Fault::MissingDeviceId);
    b.inject(Fault::MissingDeviceId);
    let readers = find_readers(&options(vec![probe(&a), probe(&b)])).await;
    assert_eq!(readers.len(), 2);
    for r in &readers {
        assert_eq!(r.identity(), None);
        assert_eq!(r.board(), Board::Other("m5stack_papercolor".into()));
        assert_eq!(r.support(), Support::FilesOnly);
    }
}

#[tokio::test]
async fn mac_identity_is_used_without_a_device_id() {
    let a = fake(Profile::x4(), MAC_A, 1).await;
    let b = fake(Profile::x4(), MAC_B, 2).await;
    a.inject(Fault::MissingDeviceId);
    b.inject(Fault::MissingDeviceId);
    let readers = find_readers(&options(vec![probe(&a), probe(&b)])).await;
    assert_eq!(readers.len(), 2);
    let mut ids: Vec<_> = readers.iter().filter_map(|r| r.identity()).collect();
    ids.sort_by_key(|id| format!("{id:?}"));
    assert_eq!(
        ids,
        vec![
            Identity::Mac([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01]),
            Identity::Mac([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x02]),
        ]
    );
}

#[tokio::test]
async fn serial_not_found_counts_as_missing() {
    let a = fake(Profile::x4(), "crosspoint", 1).await;
    a.inject(Fault::MissingDeviceId);
    a.inject(Fault::SerialNotFound);
    let readers = find_readers(&options(vec![probe(&a)])).await;
    assert_eq!(readers.len(), 1);
    assert_eq!(readers[0].status.serial, None);
    assert_eq!(readers[0].identity(), None);
}

#[tokio::test]
async fn a_typed_address_identifies_the_reader() {
    let a = fake(Profile::x3(), "crosspoint", 3).await;
    let port = a.http_addr().port();
    for text in [
        format!("127.0.0.1:{port}"),
        format!("http://127.0.0.1:{port}/"),
    ] {
        let reader = identify_address(&text, &ClientOptions::default())
            .await
            .unwrap();
        assert_eq!(reader.sources, vec![Source::Typed]);
        assert_eq!(reader.board(), Board::X3);
        assert!(is_hex64(reader.status.device_id.as_deref().unwrap()));
    }
}

#[tokio::test]
async fn a_closed_port_is_refused() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let err = identify_address(&format!("127.0.0.1:{port}"), &typed_opts())
        .await
        .unwrap_err();
    assert_eq!(err, Error::Refused);
}

#[tokio::test]
async fn a_slow_reader_times_out() {
    let a = fake(Profile::x4(), "crosspoint", 1).await;
    a.inject(FaultRule::new(Fault::Slow(Duration::from_secs(3))).on("/api/status"));
    let opts = ClientOptions {
        connect_timeout: Duration::from_secs(1),
        timeout: Duration::from_millis(300),
    };
    let err = identify_address(&a.http_addr().to_string(), &opts)
        .await
        .unwrap_err();
    assert_eq!(err, Error::Timeout);
}

#[tokio::test]
async fn a_404_status_is_not_a_reader() {
    let a = fake(Profile::x4(), "crosspoint", 1).await;
    a.inject(FaultRule::new(Fault::Status(404)).on("/api/status"));
    let err = identify_address(&a.http_addr().to_string(), &typed_opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NotAReader(_)), "{err:?}");
}

/// Answers every request with an HTML page.
async fn html_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let reply = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\
                             Content-Length: 6\r\nConnection: close\r\n\r\n<html>";
                let _ = stream.write_all(reply.as_bytes()).await;
            });
        }
    });
    addr
}

#[tokio::test]
async fn a_web_page_is_not_a_reader() {
    let addr = html_server().await;
    let err = identify_address(&addr.to_string(), &typed_opts())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NotAReader(_)), "{err:?}");
}

#[tokio::test]
async fn a_gone_reader_means_the_file_screen_closed() {
    let a = fake(Profile::x4(), "crosspoint", 1).await;
    let reader = identify_address(&a.http_addr().to_string(), &typed_opts())
        .await
        .unwrap();
    let client = reader.client(&typed_opts()).unwrap();
    drop(a);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(client.status().await.unwrap_err(), Error::FileScreenClosed);
}

#[tokio::test]
async fn a_known_reader_http_error_is_reported() {
    let a = fake(Profile::x4(), "crosspoint", 1).await;
    let reader = identify_address(&a.http_addr().to_string(), &typed_opts())
        .await
        .unwrap();
    let client = reader.client(&typed_opts()).unwrap();
    a.inject(FaultRule::new(Fault::Status(500)).on("/api/status"));
    assert_eq!(client.status().await.unwrap_err(), Error::HttpStatus(500));
}

#[test]
fn the_main_error_kinds_differ() {
    let kinds = [
        Error::FileScreenClosed,
        Error::Timeout,
        Error::Refused,
        Error::NotAReader(String::new()),
    ];
    for (i, a) in kinds.iter().enumerate() {
        for b in &kinds[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

/// A reader that left Wi-Fi does not answer the connect at all.
#[tokio::test]
async fn a_known_reader_that_cannot_be_connected_to_closed_its_file_screen() {
    let options = ClientOptions {
        connect_timeout: Duration::from_millis(300),
        timeout: Duration::from_secs(5),
    };
    // Not routed on test networks: the connect gets no answer.
    let gone: SocketAddr = "10.255.255.1:80".parse().unwrap();
    let client = studio_protocol::client::Client::for_reader(gone, &options).unwrap();
    assert_eq!(client.status().await.unwrap_err(), Error::FileScreenClosed);
}

/// A busy reader accepts the connection but answers late.
#[tokio::test]
async fn a_busy_known_reader_times_out() {
    let a = fake(Profile::x4(), "crosspoint", 1).await;
    let reader = identify_address(&a.http_addr().to_string(), &typed_opts())
        .await
        .unwrap();
    let options = ClientOptions {
        connect_timeout: Duration::from_secs(10),
        timeout: Duration::from_millis(300),
    };
    let client = reader.client(&options).unwrap();
    a.inject(FaultRule::new(Fault::Slow(Duration::from_secs(3))).on("/api/status"));
    assert_eq!(client.status().await.unwrap_err(), Error::Timeout);
}

#[tokio::test]
#[ignore = "needs multicast on the test machine"]
async fn mdns_finds_the_reader() {
    let a = FakeReader::builder()
        .hostname("crosspoint")
        .mdns(true)
        .start()
        .await
        .unwrap();
    let options = Options {
        wait: Duration::from_secs(3),
        mdns: true,
        ..options(Vec::new())
    };
    let readers = find_readers(&options).await;
    let reader = readers
        .iter()
        .find(|r| r.http.port() == a.http_addr().port())
        .expect("found over mDNS");
    assert!(reader.sources.contains(&Source::Mdns));
    assert_eq!(reader.ws_port, Some(81));
}
