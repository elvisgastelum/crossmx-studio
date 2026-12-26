mod common;

use common::{Reply, exists, get, mkdir, post_form, put, read, reader, request_with_method};
use studio_fake_reader::FakeReader;

fn is(reply: &Reply, status: u16, text: &str) {
    assert_eq!((reply.status, reply.text().as_str()), (status, text));
}

async fn post(r: &FakeReader, path: &str, fields: &[(&str, &str)]) -> Reply {
    post_form(r.http_addr(), path, fields).await
}

// mkdir

#[tokio::test]
async fn mkdir_creates_the_folder() {
    let r = reader().await;
    let reply = post(&r, "/mkdir", &[("name", "books")]).await;
    is(&reply, 200, "Folder created: books");
    assert!(r.sd_root().join("books").is_dir());
}

#[tokio::test]
async fn mkdir_in_a_folder() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = post(&r, "/mkdir", &[("name", "sci fi"), ("path", "/books")]).await;
    is(&reply, 200, "Folder created: sci fi");
    assert!(r.sd_root().join("books").join("sci fi").is_dir());
}

#[tokio::test]
async fn mkdir_without_name() {
    let r = reader().await;
    is(&post(&r, "/mkdir", &[]).await, 400, "Missing folder name");
}

#[tokio::test]
async fn mkdir_with_empty_name() {
    let r = reader().await;
    is(
        &post(&r, "/mkdir", &[("name", "")]).await,
        400,
        "Folder name cannot be empty",
    );
}

#[tokio::test]
async fn mkdir_with_a_slash_in_the_name() {
    let r = reader().await;
    is(
        &post(&r, "/mkdir", &[("name", "a/b")]).await,
        400,
        "Invalid folder name",
    );
    assert!(!exists(&r, "a"));
}

#[tokio::test]
async fn mkdir_of_protected_names() {
    let r = reader().await;
    for name in [".x", "XTCache"] {
        let reply = post(&r, "/mkdir", &[("name", name)]).await;
        is(&reply, 403, "Cannot create protected item");
        assert!(!exists(&r, name));
    }
}

#[tokio::test]
async fn mkdir_of_an_existing_folder() {
    let r = reader().await;
    mkdir(&r, "books");
    is(
        &post(&r, "/mkdir", &[("name", "books")]).await,
        400,
        "Folder already exists",
    );
}

#[tokio::test]
async fn mkdir_with_a_missing_parent() {
    let r = reader().await;
    let reply = post(&r, "/mkdir", &[("name", "x"), ("path", "/nope")]).await;
    is(&reply, 500, "Failed to create folder");
}

// rename

#[tokio::test]
async fn rename_moves_the_file() {
    let r = reader().await;
    put(&r, "a.epub", b"data");
    let reply = post(&r, "/rename", &[("path", "/a.epub"), ("name", "  b.epub ")]).await;
    is(&reply, 200, "Renamed successfully");
    assert!(!exists(&r, "a.epub"));
    assert_eq!(read(&r, "b.epub"), b"data");
}

#[tokio::test]
async fn rename_in_a_folder() {
    let r = reader().await;
    put(&r, "books/a.epub", b"data");
    let reply = post(
        &r,
        "/rename",
        &[("path", "/books/a.epub"), ("name", "b.epub")],
    )
    .await;
    is(&reply, 200, "Renamed successfully");
    assert_eq!(read(&r, "books/b.epub"), b"data");
}

#[tokio::test]
async fn rename_with_missing_arguments() {
    let r = reader().await;
    is(
        &post(&r, "/rename", &[("path", "/a")]).await,
        400,
        "Missing path or new name",
    );
    is(
        &post(&r, "/rename", &[("name", "b")]).await,
        400,
        "Missing path or new name",
    );
}

#[tokio::test]
async fn rename_of_root() {
    let r = reader().await;
    is(
        &post(&r, "/rename", &[("path", "/"), ("name", "b")]).await,
        400,
        "Invalid path",
    );
}

#[tokio::test]
async fn rename_to_an_empty_name() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    let reply = post(&r, "/rename", &[("path", "/a.epub"), ("name", "   ")]).await;
    is(&reply, 400, "New name cannot be empty");
}

