use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use super::*;

const PAGE: &str = "https://github.com/elvisgastelum/crossmx-studio/releases/tag/v1.2.0";

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn release(text: &str) -> Release {
    Release {
        version: version(text),
        page: PAGE.to_owned(),
    }
}

fn body(page: &str, draft: bool, prerelease: bool) -> String {
    format!(
        r#"{{"tag_name":"v1.2.0","html_url":"{page}","draft":{draft},"prerelease":{prerelease}}}"#
    )
}

/// Answers one request on 127.0.0.1; the handle returns what was asked.
async fn serve(status: &str, body: &str) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut chunk = [0; 1024];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            let read = stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "the request ended early");
            request.extend_from_slice(&chunk[..read]);
        }
        stream.write_all(response.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();
        String::from_utf8(request).unwrap()
    });
    (url, server)
}

#[test]
fn reads_the_version_from_a_tag() {
    for tag in ["v1.2.0", "1.2.0", "crossmx-studio-v1.2.0"] {
        assert_eq!(version_from_tag(tag), Some(version("1.2.0")), "{tag}");
    }
    for tag in ["latest", "", "v1.2"] {
        assert_eq!(version_from_tag(tag), None, "{tag}");
    }
}

#[test]
fn compares_in_semver_order() {
    for (current, latest, newer) in [
        ("1.0.0", "1.1.0", true),
        ("1.0.0", "1.0.0", false),
        ("1.1.0", "1.0.0", false),
        ("1.0.0", "1.0.0-rc.1", false),
        ("1.0.0-rc.1", "1.0.0", true),
    ] {
        let expected = if newer {
            Outcome::Newer(release(latest))
        } else {
            Outcome::UpToDate
        };
        assert_eq!(
            compare(&version(current), release(latest)),
            expected,
            "{current} -> {latest}"
        );
    }
}

#[test]
fn parses_only_a_stable_release_with_our_page() {
    assert_eq!(
        parse_release(&body(PAGE, false, false)),
        Some(release("1.2.0"))
    );
    for bad in [
        body("https://evil.example/x", false, false),
        // Another repository once `..` is resolved, as a browser would.
        body(
            "https://github.com/elvisgastelum/crossmx-studio/releases/../../../other/repo",
            false,
            false,
        ),
        body(
            "http://github.com/elvisgastelum/crossmx-studio/releases/tag/v1.2.0",
            false,
            false,
        ),
        body(PAGE, true, false),
        body(PAGE, false, true),
        format!(r#"{{"html_url":"{PAGE}"}}"#),
        "not JSON".to_owned(),
    ] {
        assert_eq!(parse_release(&bad), None, "{bad}");
    }
}

#[tokio::test]
async fn maps_each_answer_to_an_outcome() {
    let good = body(PAGE, false, false);
    for (status, body, expected) in [
        ("200 OK", good.as_str(), Outcome::Newer(release("1.2.0"))),
        ("404 Not Found", "", Outcome::UpToDate),
        ("500 Internal Server Error", "", Outcome::Failed),
        ("200 OK", "not JSON", Outcome::Failed),
    ] {
        let (url, server) = serve(status, body).await;
        assert_eq!(check(&url, &version("1.0.0")).await, expected, "{status}");
        let request = server.await.unwrap().to_ascii_lowercase();
        assert!(request.contains("user-agent: crossmx-studio/"), "{request}");
        assert!(
            request.contains("accept: application/vnd.github+json"),
            "{request}"
        );
    }
}

#[tokio::test]
async fn an_unreachable_server_is_offline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    drop(listener);
    assert_eq!(check(&url, &version("1.0.0")).await, Outcome::Offline);
}
