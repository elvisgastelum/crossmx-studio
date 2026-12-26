//! `POST /upload` (`handleUpload`, `handleUploadPost`): a multipart body with
//! one file part; `path` and `overwrite` come from the query.
//!
//! The reader reads the whole body before it answers, so every error is a 400
//! sent after the upload. An overwrite writes `<name>.part` and swaps it in at
//! the end, so a failed upload keeps the old file.

use crate::fault::Fault;
use crate::http::Response;
use crate::sd::{is_safe_path_component, is_sensitive_path, join, normalize_web_path};
use crate::server::Ctx;

pub(crate) async fn upload(ctx: &Ctx<'_>) -> Response {
    let Some((file_name, data)) = file_part(ctx) else {
        return Response::text(400, "Unknown error during upload");
    };
    match store(ctx, &file_name, data).await {
        Ok(()) => Response::text(200, format!("File uploaded successfully: {file_name}")),
        Err(error) => Response::text(400, error),
    }
}

async fn store(ctx: &Ctx<'_>, file_name: &str, data: &[u8]) -> Result<(), String> {
    if !is_safe_path_component(file_name) {
        return Err("Invalid file name".into());
    }
    let dir = ctx.req.arg("path").map_or("/".into(), normalize_web_path);
    let path = join(&dir, file_name);
    if is_sensitive_path(&path) {
        return Err("Cannot write protected items".into());
    }
    let mut target = ctx.state.sd.fs_path(&path);
    let mut staged = false;
    if let Some(existing) = ctx.state.sd.find(&path).await
        && let Ok(meta) = tokio::fs::metadata(&existing).await
    {
        // FAT names ignore case: an overwrite replaces the existing entry.
        target = existing;
        let overwrite = ctx.req.arg("overwrite");
        if overwrite != Some("1") && overwrite != Some("true") {
            return Err(format!("File already exists: {file_name}"));
        }
        if meta.is_dir() {
            return Err(format!(
                "A folder with this name already exists: {file_name}"
            ));
        }
        staged = true;
    }
    if ctx.has(&Fault::DiskFull) {
        return Err("Failed to write to SD card - disk may be full".into());
    }
    let write_path = if staged {
        ctx.state.sd.fs_path(&format!("{path}.part"))
    } else {
        target.clone()
    };
    if tokio::fs::write(&write_path, data).await.is_err() {
        let _ = tokio::fs::remove_file(&write_path).await;
        return Err("Failed to create file on SD card".into());
    }
    if staged && tokio::fs::rename(&write_path, &target).await.is_err() {
        return Err(format!(
            "Replace failed; the new file is kept as {file_name}.part"
        ));
    }
    Ok(())
}

/// The first part with a filename: (filename, data).
fn file_part<'a>(ctx: &'a Ctx<'_>) -> Option<(String, &'a [u8])> {
    let content_type = ctx.req.head.header("content-type")?;
    let boundary = content_type
        .split(';')
        .map(str::trim)
        .find_map(|p| p.strip_prefix("boundary="))?
        .trim_matches('"');
    parse_file_part(&ctx.req.body, boundary)
}

fn parse_file_part<'a>(body: &'a [u8], boundary: &str) -> Option<(String, &'a [u8])> {
    let delimiter = format!("--{boundary}");
    let next_delimiter = format!("\r\n--{boundary}");
    let mut rest = &body[find(body, delimiter.as_bytes())? + delimiter.len()..];
    loop {
        if rest.starts_with(b"--") {
            return None;
        }
        rest = rest.strip_prefix(b"\r\n")?;
        let head_end = find(rest, b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&rest[..head_end]);
        let data_start = head_end + 4;
        let data_len = find(&rest[data_start..], next_delimiter.as_bytes())?;
        let data = &rest[data_start..data_start + data_len];
        if let Some(name) = filename(&head) {
            return Some((name, data));
        }
        rest = &rest[data_start + data_len + next_delimiter.len()..];
    }
}

fn filename(part_head: &str) -> Option<String> {
    let disposition = part_head
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("content-disposition:"))?;
    let start = disposition.find("filename=\"")? + "filename=\"".len();
    let end = disposition[start..].find('"')?;
    Some(disposition[start..start + end].to_owned())
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_file_part_after_other_fields() {
        let body = b"--XB\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nhi\r\n\
--XB\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a b.epub\"\r\n\
Content-Type: application/epub+zip\r\n\r\nPK\r\n\x00data\r\n--XB--\r\n";
        let (name, data) = parse_file_part(body, "XB").unwrap();
        assert_eq!(name, "a b.epub");
        assert_eq!(data, b"PK\r\n\x00data");
    }

    #[test]
    fn no_file_part_is_none() {
        let body = b"--XB\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nhi\r\n--XB--\r\n";
        assert!(parse_file_part(body, "XB").is_none());
        assert!(parse_file_part(b"junk", "XB").is_none());
    }
}
