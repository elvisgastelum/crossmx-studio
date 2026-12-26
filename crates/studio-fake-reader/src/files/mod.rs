//! `GET /api/files` and `GET /download` (`handleFileListData`, `handleDownload`).

use serde_json::{Value, json};

use crate::fault::Fault;
use crate::http::Response;
use crate::sd::{
    base_name, has_epub_extension, is_hidden_item, is_sensitive_path, normalize_web_path,
};
use crate::server::Ctx;

/// A missing folder, or a file, lists as `[]`. The reader sends the list in
/// directory order; the fake sorts it by name.
pub(crate) async fn list(ctx: &Ctx<'_>) -> Response {
    let path = ctx.req.arg("path").map_or("/".into(), normalize_web_path);
    let delta = ctx.faults.iter().find_map(|f| match f {
        Fault::WrongListedSize(d) => Some(*d),
        _ => None,
    });
    let mut entries = Vec::new();
    if let Ok(mut dir) = tokio::fs::read_dir(ctx.state.sd.fs_path(&path)).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            let name = entry.file_name().to_string_lossy().into_owned();
            // The reader shows dot names only with "Show hidden files" on.
            if name.starts_with('.') || is_hidden_item(&name) {
                continue;
            }
            let Ok(meta) = entry.metadata().await else {
                continue;
            };
            let (size, is_epub) = if meta.is_dir() {
                (0, false)
            } else {
                let size = meta.len().saturating_add_signed(delta.unwrap_or(0));
                (size, has_epub_extension(&name))
            };
            entries.push((name, size, meta.is_dir(), is_epub));
        }
    }
    entries.sort();
    let list = entries
        .into_iter()
        .map(|(name, size, is_dir, is_epub)| {
            json!({ "name": name, "size": size, "isDirectory": is_dir, "isEpub": is_epub })
        })
        .collect();
    Response::json(&Value::Array(list))
}

pub(crate) async fn download(ctx: &Ctx<'_>) -> Response {
    let Some(arg) = ctx.req.arg("path") else {
        return Response::text(400, "Missing path");
    };
    let path = normalize_web_path(arg);
    if path == "/" {
        return Response::text(400, "Invalid path");
    }
    let name = base_name(&path);
    if name.starts_with('.') || is_sensitive_path(&path) {
        return Response::text(403, "Cannot access system files");
    }
    if is_hidden_item(name) {
        return Response::text(403, "Cannot access protected items");
    }
    let fs_path = ctx.state.sd.fs_path(&path);
    let Ok(meta) = tokio::fs::metadata(&fs_path).await else {
        return Response::text(404, "Item not found");
    };
    if meta.is_dir() {
        return Response::text(400, "Path is a directory");
    }
    let Ok(body) = tokio::fs::read(&fs_path).await else {
        return Response::text(500, "Failed to open file");
    };
    let content_type = if has_epub_extension(name) {
        "application/epub+zip"
    } else {
        "application/octet-stream"
    };
    Response {
        status: 200,
        content_type,
        headers: vec![(
            "Content-Disposition",
            format!("attachment; filename=\"{name}\""),
        )],
        body,
    }
}
