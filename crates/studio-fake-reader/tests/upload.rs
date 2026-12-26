mod common;

use common::{exists, mkdir, put, read, reader, upload, upload_without_file};

async fn expect(reply: common::Reply, status: u16, text: &str) {
    assert_eq!((reply.status, reply.text().as_str()), (status, text));
}

#[tokio::test]
async fn upload_writes_the_file() {
    let r = reader().await;
    let reply = upload(r.http_addr(), "", "a.epub", b"book data").await;
    expect(reply, 200, "File uploaded successfully: a.epub").await;
    assert_eq!(read(&r, "a.epub"), b"book data");
}

#[tokio::test]
async fn upload_keeps_binary_bytes() {
    let r = reader().await;
    let data: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    upload(r.http_addr(), "", "bin.dat", &data).await;
    assert_eq!(read(&r, "bin.dat"), data);
}

#[tokio::test]
async fn upload_into_an_existing_folder() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = upload(r.http_addr(), "path=/books", "a.epub", b"x").await;
    expect(reply, 200, "File uploaded successfully: a.epub").await;
    assert_eq!(read(&r, "books/a.epub"), b"x");
    assert!(!exists(&r, "a.epub"));
}

#[tokio::test]
async fn upload_into_a_missing_folder_fails() {
    let r = reader().await;
    let reply = upload(r.http_addr(), "path=/nope", "a.epub", b"x").await;
    expect(reply, 400, "Failed to create file on SD card").await;
    assert!(!exists(&r, "nope"));
}

#[tokio::test]
async fn upload_over_an_existing_file_needs_overwrite() {
    let r = reader().await;
    put(&r, "a.epub", b"old");
    let reply = upload(r.http_addr(), "", "a.epub", b"new").await;
    expect(reply, 400, "File already exists: a.epub").await;
    assert_eq!(read(&r, "a.epub"), b"old");
}

#[tokio::test]
async fn overwrite_replaces_the_file() {
    for flag in ["overwrite=1", "overwrite=true"] {
        let r = reader().await;
        put(&r, "a.epub", b"old");
        let reply = upload(r.http_addr(), flag, "a.epub", b"new").await;
        expect(reply, 200, "File uploaded successfully: a.epub").await;
        assert_eq!(read(&r, "a.epub"), b"new");
        assert!(!exists(&r, "a.epub.part"));
    }
}

#[tokio::test]
async fn other_overwrite_values_do_not_count() {
    let r = reader().await;
    put(&r, "a.epub", b"old");
    let reply = upload(r.http_addr(), "overwrite=0", "a.epub", b"new").await;
    expect(reply, 400, "File already exists: a.epub").await;
    assert_eq!(read(&r, "a.epub"), b"old");
}

#[tokio::test]
async fn overwrite_onto_a_folder_fails() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = upload(r.http_addr(), "overwrite=1", "books", b"x").await;
    expect(reply, 400, "A folder with this name already exists: books").await;
    assert!(r.sd_root().join("books").is_dir());
}

#[tokio::test]
async fn dot_dot_is_an_invalid_file_name() {
    let r = reader().await;
    let reply = upload(r.http_addr(), "", "..", b"x").await;
    expect(reply, 400, "Invalid file name").await;
}

#[tokio::test]
async fn credentials_cannot_be_written() {
    let r = reader().await;
    mkdir(&r, ".crosspoint");
    let reply = upload(r.http_addr(), "path=/.crosspoint", "wifi.json", b"{}").await;
    expect(reply, 400, "Cannot write protected items").await;
    assert!(!exists(&r, ".crosspoint/wifi.json"));
}

#[tokio::test]
async fn body_without_a_file_part_fails() {
    let r = reader().await;
    let reply = upload_without_file(r.http_addr()).await;
    expect(reply, 400, "Unknown error during upload").await;
}

#[tokio::test]
async fn dot_names_upload_fine() {
    let r = reader().await;
    let reply = upload(r.http_addr(), "", ".notes", b"x").await;
    expect(reply, 200, "File uploaded successfully: .notes").await;
    assert_eq!(read(&r, ".notes"), b"x");
}

#[tokio::test]
async fn existing_names_ignore_case_like_fat() {
    let r = reader().await;
    put(&r, "a.epub", b"old");
    let reply = upload(r.http_addr(), "", "A.EPUB", b"new").await;
    expect(reply, 400, "File already exists: A.EPUB").await;
    let reply = upload(r.http_addr(), "overwrite=1", "A.EPUB", b"new").await;
    expect(reply, 200, "File uploaded successfully: A.EPUB").await;
    assert_eq!(read(&r, "a.epub"), b"new");
    // The entry keeps its name on disk on every OS.
    let names: Vec<_> = std::fs::read_dir(r.sd_root())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, ["a.epub"]);
}
