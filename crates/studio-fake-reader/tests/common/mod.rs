//! A tiny raw HTTP/1.1 client for the fake reader tests. The server closes
//! after one response, so every reply is read to EOF.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Longest a test waits for a reply that should arrive.
pub const WAIT: Duration = Duration::from_secs(5);

pub struct Reply {
    pub status: u16,
    /// Lowercase names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("body is JSON")
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn content_length(&self) -> Option<usize> {
        self.header("content-length")?.parse().ok()
    }

    /// Fewer body bytes arrived than Content-Length promised.
    pub fn is_truncated(&self) -> bool {
        self.content_length().is_some_and(|n| self.body.len() < n)
    }
}

/// Whatever arrived before the server closed.
pub struct RawReply {
    pub bytes: Vec<u8>,
}

impl RawReply {
    /// `None` when no complete head arrived.
    pub fn parse(&self) -> Option<Reply> {
        let split = self.bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&self.bytes[..split]).into_owned();
        let mut lines = head.split("\r\n");
        let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
        let headers = lines
            .filter_map(|l| {
                let (n, v) = l.split_once(':')?;
                Some((n.trim().to_ascii_lowercase(), v.trim().to_owned()))
            })
            .collect();
        Some(Reply {
            status,
            headers,
            body: self.bytes[split + 4..].to_vec(),
        })
    }
}

/// Sends `bytes`, then reads until the server closes.
pub async fn send_raw(addr: SocketAddr, bytes: &[u8]) -> RawReply {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    // The server may close early (cut faults); what it sent still counts.
    let _ = stream.write_all(bytes).await;
    RawReply {
        bytes: read_all(&mut stream).await,
    }
}

/// Reads to EOF, or until the connection resets.
pub async fn read_all(stream: &mut TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = timeout(WAIT, stream.read_to_end(&mut bytes))
        .await
        .expect("server closed the connection in time");
    bytes
}

async fn request(addr: SocketAddr, bytes: &[u8]) -> Reply {
    send_raw(addr, bytes)
        .await
        .parse()
        .expect("a complete reply")
}

pub async fn get(addr: SocketAddr, path_and_query: &str) -> Reply {
    request(addr, get_request(path_and_query).as_bytes()).await
}

pub fn get_request(path_and_query: &str) -> String {
    format!("GET {path_and_query} HTTP/1.1\r\nHost: reader\r\nConnection: close\r\n\r\n")
}

pub async fn post_form(addr: SocketAddr, path: &str, fields: &[(&str, &str)]) -> Reply {
    let body = fields
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: reader\r\nConnection: close\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    request(addr, &[head.as_bytes(), body.as_bytes()].concat()).await
}

pub async fn request_with_method(addr: SocketAddr, method: &str, path: &str) -> Reply {
    let req = format!("{method} {path} HTTP/1.1\r\nHost: reader\r\nConnection: close\r\n\r\n");
    request(addr, req.as_bytes()).await
}

const BOUNDARY: &str = "----fakereaderboundary";

/// A multipart body with one part: name="file" filename="<filename>".
pub fn multipart_body(filename: &str, data: &[u8]) -> Vec<u8> {
    let head = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    );
    let tail = format!("\r\n--{BOUNDARY}--\r\n");
    [head.as_bytes(), data, tail.as_bytes()].concat()
}

/// The head of `POST /upload?<query>` with the given body length.
pub fn upload_head(query: &str, body_len: usize) -> String {
    let target = if query.is_empty() {
        "/upload".to_owned()
    } else {
        format!("/upload?{query}")
    };
    format!(
        "POST {target} HTTP/1.1\r\nHost: reader\r\nConnection: close\r\n\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\nContent-Length: {body_len}\r\n\r\n"
    )
}

/// The whole upload request: head and multipart body.
pub fn upload_request(query: &str, filename: &str, data: &[u8]) -> Vec<u8> {
    let body = multipart_body(filename, data);
    [upload_head(query, body.len()).as_bytes(), &body].concat()
}

/// `query` is sent as written, such as "path=/books&overwrite=1".
pub async fn upload(addr: SocketAddr, query: &str, filename: &str, data: &[u8]) -> Reply {
    request(addr, &upload_request(query, filename, data)).await
}

/// An upload whose body has no file part.
pub async fn upload_without_file(addr: SocketAddr) -> Reply {
    let body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nhi\r\n--{BOUNDARY}--\r\n"
    );
    let head = upload_head("", body.len());
    request(addr, &[head.as_bytes(), body.as_bytes()].concat()).await
}

/// Percent-encodes everything but unreserved characters.
pub fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `/api/files?path=<encoded>`.
pub async fn list(addr: SocketAddr, path: &str) -> Reply {
    get(addr, &format!("/api/files?path={}", encode(path))).await
}

/// `/download?path=<encoded>`.
pub async fn download(addr: SocketAddr, path: &str) -> Reply {
    get(addr, &format!("/download?path={}", encode(path))).await
}

/// Starts a default reader.
pub async fn reader() -> studio_fake_reader::FakeReader {
    studio_fake_reader::FakeReader::start()
        .await
        .expect("start reader")
}

/// Writes a fixture into the SD folder, making parent folders.
pub fn put(reader: &studio_fake_reader::FakeReader, rel: &str, data: &[u8]) {
    let path = reader.sd_root().join(rel);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).expect("create fixture folder");
    }
    std::fs::write(path, data).expect("write fixture");
}

pub fn mkdir(reader: &studio_fake_reader::FakeReader, rel: &str) {
    std::fs::create_dir_all(reader.sd_root().join(rel)).expect("create fixture folder");
}

pub fn exists(reader: &studio_fake_reader::FakeReader, rel: &str) -> bool {
    reader.sd_root().join(rel).exists()
}

pub fn read(reader: &studio_fake_reader::FakeReader, rel: &str) -> Vec<u8> {
    std::fs::read(reader.sd_root().join(rel)).expect("read file")
}
