//! The reader serves one request at a time; others and discovery wait.

mod common;

use std::time::{Duration, Instant};

use common::{WAIT, get, get_request, multipart_body, read, read_all, reader, upload_head};
use studio_fake_reader::{Fault, FaultRule};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::{sleep, timeout};

const QUIET: Duration = Duration::from_millis(500);

#[tokio::test]
async fn a_running_upload_holds_up_status_and_discovery() {
    let r = reader().await;
    let addr = r.http_addr();
    let data = vec![9u8; 1000];
    let body = multipart_body("a.epub", &data);
    let head = upload_head("", body.len());
    let (first, rest) = body.split_at(100);

    // Start an upload and stop part way, keeping the socket open.
    let mut upload = TcpStream::connect(addr).await.unwrap();
    upload.write_all(head.as_bytes()).await.unwrap();
    upload.write_all(first).await.unwrap();
    sleep(Duration::from_millis(100)).await;

    let status = tokio::spawn(async move { get(addr, "/api/status").await });
    let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    udp.send_to(b"hello", r.discovery_addr()).await.unwrap();

    let mut status = status;
    assert!(
        timeout(QUIET, &mut status).await.is_err(),
        "status answered early"
    );
    let mut buf = [0u8; 100];
    assert!(
        timeout(QUIET, udp.recv_from(&mut buf)).await.is_err(),
        "discovery answered early"
    );

    // Finish the upload; the waiting requests are answered.
    upload.write_all(rest).await.unwrap();
    let raw = common::RawReply {
        bytes: read_all(&mut upload).await,
    };
    let reply = raw.parse().unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), "File uploaded successfully: a.epub");
    assert_eq!(read(&r, "a.epub"), data);

    let status = timeout(WAIT, status).await.unwrap().unwrap();
    assert_eq!(status.status, 200);
    let (len, _) = timeout(WAIT, udp.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf[..len], b"crosspoint (on crosspoint);81");
}

#[tokio::test]
async fn a_slow_request_makes_status_wait() {
    let r = reader().await;
    let addr = r.http_addr();
    r.inject(
        FaultRule::new(Fault::Slow(Duration::from_millis(500)))
            .on("/api/files")
            .times(1),
    );

    let slow = tokio::spawn(async move { get(addr, "/api/files").await });
    sleep(Duration::from_millis(100)).await;

    let start = Instant::now();
    let status = get(addr, "/api/status").await;
    assert_eq!(status.status, 200);
    assert!(start.elapsed() >= Duration::from_millis(250));
    assert_eq!(slow.await.unwrap().status, 200);
}

#[test]
fn request_builder_is_plain_http() {
    assert!(get_request("/x").starts_with("GET /x HTTP/1.1\r\n"));
}