#[tokio::test]
async fn rename_to_a_name_with_a_slash() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    for name in ["x/y", "x\\y"] {
        let reply = post(&r, "/rename", &[("path", "/a.epub"), ("name", name)]).await;
        is(&reply, 400, "Invalid file name");
    }
}

#[tokio::test]
async fn rename_to_a_protected_name() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    for name in [".hidden", "XTCache"] {
        let reply = post(&r, "/rename", &[("path", "/a.epub"), ("name", name)]).await;
        is(&reply, 403, "Cannot rename to protected name");
    }
    assert!(exists(&r, "a.epub"));
}

#[tokio::test]
async fn rename_of_a_protected_item() {
    let r = reader().await;
    put(&r, ".hidden", b"x");
    let reply = post(&r, "/rename", &[("path", "/.hidden"), ("name", "b")]).await;
    is(&reply, 403, "Cannot rename protected item");
    assert!(exists(&r, ".hidden"));
}

#[tokio::test]
async fn rename_to_the_same_name() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    let reply = post(&r, "/rename", &[("path", "/a.epub"), ("name", " a.epub ")]).await;
    is(&reply, 200, "Name unchanged");
}

#[tokio::test]
async fn rename_of_a_missing_item() {
    let r = reader().await;
    let reply = post(&r, "/rename", &[("path", "/nope"), ("name", "b")]).await;
    is(&reply, 404, "Item not found");
}

#[tokio::test]
async fn rename_of_a_folder() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = post(&r, "/rename", &[("path", "/books"), ("name", "shelf")]).await;
    is(&reply, 400, "Only files can be renamed");
    assert!(exists(&r, "books"));
}

#[tokio::test]
async fn rename_of_credentials() {
    let r = reader().await;
    put(&r, ".crosspoint/wifi.json", b"{}");
    let reply = post(
        &r,
        "/rename",
        &[("path", "/.crosspoint/wifi.json"), ("name", "x.json")],
    )
    .await;
    is(&reply, 403, "Cannot move protected item");
    assert!(exists(&r, ".crosspoint/wifi.json"));
}

#[tokio::test]
async fn rename_onto_an_existing_file() {
    let r = reader().await;
    put(&r, "a.epub", b"a");
    put(&r, "b.epub", b"b");
    let reply = post(&r, "/rename", &[("path", "/a.epub"), ("name", "b.epub")]).await;
    is(&reply, 409, "Target already exists");
    assert_eq!(read(&r, "a.epub"), b"a");
    assert_eq!(read(&r, "b.epub"), b"b");
}

// move

#[tokio::test]
async fn move_puts_the_file_in_the_folder() {
    let r = reader().await;
    put(&r, "a.epub", b"data");
    mkdir(&r, "books");
    let reply = post(&r, "/move", &[("path", "/a.epub"), ("dest", "/books")]).await;
    is(&reply, 200, "Moved successfully");
    assert!(!exists(&r, "a.epub"));
    assert_eq!(read(&r, "books/a.epub"), b"data");
}

#[tokio::test]
async fn move_to_the_root() {
    let r = reader().await;
    put(&r, "books/a.epub", b"data");
    let reply = post(&r, "/move", &[("path", "/books/a.epub"), ("dest", "/")]).await;
    is(&reply, 200, "Moved successfully");
    assert_eq!(read(&r, "a.epub"), b"data");
}

#[tokio::test]
async fn move_with_missing_arguments() {
    let r = reader().await;
    is(
        &post(&r, "/move", &[("path", "/a")]).await,
        400,
        "Missing path or destination",
    );
    is(
        &post(&r, "/move", &[("dest", "/a")]).await,
        400,
        "Missing path or destination",
    );
}

#[tokio::test]
async fn move_of_root() {
    let r = reader().await;
    is(
        &post(&r, "/move", &[("path", "/"), ("dest", "/a")]).await,
        400,
        "Invalid path",
    );
}

#[tokio::test]
async fn move_of_a_protected_item() {
    let r = reader().await;
    put(&r, ".hidden", b"x");
    mkdir(&r, "books");
    let reply = post(&r, "/move", &[("path", "/.hidden"), ("dest", "/books")]).await;
    is(&reply, 403, "Cannot move protected item");
}

