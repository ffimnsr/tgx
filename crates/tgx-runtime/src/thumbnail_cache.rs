//! Async validation of cached thumbnail files before reusing them.

use std::path::Path;

use tgx_core::thumbnail::{thumbnail_bytes_are_stale, THUMBNAIL_HEADER_SCAN_MAX_BYTES};

/// Return the cached file size only when the file exists and is not a tiny
/// inline stripped thumbnail that should be refreshed from the server.
pub(crate) async fn usable_cached_thumbnail_size(path: &Path) -> Option<u64> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    if meta.len() == 0 {
        return None;
    }
    if meta.len() > THUMBNAIL_HEADER_SCAN_MAX_BYTES as u64 {
        return Some(meta.len());
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    if thumbnail_bytes_are_stale(&bytes) {
        None
    } else {
        Some(meta.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_with_sof(width: u16, height: u16) -> Vec<u8> {
        vec![
            0xFF,
            0xD8,
            0xFF,
            0xC0,
            0x00,
            0x11,
            0x08,
            (height >> 8) as u8,
            height as u8,
            (width >> 8) as u8,
            width as u8,
            0x03,
            0x01,
            0x22,
            0x00,
            0x02,
            0x11,
            0x01,
            0x03,
            0x11,
            0x01,
            0xFF,
            0xD9,
        ]
    }

    #[tokio::test]
    async fn rejects_low_resolution_cached_thumbnail() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("thumb.jpg");
        let bytes = jpeg_with_sof(30, 40);
        tokio::fs::write(&path, &bytes).await.unwrap();
        assert_eq!(usable_cached_thumbnail_size(&path).await, None);
    }

    #[tokio::test]
    async fn accepts_medium_preview_cached_thumbnail() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("thumb.jpg");
        let bytes = jpeg_with_sof(240, 320);
        tokio::fs::write(&path, &bytes).await.unwrap();
        assert_eq!(
            usable_cached_thumbnail_size(&path).await,
            Some(bytes.len() as u64)
        );
    }
}
