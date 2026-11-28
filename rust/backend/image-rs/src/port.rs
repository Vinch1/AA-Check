//! Rust port of the image upload facade.
//!
//! The facade runs the verbatim original `ImageController` against a temporary directory with a
//! fabricated `MultipartFile`, then projects the result to stable fields (the random UUID is
//! replaced by `uuidName`). This port mirrors that projection, including the real file write.
//!
//! The HTTP front door handles Spring's multipart binding and authentication; those are not part
//! of this unit.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;
use uuid::Uuid;

const LIMIT: i64 = 3 * 1024 * 1024;
static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

fn api_error(message: &str) -> String {
    format!("ApiException: {message}")
}

fn io_error(error: std::io::Error) -> String {
    format!("java.io.IOException: {error}")
}

fn extension(content_type: Option<&str>) -> Result<&'static str, String> {
    match content_type {
        Some("image/jpeg" | "image/jpg") => Ok("jpg"),
        Some("image/png") => Ok("png"),
        Some("image/webp") => Ok("webp"),
        _ => Err(api_error("仅支持 jpg/png/webp")),
    }
}

/// Rust-only size band used by the facade and the HTTP front door.
pub fn clamped_size(size_bytes: i64) -> usize {
    size_bytes.clamp(0, LIMIT + 1) as usize
}

/// Rust-only validation used by both the recorded facade and the HTTP front door.
pub fn validate_upload(
    size_bytes: i64,
    content_type: Option<&str>,
) -> Result<&'static str, String> {
    if clamped_size(size_bytes) == 0 {
        return Err(api_error("图片为空"));
    }
    if size_bytes > LIMIT {
        return Err(api_error("图片不能超过 3MB（客户端应先压缩）"));
    }
    extension(content_type)
}

/// Rust-only helper: the file write and URL shape of the original `ImageController.upload`.
pub fn store_upload(
    bytes: &[u8],
    ext: &str,
    prefix: &str,
    upload_dir: &str,
) -> Result<String, String> {
    let path = Path::new(upload_dir);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map_err(io_error)?.join(path)
    };
    fs::create_dir_all(&absolute).map_err(io_error)?;
    let name = format!("{}.{}", Uuid::new_v4(), ext);
    fs::write(absolute.join(&name), bytes).map_err(io_error)?;
    Ok(format!("{prefix}/{name}"))
}

fn is_uuid4(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36
        || bytes[8] != b'-'
        || bytes[13] != b'-'
        || bytes[18] != b'-'
        || bytes[23] != b'-'
        || bytes[14] != b'4'
        || !matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
    {
        return false;
    }
    bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 8 | 13 | 18 | 23) || byte.is_ascii_hexdigit())
}

/// Port of `uploadImage` (`harness/src/main/kotlin/com/aacheck/harness/ImageFacade.kt:38`).
pub fn upload_image(size_bytes: i64, content_type: Option<String>) -> Result<String, String> {
    let ext = validate_upload(size_bytes, content_type.as_deref())?;
    let size = clamped_size(size_bytes);

    let dir = std::env::temp_dir().join(format!(
        "aa-check-image-rs-{}-{}",
        std::process::id(),
        NEXT_DIR.fetch_add(1, Ordering::Relaxed)
    ));
    let outcome = (|| -> Result<String, String> {
        let bytes: Vec<u8> = (0..size).map(|index| (index % 251) as u8).collect();
        let url = store_upload(&bytes, ext, "/images", &dir.to_string_lossy())?;
        let name = url.rsplit('/').next().unwrap_or_default();
        let written = fs::read(dir.join(name)).map_err(io_error)?;
        let file_count = fs::read_dir(&dir).map_err(io_error)?.count();
        let stem = name.strip_suffix(ext).unwrap_or(name).trim_end_matches('.');
        Ok(json!({
            "prefix": "/images",
            "ext": ext,
            "uuidName": is_uuid4(stem),
            "bytesMatch": written == bytes,
            "fileCount": file_count,
        })
        .to_string())
    })();
    let _ = fs::remove_dir_all(&dir);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_uses_original_content_types() {
        assert_eq!(extension(Some("image/jpg")), Ok("jpg"));
        assert_eq!(extension(Some("image/webp")), Ok("webp"));
        assert!(extension(Some("IMAGE/PNG")).is_err());
        assert!(extension(None).is_err());
    }

    #[test]
    fn validation_order_and_bands_match() {
        assert_eq!(
            upload_image(0, Some("image/gif".to_owned())),
            Err(api_error("图片为空"))
        );
        assert_eq!(
            upload_image(LIMIT + 1, Some("image/gif".to_owned())),
            Err(api_error("图片不能超过 3MB（客户端应先压缩）"))
        );
        assert_eq!(
            upload_image(-1, Some("image/gif".to_owned())),
            Err(api_error("图片为空"))
        );
    }

    #[test]
    fn uuid4_checker_accepts_a_generated_stem() {
        let uuid = Uuid::new_v4().to_string();
        assert!(is_uuid4(&uuid));
        assert!(!is_uuid4("not-a-uuid"));
    }
}