#[tokio::test]
async fn move_into_a_protected_folder() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    mkdir(&r, ".trash");
    let reply = post(&r, "/move", &[("path", "/a.epub"), ("dest", "/.trash")]).await;
    is(&reply, 403, "Cannot move into protected folder");
    assert!(exists(&r, "a.epub"));
}

#[tokio::test]
async fn move_of_a_missing_item() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = post(&r, "/move", &[("path", "/nope"), ("dest", "/books")]).await;
    is(&reply, 404, "Item not found");
}

#[tokio::test]
async fn move_of_a_folder() {
    let r = reader().await;
    mkdir(&r, "a");
    mkdir(&r, "b");
    let reply = post(&r, "/move", &[("path", "/a"), ("dest", "/b")]).await;
    is(&reply, 400, "Only files can be moved");
}

#[tokio::test]
async fn move_to_a_missing_destination() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    let reply = post(&r, "/move", &[("path", "/a.epub"), ("dest", "/nope")]).await;
    is(&reply, 404, "Destination not found");
}

#[tokio::test]
async fn move_to_a_file() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    put(&r, "b.epub", b"y");
    let reply = post(&r, "/move", &[("path", "/a.epub"), ("dest", "/b.epub")]).await;
    is(&reply, 400, "Destination is not a folder");
}

#[tokio::test]
async fn move_of_credentials() {
    let r = reader().await;
    put(&r, ".crosspoint/wifi.json", b"{}");
    mkdir(&r, "books");
    let reply = post(
        &r,
        "/move",
        &[("path", "/.crosspoint/wifi.json"), ("dest", "/books")],
    )
    .await;
    is(&reply, 403, "Cannot move protected item");
    assert!(exists(&r, ".crosspoint/wifi.json"));
}

#[tokio::test]
async fn move_to_where_it_already_is() {
    let r = reader().await;
    put(&r, "books/a.epub", b"x");
    let reply = post(
        &r,
        "/move",
        &[("path", "/books/a.epub"), ("dest", "/books")],
    )
    .await;
    is(&reply, 200, "Already in destination");
    assert_eq!(read(&r, "books/a.epub"), b"x");
}

#[tokio::test]
async fn move_onto_an_existing_file() {
    let r = reader().await;
    put(&r, "a.epub", b"a");
    put(&r, "books/a.epub", b"b");
    let reply = post(&r, "/move", &[("path", "/a.epub"), ("dest", "/books")]).await;
    is(&reply, 409, "Target already exists");
    assert_eq!(read(&r, "a.epub"), b"a");
    assert_eq!(read(&r, "books/a.epub"), b"b");
}

// delete

#[tokio::test]
async fn delete_a_file() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    let reply = post(&r, "/delete", &[("path", "/a.epub")]).await;
    is(&reply, 200, "All items deleted successfully");
    assert!(!exists(&r, "a.epub"));
}

