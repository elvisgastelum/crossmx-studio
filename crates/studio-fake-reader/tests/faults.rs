mod common;

use std::time::{Duration, Instant};

use common::{
    Reply, download, exists, get, list, mkdir, post_form, put, read, reader, send_raw, upload,
    upload_request,
};
use studio_fake_reader::{Fault, FaultRule};

fn is(reply: &Reply, status: u16, text: &str) {
    assert_eq!((reply.status, reply.text().as_str()), (status, text));
}

#[tokio::test]
async fn status_faults_replace_the_reply() {
    for code in [403u16, 404, 409, 500] {
        let r = reader().await;
        r.inject(FaultRule::new(Fault::Status(code)).on("/api/status"));
        let reply = get(r.http_addr(), "/api/status").await;
        is(&reply, code, &format!("Fault injected: {code}"));
    }
}

#[tokio::test]
async fn fault_without_path_hits_every_request() {
    let r = reader().await;
    r.inject(Fault::Status(500));
    is(
        &get(r.http_addr(), "/api/status").await,
        500,
        "Fault injected: 500",
    );
    is(&list(r.http_addr(), "/").await, 500, "Fault injected: 500");
}

#[tokio::test]
async fn counted_fault_fails_only_the_next_request() {
    let r = reader().await;
    r.inject(
        FaultRule::new(Fault::Status(500))
            .on("/api/status")
            .times(1),
    );
    assert_eq!(get(r.http_addr(), "/api/status").await.status, 500);
    assert_eq!(get(r.http_addr(), "/api/status").await.status, 200);
}

#[tokio::test]
async fn fault_on_one_path_spares_the_others() {
    let r = reader().await;
    r.inject(FaultRule::new(Fault::Status(500)).on("/upload"));
    assert_eq!(get(r.http_addr(), "/api/status").await.status, 200);
    assert_eq!(upload(r.http_addr(), "", "a.epub", b"x").await.status, 500);
    assert!(!exists(&r, "a.epub"));
}

#[tokio::test]
async fn clear_faults_restores_normal_replies() {
    let r = reader().await;
    r.inject(Fault::Status(500));
    assert_eq!(get(r.http_addr(), "/api/status").await.status, 500);
    r.clear_faults();
    assert_eq!(get(r.http_addr(), "/api/status").await.status, 200);
}

#[tokio::test]
async fn cut_response_sends_only_part_of_the_body() {
    let r = reader().await;
    put(&r, "big.bin", &[7u8; 1000]);
    r.inject(FaultRule::new(Fault::CutResponseAt(10)).on("/download"));
    let reply = download(r.http_addr(), "/big.bin").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.content_length(), Some(1000));
    assert_eq!(reply.body.len(), 10);
    assert!(reply.is_truncated());
}

#[tokio::test]
async fn uncut_response_is_not_truncated() {
    let r = reader().await;
    put(&r, "big.bin", &[7u8; 1000]);
    let reply = download(r.http_addr(), "/big.bin").await;
    assert!(!reply.is_truncated());
    assert_eq!(reply.body.len(), 1000);
}

#[tokio::test]
async fn cut_request_closes_without_a_reply() {
    let r = reader().await;
    r.inject(FaultRule::new(Fault::CutRequestAt(5)).on("/upload"));
    let raw = send_raw(r.http_addr(), &upload_request("", "a.epub", &[1u8; 500])).await;
    assert!(raw.parse().is_none());
    assert!(!raw.bytes.starts_with(b"HTTP/"));
    assert!(!exists(&r, "a.epub"));
}

#[tokio::test]
async fn wrong_listed_size_adds_to_files_only() {
    let r = reader().await;
    put(&r, "a.epub", &[0u8; 100]);
    mkdir(&r, "books");
    r.inject(FaultRule::new(Fault::WrongListedSize(7)).on("/api/files"));
    let doc = list(r.http_addr(), "/").await.json();
    assert_eq!(doc[0]["name"], "a.epub");
    assert_eq!(doc[0]["size"], 107);
    assert_eq!(doc[1]["name"], "books");
    assert_eq!(doc[1]["size"], 0);
}

#[tokio::test]
async fn negative_listed_size_clamps_to_zero() {
    let r = reader().await;
    put(&r, "a.epub", &[0u8; 100]);
    r.inject(FaultRule::new(Fault::WrongListedSize(-5000)));
    let doc = list(r.http_addr(), "/").await.json();
    assert_eq!(doc[0]["size"], 0);
}

#[tokio::test]
async fn slow_delays_the_reply() {
    let r = reader().await;
    r.inject(FaultRule::new(Fault::Slow(Duration::from_millis(300))).on("/api/status"));
    let start = Instant::now();
    let reply = get(r.http_addr(), "/api/status").await;
    assert_eq!(reply.status, 200);
    assert!(start.elapsed() >= Duration::from_millis(300));
}

#[tokio::test]
async fn disk_full_fails_an_upload() {
    let r = reader().await;
    r.inject(FaultRule::new(Fault::DiskFull));
    let reply = upload(r.http_addr(), "", "a.epub", b"x").await;
    is(&reply, 400, "Failed to write to SD card - disk may be full");
    assert!(!exists(&r, "a.epub"));
}

#[tokio::test]
async fn disk_full_keeps_the_old_file_on_overwrite() {
    let r = reader().await;
    put(&r, "a.epub", b"old");
    r.inject(FaultRule::new(Fault::DiskFull));
    let reply = upload(r.http_addr(), "overwrite=1", "a.epub", b"new").await;
    is(&reply, 400, "Failed to write to SD card - disk may be full");
    assert_eq!(read(&r, "a.epub"), b"old");
    assert!(!exists(&r, "a.epub.part"));
}

#[tokio::test]
async fn disk_full_fails_mkdir() {
    let r = reader().await;
    r.inject(FaultRule::new(Fault::DiskFull));
    let reply = post_form(r.http_addr(), "/mkdir", &[("name", "books")]).await;
    is(&reply, 500, "Failed to create folder");
    assert!(!exists(&r, "books"));
}

#[tokio::test]
async fn disk_full_does_not_touch_status() {
    let r = reader().await;
    r.inject(Fault::DiskFull);
    assert_eq!(get(r.http_addr(), "/api/status").await.status, 200);
}

#[tokio::test]
async fn serial_not_found() {
    let r = reader().await;
    r.inject(Fault::SerialNotFound);
    let doc = get(r.http_addr(), "/api/status").await.json();
    assert_eq!(doc["serial"], "Not found");
}

#[tokio::test]
async fn missing_device_id() {
    let r = reader().await;
    r.inject(Fault::MissingDeviceId);
    let doc = get(r.http_addr(), "/api/status?plugin=x").await.json();
    assert!(doc.get("deviceId").is_none());
}

#[tokio::test]
async fn upload_rule_does_not_affect_status() {
    let r = reader().await;
    r.inject(FaultRule::new(Fault::Status(500)).on("/upload"));
    let doc = get(r.http_addr(), "/api/status").await.json();
    assert_eq!(doc["device"], "X4");
}
