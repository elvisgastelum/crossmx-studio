//! `POST /mkdir`, `/rename`, `/move` and `/delete`, with form or query
//! arguments. Checks run in the firmware's order, so the first failing check
//! gives the same message.

use crate::fault::Fault;
use crate::http::Response;
use crate::sd::{
    base_name, is_hidden_item, is_protected_item_name, is_safe_path_component, is_sensitive_path,
    join, normalize_web_path, parent,
};
use crate::server::Ctx;

pub(crate) async fn mkdir(ctx: &Ctx<'_>) -> Response {
    let Some(name) = ctx.req.arg("name") else {
        return Response::text(400, "Missing folder name");
    };
    if name.is_empty() {
        return Response::text(400, "Folder name cannot be empty");
    }
    if !is_safe_path_component(name) {
        return Response::text(400, "Invalid folder name");
    }
    if is_protected_item_name(name) {
        return Response::text(403, "Cannot create protected item");
    }
    let dir = ctx.req.arg("path").map_or("/".into(), normalize_web_path);
    let path = join(&dir, name);
    let fs_path = ctx.state.sd.fs_path(&path);
    if ctx.state.sd.find(&path).await.is_some() {
        return Response::text(400, "Folder already exists");
    }
    if ctx.has(&Fault::DiskFull) || tokio::fs::create_dir(&fs_path).await.is_err() {
        return Response::text(500, "Failed to create folder");
    }
    Response::text(200, format!("Folder created: {name}"))
}

pub(crate) async fn rename(ctx: &Ctx<'_>) -> Response {
    let (Some(path), Some(new_name)) = (ctx.req.arg("path"), ctx.req.arg("name")) else {
        return Response::text(400, "Missing path or new name");
    };
    let path = normalize_web_path(path);
    let new_name = new_name.trim();
    if path == "/" {
        return Response::text(400, "Invalid path");
    }
    if new_name.is_empty() {
        return Response::text(400, "New name cannot be empty");
    }
    if new_name.contains(['/', '\\']) {
        return Response::text(400, "Invalid file name");
    }
    if is_protected_item_name(new_name) {
        return Response::text(403, "Cannot rename to protected name");
    }
    let name = base_name(&path);
    if is_protected_item_name(name) {
        return Response::text(403, "Cannot rename protected item");
    }
    if new_name == name {
        return Response::text(200, "Name unchanged");
    }
    let Some(is_dir) = is_dir(ctx, &path).await else {
        return Response::text(404, "Item not found");
    };
    if is_dir {
        return Response::text(400, "Only files can be renamed");
    }
    let new_path = join(parent(&path), new_name);
    if is_sensitive_path(&path) || is_sensitive_path(&new_path) {
        return Response::text(403, "Cannot move protected item");
    }
    match relocate(ctx, &path, &new_path).await {
        Relocated::Done => Response::text(200, "Renamed successfully"),
        Relocated::TargetExists => Response::text(409, "Target already exists"),
        Relocated::Failed => Response::text(500, "Failed to rename file"),
    }
}

pub(crate) async fn move_file(ctx: &Ctx<'_>) -> Response {
    let (Some(path), Some(dest)) = (ctx.req.arg("path"), ctx.req.arg("dest")) else {
        return Response::text(400, "Missing path or destination");
    };
    let path = normalize_web_path(path);
    let dest = normalize_web_path(dest);
    if path == "/" {
        return Response::text(400, "Invalid path");
    }
    let name = base_name(&path);
    if is_protected_item_name(name) {
        return Response::text(403, "Cannot move protected item");
    }
    if dest != "/" && is_protected_item_name(base_name(&dest)) {
        return Response::text(403, "Cannot move into protected folder");
    }
    let Some(is_dir) = is_dir(ctx, &path).await else {
        return Response::text(404, "Item not found");
    };
    if is_dir {
        return Response::text(400, "Only files can be moved");
    }
    match self::is_dir(ctx, &dest).await {
        None => return Response::text(404, "Destination not found"),
        Some(false) => return Response::text(400, "Destination is not a folder"),
        Some(true) => {}
    }
    let new_path = join(&dest, name);
    if is_sensitive_path(&path) || is_sensitive_path(&new_path) {
        return Response::text(403, "Cannot move protected item");
    }
    if new_path == path {
        return Response::text(200, "Already in destination");
    }
    match relocate(ctx, &path, &new_path).await {
        Relocated::Done => Response::text(200, "Moved successfully"),
        Relocated::TargetExists => Response::text(409, "Target already exists"),
        Relocated::Failed => Response::text(500, "Failed to move file"),
    }
}

/// Deletes `path`, or each path in the JSON array `paths`. Files and empty
/// folders go; the rest are reported in one 500 after the others are deleted.
pub(crate) async fn delete(ctx: &Ctx<'_>) -> Response {
    let paths: Vec<String> = match (ctx.req.arg("path"), ctx.req.arg("paths")) {
        (None, None) => return Response::text(400, "Missing `path` or `paths` argument"),
        (Some(_), Some(_)) => {
            return Response::text(400, "Provide either 'path' or 'paths', not both");
        }
        (Some(path), None) => vec![path.to_owned()],
        (None, Some(json)) => match serde_json::from_str::<serde_json::Value>(json) {
            Err(_) => return Response::text(400, "Invalid paths format"),
            Ok(serde_json::Value::Array(items)) => items
                .iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect(),
            Ok(_) => Vec::new(),
        },
    };
    if paths.is_empty() {
        return Response::text(400, "No paths provided");
    }
    let mut failed = String::new();
    for path in paths {
        let path = normalize_web_path(&path);
        if let Some(reason) = delete_one(ctx, &path).await {
            failed.push_str(&format!("{path} ({reason}); "));
        }
    }
    if failed.is_empty() {
        Response::text(200, "All items deleted successfully")
    } else {
        Response::text(500, format!("Failed to delete some items: {failed}"))
    }
}

async fn delete_one(ctx: &Ctx<'_>, path: &str) -> Option<&'static str> {
    if path == "/" {
        return Some("cannot delete root");
    }
    if is_sensitive_path(path) || is_hidden_item(base_name(path)) {
        return Some("protected file");
    }
    let fs_path = ctx.state.sd.fs_path(path);
    let removed = match is_dir(ctx, path).await {
        None => return Some("not found"),
        Some(true) => {
            let Ok(mut entries) = tokio::fs::read_dir(&fs_path).await else {
                return Some("deletion failed");
            };
            if entries.next_entry().await.ok().flatten().is_some() {
                return Some("folder not empty");
            }
            tokio::fs::remove_dir(&fs_path).await
        }
        Some(false) => tokio::fs::remove_file(&fs_path).await,
    };
    removed.err().map(|_| "deletion failed")
}

/// `Some(is a folder)`, or `None` when nothing is there.
async fn is_dir(ctx: &Ctx<'_>, path: &str) -> Option<bool> {
    let meta = tokio::fs::metadata(ctx.state.sd.fs_path(path)).await.ok()?;
    Some(meta.is_dir())
}

enum Relocated {
    Done,
    TargetExists,
    Failed,
}

async fn relocate(ctx: &Ctx<'_>, from: &str, to: &str) -> Relocated {
    // Names ignore case on FAT, so "A.epub" to "a.epub" is taken on every OS.
    if ctx.state.sd.find(to).await.is_some() {
        return Relocated::TargetExists;
    }
    match tokio::fs::rename(ctx.state.sd.fs_path(from), ctx.state.sd.fs_path(to)).await {
        Ok(()) => Relocated::Done,
        Err(_) => Relocated::Failed,
    }
}
