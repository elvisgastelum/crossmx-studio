mod common;

use common::{get, reader};
use studio_fake_reader::FakeReader;

#[tokio::test]
async fn status_has_the_firmware_fields() {
    let r = reader().await;
    let reply = get(r.http_addr(), "/api/status").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("application/json"));
    let doc = reply.json();
    assert_eq!(doc["version"], "2.1.0");
    assert_eq!(doc["firmwareFamily"], "crosspoint");
    assert_eq!(doc["pluginApi"], 1);
    assert!(
        doc["pluginCapabilities"]
            .as_str()
            .unwrap()
            .contains("catalog.lists")
    );
    assert_eq!(doc["ip"], "127.0.0.1");
    assert_eq!(doc["mode"], "STA");
    assert!(doc["rssi"].is_number());
    assert!(doc["freeHeap"].is_number());
    assert!(doc["uptime"].is_number());
    assert_eq!(doc["embeddedFonts"], false);
    assert_eq!(doc["device"], "X4");
    assert_eq!(doc["serial"], "X4FAKE0001");
}

#[tokio::test]
async fn no_device_id_without_plugin() {
    let r = reader().await;
    let doc = get(r.http_addr(), "/api/status").await.json();
    assert!(doc.get("deviceId").is_none());
    let doc = get(r.http_addr(), "/api/status?plugin=").await.json();
    assert!(doc.get("deviceId").is_none());
}

#[tokio::test]
async fn device_id_is_hex_and_ignores_plugin_case() {
    let r = reader().await;
    let a = get(r.http_addr(), "/api/status?plugin=Sync").await.json();
    let id = a["deviceId"].as_str().unwrap().to_owned();
    assert_eq!(id.len(), 64);
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    let b = get(r.http_addr(), "/api/status?plugin=sync").await.json();
    assert_eq!(b["deviceId"], id.as_str());
}

#[tokio::test]
async fn device_id_differs_per_plugin_and_is_stable() {
    let r = reader().await;
    let one = get(r.http_addr(), "/api/status?plugin=sync").await.json();
    let two = get(r.http_addr(), "/api/status?plugin=sync").await.json();
    let other = get(r.http_addr(), "/api/status?plugin=other").await.json();
    assert_eq!(one["deviceId"], two["deviceId"]);
    assert_ne!(one["deviceId"], other["deviceId"]);
}

#[tokio::test]
async fn device_id_differs_per_secret() {
    let a = reader().await;
    let b = FakeReader::builder()
        .device_secret([7; 32])
        .start()
        .await
        .unwrap();
    let a = get(a.http_addr(), "/api/status?plugin=sync").await.json();
    let b = get(b.http_addr(), "/api/status?plugin=sync").await.json();
    assert_ne!(a["deviceId"], b["deviceId"]);
}

#[tokio::test]
async fn long_plugin_name_gets_no_device_id() {
    let r = reader().await;
    let ok = format!("/api/status?plugin={}", "a".repeat(64));
    assert!(
        get(r.http_addr(), &ok)
            .await
            .json()
            .get("deviceId")
            .is_some()
    );
    let long = format!("/api/status?plugin={}", "a".repeat(65));
    assert!(
        get(r.http_addr(), &long)
            .await
            .json()
            .get("deviceId")
            .is_none()
    );
}
