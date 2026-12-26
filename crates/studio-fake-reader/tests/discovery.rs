mod common;

use std::time::Duration;

use studio_fake_reader::{DISCOVERY_REQUEST, FakeReader, discovery_reply};
use tokio::net::UdpSocket;
use tokio::time::timeout;

async fn ask(addr: std::net::SocketAddr, datagram: &[u8], wait: Duration) -> Option<String> {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    socket.send_to(datagram, addr).await.unwrap();
    let mut buf = [0u8; 1500];
    let (len, from) = timeout(wait, socket.recv_from(&mut buf))
        .await
        .ok()?
        .unwrap();
    assert_eq!(from, addr);
    Some(String::from_utf8(buf[..len].to_vec()).unwrap())
}

#[tokio::test]
async fn hello_gets_the_reply() {
    let r = common::reader().await;
    let reply = ask(r.discovery_addr(), b"hello", common::WAIT).await;
    assert_eq!(reply.as_deref(), Some("crosspoint (on crosspoint);81"));
    assert_eq!(DISCOVERY_REQUEST, b"hello");
}

#[tokio::test]
async fn other_datagrams_get_no_reply() {
    let r = common::reader().await;
    for datagram in [&b"hi"[..], b"Hello", b"hello there"] {
        let reply = ask(r.discovery_addr(), datagram, Duration::from_millis(300)).await;
        assert_eq!(reply, None);
    }
}

#[tokio::test]
async fn hello_with_trailing_nul_is_answered() {
    let r = common::reader().await;
    let reply = ask(r.discovery_addr(), b"hello\0junk", common::WAIT).await;
    assert_eq!(reply.as_deref(), Some("crosspoint (on crosspoint);81"));
}

#[tokio::test]
async fn hostname_and_ws_port_are_configurable() {
    let r = FakeReader::builder()
        .hostname("shelf")
        .ws_port(9001)
        .start()
        .await
        .unwrap();
    let reply = ask(r.discovery_addr(), b"hello", common::WAIT).await;
    assert_eq!(reply.as_deref(), Some("crosspoint (on shelf);9001"));
}

#[test]
fn reply_helper_matches() {
    assert_eq!(discovery_reply("shelf", 9001), "crosspoint (on shelf);9001");
    assert_eq!(discovery_reply("", 81), "crosspoint (on crosspoint);81");
}