#[tokio::test]
async fn delete_many_files() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    put(&r, "b.epub", b"x");
    let reply = post(&r, "/delete", &[("paths", r#"["/a.epub","/b.epub"]"#)]).await;
    is(&reply, 200, "All items deleted successfully");
    assert!(!exists(&r, "a.epub") && !exists(&r, "b.epub"));
}

#[tokio::test]
async fn delete_an_empty_folder() {
    let r = reader().await;
    mkdir(&r, "books");
    let reply = post(&r, "/delete", &[("path", "/books")]).await;
    is(&reply, 200, "All items deleted successfully");
    assert!(!exists(&r, "books"));
}

#[tokio::test]
async fn delete_a_dot_file() {
    let r = reader().await;
    put(&r, ".notes", b"x");
    let reply = post(&r, "/delete", &[("path", "/.notes")]).await;
    is(&reply, 200, "All items deleted successfully");
    assert!(!exists(&r, ".notes"));
}

#[tokio::test]
async fn delete_without_arguments() {
    let r = reader().await;
    is(
        &post(&r, "/delete", &[]).await,
        400,
        "Missing `path` or `paths` argument",
    );
}

#[tokio::test]
async fn delete_with_both_arguments() {
    let r = reader().await;
    let reply = post(&r, "/delete", &[("path", "/a"), ("paths", r#"["/b"]"#)]).await;
    is(&reply, 400, "Provide either 'path' or 'paths', not both");
}

#[tokio::test]
async fn delete_with_bad_json() {
    let r = reader().await;
    is(
        &post(&r, "/delete", &[("paths", "not json")]).await,
        400,
        "Invalid paths format",
    );
}

#[tokio::test]
async fn delete_with_no_paths() {
    let r = reader().await;
    for paths in ["[]", "{}"] {
        is(
            &post(&r, "/delete", &[("paths", paths)]).await,
            400,
            "No paths provided",
        );
    }
}

#[tokio::test]
async fn delete_of_a_full_folder_fails() {
    let r = reader().await;
    put(&r, "books/a.epub", b"x");
    let reply = post(&r, "/delete", &[("path", "/books")]).await;
    is(
        &reply,
        500,
        "Failed to delete some items: /books (folder not empty); ",
    );
    assert!(exists(&r, "books/a.epub"));
}

#[tokio::test]
async fn delete_reports_what_it_cannot_delete() {
    let r = reader().await;
    put(&r, "a.epub", b"x");
    let reply = post(&r, "/delete", &[("paths", r#"["/missing","/a.epub"]"#)]).await;
    is(
        &reply,
        500,
        "Failed to delete some items: /missing (not found); ",
    );
    assert!(!exists(&r, "a.epub"));
}

#[tokio::test]
async fn delete_of_root() {
    let r = reader().await;
    let reply = post(&r, "/delete", &[("path", "/")]).await;
    is(
        &reply,
        500,
        "Failed to delete some items: / (cannot delete root); ",
    );
}

#[tokio::test]
async fn delete_of_protected_items() {
    let r = reader().await;
    mkdir(&r, "XTCache");
    put(&r, ".crosspoint/wifi.json", b"{}");
    let reply = post(&r, "/delete", &[("path", "/XTCache")]).await;
    is(
        &reply,
        500,
        "Failed to delete some items: /XTCache (protected file); ",
    );
    let reply = post(&r, "/delete", &[("path", "/.crosspoint/wifi.json")]).await;
    is(
        &reply,
        500,
        "Failed to delete some items: /.crosspoint/wifi.json (protected file); ",
    );
    assert!(exists(&r, "XTCache") && exists(&r, ".crosspoint/wifi.json"));
}

#[tokio::test]
async fn delete_reports_every_failure_in_order() {
    let r = reader().await;
    let reply = post(
        &r,
        "/delete",
        &[("paths", r#"["/", "/XTCache", "/missing"]"#)],
    )
    .await;
    is(
        &reply,
        500,
        "Failed to delete some items: / (cannot delete root); /XTCache (protected file); \
         /missing (not found); ",
    );
}

// other

#[tokio::test]
async fn unknown_path_is_404() {
    let r = reader().await;
    let reply = get(r.http_addr(), "/nope").await;
    is(&reply, 404, "404 Not Found\n\nURI: /nope\n");
}

#[tokio::test]
async fn get_upload_is_404() {
    let r = reader().await;
    let reply = get(r.http_addr(), "/upload").await;
    is(&reply, 404, "404 Not Found\n\nURI: /upload\n");
}

#[tokio::test]
async fn options_is_204() {
    let r = reader().await;
    let reply = request_with_method(r.http_addr(), "OPTIONS", "/upload").await;
    assert_eq!(reply.status, 204);
    assert!(reply.body.is_empty());
}

#[tokio::test]
async fn names_ignore_case_like_fat_on_every_os() {
    let r = reader().await;
    put(&r, "A.epub", b"a");
    let reply = post(&r, "/rename", &[("path", "/A.epub"), ("name", "a.epub")]).await;
    is(&reply, 409, "Target already exists");
    let reply = post(&r, "/mkdir", &[("name", "a.EPUB")]).await;
    is(&reply, 400, "Folder already exists");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_non_utf8_sibling_does_not_hide_a_case_match() {
    use std::os::unix::ffi::OsStrExt;
    let r = reader().await;
    put(&r, "A.epub", b"a");
    std::fs::write(
        r.sd_root().join(std::ffi::OsStr::from_bytes(b"\xff.epub")),
        b"x",
    )
    .unwrap();
    let reply = post(&r, "/rename", &[("path", "/A.epub"), ("name", "a.epub")]).await;
    is(&reply, 409, "Target already exists");
}
