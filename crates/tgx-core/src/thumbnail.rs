//! Cached thumbnail validation shared by the runtime and desktop layers.

/// Longest edge below this is considered an inline stripped LQIP (typically
/// 30–40px) rather than a usable chat preview.
pub const MIN_USABLE_THUMBNAIL_DIM: u32 = 64;

/// Larger files are real previews; only tiny files need header parsing.
pub const THUMBNAIL_HEADER_SCAN_MAX_BYTES: usize = 64 * 1024;

fn is_sof_marker(marker: u8) -> bool {
    matches!(
        marker,
        0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
    )
}

/// Parse JPEG width/height from the first SOF marker without decoding pixels.
pub fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut index = 2usize;
    while index + 1 < bytes.len() {
        if bytes[index] != 0xFF {
            index += 1;
            continue;
        }
        let mut marker = bytes[index + 1];
        while marker == 0xFF && index + 2 < bytes.len() {
            index += 1;
            marker = bytes[index + 1];
        }
        index += 2;
        if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if index + 2 > bytes.len() {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([bytes[index], bytes[index + 1]]));
        if length < 2 || index + length > bytes.len() {
            return None;
        }
        if is_sof_marker(marker) {
            if length < 7 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([bytes[index + 3], bytes[index + 4]]));
            let width = u32::from(u16::from_be_bytes([bytes[index + 5], bytes[index + 6]]));
            return (width > 0 && height > 0).then_some((width, height));
        }
        index += length;
    }
    None
}

/// True when cached bytes are empty, malformed JPEG, or too small to be a
/// real preview (an inline stripped thumbnail that should be refreshed).
pub fn thumbnail_bytes_are_stale(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    if bytes.len() > THUMBNAIL_HEADER_SCAN_MAX_BYTES {
        return false;
    }
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return false;
    }
    match jpeg_dimensions(bytes) {
        Some((width, height)) => width.max(height) < MIN_USABLE_THUMBNAIL_DIM,
        None => true,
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

    #[test]
    fn parses_jpeg_sof_dimensions() {
        assert_eq!(jpeg_dimensions(&jpeg_with_sof(240, 320)), Some((240, 320)));
    }

    #[test]
    fn stripped_lqip_dimensions_are_stale() {
        assert!(thumbnail_bytes_are_stale(&jpeg_with_sof(30, 40)));
        assert!(thumbnail_bytes_are_stale(&[]));
    }

    #[test]
    fn medium_preview_and_non_jpeg_are_usable() {
        assert!(!thumbnail_bytes_are_stale(&jpeg_with_sof(240, 320)));
        assert!(!thumbnail_bytes_are_stale(&[0x00; 4]));
    }

    #[test]
    fn malformed_jpeg_is_stale() {
        assert!(thumbnail_bytes_are_stale(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]));
    }
}
