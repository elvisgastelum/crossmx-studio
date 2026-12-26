mod common;

use common::{download, exists, get, list, mkdir, put, reader};

#[tokio::test]
async fn empty_card_lists_nothing() {
    let r = reader().await;
    let reply = list(r.http_addr(), "/").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_eq!(reply.json(), serde_json::json!([]));
}

#[tokio::test]
async fn list_has_the_firmware_shape_sorted_by_name() {
    let r = reader().await;
    put(&r, "b.txt", b"12345");
    put(&r, "A.EPUB", b"PK");
    mkdir(&r, "books");
    let doc = get(r.http_addr(), "/api/files").await.json();
    assert_eq!(
        doc,
        serde_json::json!([
            { "name": "A.EPUB", "size": 2, "isDirectory": false, "isEpub": true },
            { "name": "b.txt", "size": 5, "isDirectory": false, "isEpub": false },
            { "name": "books", "size": 0, "isDirectory": true, "isEpub": false },
        ])
    );
}

#[tokio::test]
async fn list_hides_dot_files_and_system_folders() {
    let r = reader().await;
    put(&r, ".hidden", b"x");
    mkdir(&r, "XTCache");
    mkdir(&r, "System Volume Information");
    put(&r, "shown.epub", b"x");
    let doc = list(r.http_addr(), "/").await.json();
    let names: Vec<_> = doc
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["shown.epub"]);
}

#[tokio::test]
async fn missing_folder_and_file_path_list_empty() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    for path in ["/nope", "/a.epub"] {
        let reply = list(r.http_addr(), path).await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.text(), "[]");
    }
}

#[tokio::test]
async fn path_with_and_without_slash_lists_the_same() {
    let r = reader().await;
    put(&r, "books/a.epub", b"x");
    let a = list(r.http_addr(), "books/").await.json();
    let b = list(r.http_addr(), "/books").await.json();
    assert_eq!(a, b);
    assert_eq!(a.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn download_without_path_is_400() {
    let r = reader().await;
    let reply = get(r.http_addr(), "/download").await;
    assert_eq!((reply.status, reply.text().as_str()), (400, "Missing path"));
}

#[tokio::test]
async fn download_of_root_is_400() {
    let r = reader().await;
    let reply = download(r.http_addr(), "/").await;
    assert_eq!((reply.status, reply.text().as_str()), (400, "Invalid path"));
}

#[tokio::test]
async fn download_of_system_files_is_403() {
    let r = reader().await;
    put(&r, ".secret", b"x");
    put(&r, ".crosspoint/wifi.json", b"{}");
    for path in ["/.secret", "/.crosspoint/wifi.json"] {
        let reply = download(r.http_addr(), path).await;
        assert_eq!(reply.status, 403);
        assert_eq!(reply.text(), "Cannot access system files");
    }
}

#[tokio::test]
async fn download_of_protected_item_is_403() {
    let r = reader().await;
    put(&r, "XTCache", b"x");
    let reply = download(r.http_addr(), "/XTCache").await;
    assert_eq!(reply.status, 403);
    assert_eq!(reply.text(), "Cannot access protected items");
}

#[tokio::test]
async fn download_of_missing_item_is_404() {
    let r = reader().await;
    let reply = download(r.http_addr(), "/nope.epub").await;
    assert_eq!(
        (reply.status, reply.text().as_str()),
        (404, "Item not found")
    );
}

#[tokio::test]
async fn download_of_folder_is_400() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = download(r.http_addr(), "/books").await;
    assert_eq!(
        (reply.status, reply.text().as_str()),
        (400, "Path is a directory")
    );
    assert!(exists(&r, "books"));
}

#[tokio::test]
async fn download_gives_exact_bytes_and_epub_type() {
    let r = reader().await;
    let data: Vec<u8> = (0..=255u8).cycle().take(3000).collect();
    put(&r, "books/My Book.epub", &data);
    let reply = download(r.http_addr(), "/books/My Book.epub").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, data);
    assert_eq!(reply.header("content-type"), Some("application/epub+zip"));
    assert_eq!(
        reply.header("content-disposition"),
        Some("attachment; filename=\"My Book.epub\"")
    );
    assert_eq!(reply.content_length(), Some(3000));
}

#[tokio::test]
async fn download_of_other_files_is_octet_stream() {
    let r = reader().await;
    put(&r, "notes.txt", b"hello");
    let reply = download(r.http_addr(), "/notes.txt").await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, b"hello");
    assert_eq!(
        reply.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(
        reply.header("content-disposition"),
        Some("attachment; filename=\"notes.txt\"")
    );
}
