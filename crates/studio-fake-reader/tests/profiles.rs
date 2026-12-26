mod common;

use common::get;
use studio_fake_reader::{FakeReader, Profile};

#[test]
fn profiles_name_their_device() {
    assert_eq!(Profile::x3().device, "X3");
    assert_eq!(Profile::x4().device, "X4");
    assert_eq!(Profile::x4_pro().device, "xteink_x4_pro");
    assert_eq!(Profile::unknown().device, "m5stack_papercolor");
    assert_eq!(Profile::default(), Profile::x4());
}

#[test]
fn unknown_profile_has_no_serial() {
    assert_eq!(Profile::unknown().serial, None);
    assert!(Profile::x4().serial.is_some());
}

async fn status_of(profile: Profile) -> serde_json::Value {
    let reader = FakeReader::builder()
        .profile(profile)
        .start()
        .await
        .unwrap();
    get(reader.http_addr(), "/api/status").await.json()
}

#[tokio::test]
async fn x3_reports_x3() {
    assert_eq!(status_of(Profile::x3()).await["device"], "X3");
}

#[tokio::test]
async fn x4_reports_x4() {
    assert_eq!(status_of(Profile::x4()).await["device"], "X4");
}

#[tokio::test]
async fn x4_pro_reports_its_board_name() {
    let doc = status_of(Profile::x4_pro()).await;
    assert_eq!(doc["device"], "xteink_x4_pro");
    assert_eq!(doc["embeddedFonts"], true);
}

#[tokio::test]
async fn unknown_reports_not_found_serial() {
    let doc = status_of(Profile::unknown()).await;
    assert_eq!(doc["device"], "m5stack_papercolor");
    assert_eq!(doc["serial"], "Not found");
}

#[tokio::test]
async fn reader_exposes_its_profile() {
    let reader = FakeReader::builder()
        .profile(Profile::x3())
        .start()
        .await
        .unwrap();
    assert_eq!(reader.profile(), &Profile::x3());
}
