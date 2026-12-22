//! Off-thread image header validation and bounded thumbnail generation.
//!
//! The offline workspace has no image decoder crate, so this module validates
//! PNG/JPEG/GIF/WebP/BMP/PPM headers, enforces dimension/pixel limits before
//! any allocation, and generates thumbnails for raw PPM (P6) images. Other
//! formats produce header metadata only; their pixels are decoded by the
//! rendering layer when available.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeLimits {
    pub max_width: u32,
    pub max_height: u32,
    pub max_pixels: u64,
    pub max_input_bytes: usize,
    pub max_thumbnail_dimension: u32,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_width: 8192,
            max_height: 8192,
            max_pixels: 40_000_000,
            max_input_bytes: 32 * 1024 * 1024,
            max_thumbnail_dimension: 256,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Ppm,
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Ppm => "image/x-portable-pixmap",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageHeader {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub format: ImageFormat,
    pub source_width: u32,
    pub source_height: u32,
    pub width: u32,
    pub height: u32,
    /// RGB pixels when a decoder is available (currently PPM); empty for
    /// header-only formats.
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Malformed(String),
    Unsupported(String),
    InputTooLarge { size: usize, limit: usize },
    DimensionLimit { width: u32, height: u32 },
    PixelLimit { pixels: u64, limit: u64 },
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(message) => write!(f, "malformed image: {message}"),
            Self::Unsupported(message) => write!(f, "unsupported image: {message}"),
            Self::InputTooLarge { size, limit } => {
                write!(f, "image input {size} bytes exceeds limit {limit}")
            }
            Self::DimensionLimit { width, height } => {
                write!(f, "image dimensions {width}x{height} exceed limit")
            }
            Self::PixelLimit { pixels, limit } => {
                write!(f, "image pixel count {pixels} exceeds limit {limit}")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// Parse and validate image dimensions without decoding pixels.
pub fn parse_image_header(bytes: &[u8], limits: &DecodeLimits) -> Result<ImageHeader, DecodeError> {
    if bytes.len() > limits.max_input_bytes {
        return Err(DecodeError::InputTooLarge {
            size: bytes.len(),
            limit: limits.max_input_bytes,
        });
    }
    let header = if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        parse_png(bytes)?
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        parse_jpeg(bytes)?
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        parse_gif(bytes)?
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        parse_webp(bytes)?
    } else if bytes.starts_with(b"BM") {
        parse_bmp(bytes)?
    } else if bytes.starts_with(b"P6") {
        parse_ppm_header(bytes)?.0
    } else {
        return Err(DecodeError::Unsupported("unknown image signature".into()));
    };
    validate_limits(&header, limits)?;
    Ok(header)
}

fn validate_limits(header: &ImageHeader, limits: &DecodeLimits) -> Result<(), DecodeError> {
    if header.width == 0 || header.height == 0 {
        return Err(DecodeError::Malformed("zero dimension".into()));
    }
    if header.width > limits.max_width || header.height > limits.max_height {
        return Err(DecodeError::DimensionLimit {
            width: header.width,
            height: header.height,
        });
    }
    let pixels = u64::from(header.width) * u64::from(header.height);
    if pixels > limits.max_pixels {
        return Err(DecodeError::PixelLimit {
            pixels,
            limit: limits.max_pixels,
        });
    }
    Ok(())
}

fn parse_png(bytes: &[u8]) -> Result<ImageHeader, DecodeError> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return Err(DecodeError::Malformed("missing PNG IHDR".into()));
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    Ok(ImageHeader {
        format: ImageFormat::Png,
        width,
        height,
    })
}

fn parse_gif(bytes: &[u8]) -> Result<ImageHeader, DecodeError> {
    if bytes.len() < 10 {
        return Err(DecodeError::Malformed("truncated GIF header".into()));
    }
    let width = u32::from(u16::from_le_bytes(bytes[6..8].try_into().unwrap()));
    let height = u32::from(u16::from_le_bytes(bytes[8..10].try_into().unwrap()));
    Ok(ImageHeader {
        format: ImageFormat::Gif,
        width,
        height,
    })
}

fn parse_bmp(bytes: &[u8]) -> Result<ImageHeader, DecodeError> {
    if bytes.len() < 26 {
        return Err(DecodeError::Malformed("truncated BMP header".into()));
    }
    let width = i32::from_le_bytes(bytes[18..22].try_into().unwrap()).unsigned_abs();
    let height = i32::from_le_bytes(bytes[22..26].try_into().unwrap()).unsigned_abs();
    Ok(ImageHeader {
        format: ImageFormat::Bmp,
        width,
        height,
    })
}

fn parse_jpeg(bytes: &[u8]) -> Result<ImageHeader, DecodeError> {
    let mut index = 2usize;
    while index + 4 <= bytes.len() {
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
        if marker == 0xD8 || marker == 0xD9 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if index + 2 > bytes.len() {
            break;
        }
        let length = usize::from(u16::from_be_bytes([bytes[index], bytes[index + 1]]));
        if length < 2 || index + length > bytes.len() {
            return Err(DecodeError::Malformed("invalid JPEG segment".into()));
        }
        let is_sof = matches!(
            marker,
            0xC0 | 0xC1
                | 0xC2
                | 0xC3
                | 0xC5
                | 0xC6
                | 0xC7
                | 0xC9
                | 0xCA
                | 0xCB
                | 0xCD
                | 0xCE
                | 0xCF
        );
        if is_sof {
            if length < 7 {
                return Err(DecodeError::Malformed("truncated JPEG SOF".into()));
            }
            let height = u32::from(u16::from_be_bytes([bytes[index + 3], bytes[index + 4]]));
            let width = u32::from(u16::from_be_bytes([bytes[index + 5], bytes[index + 6]]));
            return Ok(ImageHeader {
                format: ImageFormat::Jpeg,
                width,
                height,
            });
        }
        index += length;
    }
    Err(DecodeError::Malformed("missing JPEG SOF".into()))
}

fn parse_webp(bytes: &[u8]) -> Result<ImageHeader, DecodeError> {
    if bytes.len() < 30 {
        return Err(DecodeError::Malformed("truncated WebP header".into()));
    }
    match &bytes[12..16] {
        b"VP8X" => {
            let width = 1
                + u32::from(bytes[24])
                + (u32::from(bytes[25]) << 8)
                + (u32::from(bytes[26]) << 16);
            let height = 1
                + u32::from(bytes[27])
                + (u32::from(bytes[28]) << 8)
                + (u32::from(bytes[29]) << 16);
            Ok(ImageHeader {
                format: ImageFormat::Webp,
                width,
                height,
            })
        }
        b"VP8 " => {
            if bytes.len() < 30 {
                return Err(DecodeError::Malformed("truncated WebP VP8 header".into()));
            }
            let width = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let height = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            Ok(ImageHeader {
                format: ImageFormat::Webp,
                width,
                height,
            })
        }
        _ => Err(DecodeError::Unsupported("unsupported WebP chunk".into())),
    }
}

fn parse_ppm_header(bytes: &[u8]) -> Result<(ImageHeader, usize), DecodeError> {
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while tokens.len() < 4 && index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index < bytes.len() && bytes[index] == b'#' {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        let start = index;
        while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if start == index {
            break;
        }
        tokens.push(&bytes[start..index]);
    }
    if tokens.len() < 4 || tokens[0] != b"P6" {
        return Err(DecodeError::Malformed("invalid PPM header".into()));
    }
    let width = parse_token_u32(tokens[1])?;
    let height = parse_token_u32(tokens[2])?;
    let maxval = parse_token_u32(tokens[3])?;
    if maxval != 255 {
        return Err(DecodeError::Unsupported("PPM maxval must be 255".into()));
    }
    if index >= bytes.len() || !bytes[index].is_ascii_whitespace() {
        return Err(DecodeError::Malformed("PPM missing pixel separator".into()));
    }
    index += 1;
    Ok((
        ImageHeader {
            format: ImageFormat::Ppm,
            width,
            height,
        },
        index,
    ))
}

fn parse_token_u32(token: &[u8]) -> Result<u32, DecodeError> {
    std::str::from_utf8(token)
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .ok_or_else(|| DecodeError::Malformed("invalid numeric image header".into()))
}

/// Decode and generate a bounded thumbnail synchronously.
pub fn decode_thumbnail(bytes: &[u8], limits: &DecodeLimits) -> Result<Thumbnail, DecodeError> {
    let header = parse_image_header(bytes, limits)?;
    if header.format != ImageFormat::Ppm {
        return Ok(Thumbnail {
            format: header.format,
            source_width: header.width,
            source_height: header.height,
            width: header.width.min(limits.max_thumbnail_dimension),
            height: header.height.min(limits.max_thumbnail_dimension),
            pixels: Vec::new(),
        });
    }
    let (header, offset) = parse_ppm_header(bytes)?;
    let pixel_len = (header.width as usize)
        .checked_mul(header.height as usize)
        .and_then(|pixels| pixels.checked_mul(3))
        .ok_or_else(|| DecodeError::Malformed("PPM pixel size overflow".into()))?;
    if bytes.len() < offset + pixel_len {
        return Err(DecodeError::Malformed("truncated PPM pixels".into()));
    }
    let pixels = &bytes[offset..offset + pixel_len];
    let max_dim = limits.max_thumbnail_dimension.max(1);
    let scale = (max_dim as f64 / header.width as f64)
        .min(max_dim as f64 / header.height as f64)
        .min(1.0);
    let out_width = ((header.width as f64 * scale).round() as u32).max(1);
    let out_height = ((header.height as f64 * scale).round() as u32).max(1);
    let mut thumbnail = Vec::with_capacity((out_width * out_height * 3) as usize);
    for y in 0..out_height {
        let source_y = ((y as f64 * header.height as f64) / out_height as f64) as u32;
        for x in 0..out_width {
            let source_x = ((x as f64 * header.width as f64) / out_width as f64) as u32;
            let index = ((source_y * header.width + source_x) * 3) as usize;
            thumbnail.extend_from_slice(&pixels[index..index + 3]);
        }
    }
    Ok(Thumbnail {
        format: ImageFormat::Ppm,
        source_width: header.width,
        source_height: header.height,
        width: out_width,
        height: out_height,
        pixels: thumbnail,
    })
}

/// Decode and generate a thumbnail on a blocking worker thread so UI/state
/// threads never perform image work.
pub async fn decode_thumbnail_off_thread(
    bytes: Vec<u8>,
    limits: DecodeLimits,
) -> Result<Thumbnail, DecodeError> {
    tokio::task::spawn_blocking(move || decode_thumbnail(&bytes, &limits))
        .await
        .map_err(|error| DecodeError::Malformed(format!("decode worker failed: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ppm(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
        bytes.extend(std::iter::repeat_n(0x7F, (width * height * 3) as usize));
        bytes
    }

    #[test]
    fn malformed_and_oversized_images_fail_safely() {
        let limits = DecodeLimits::default();
        assert!(matches!(
            parse_image_header(b"not an image", &limits),
            Err(DecodeError::Unsupported(_))
        ));
        assert!(matches!(
            parse_image_header(b"\x89PNG\r\n\x1a\nshort", &limits),
            Err(DecodeError::Malformed(_))
        ));
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&9000u32.to_be_bytes());
        png[20..24].copy_from_slice(&16u32.to_be_bytes());
        assert!(matches!(
            parse_image_header(&png, &limits),
            Err(DecodeError::DimensionLimit { .. })
        ));
        let huge_pixels = vec![0u8; 24];
        let mut huge = huge_pixels;
        huge[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        huge[12..16].copy_from_slice(b"IHDR");
        huge[16..20].copy_from_slice(&8000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&8000u32.to_be_bytes());
        assert!(matches!(
            parse_image_header(&huge, &limits),
            Err(DecodeError::PixelLimit { .. })
        ));
        let tiny_limits = DecodeLimits {
            max_input_bytes: 4,
            ..limits
        };
        assert!(matches!(
            parse_image_header(&ppm(2, 2), &tiny_limits),
            Err(DecodeError::InputTooLarge { .. })
        ));
    }

    #[test]
    fn ppm_thumbnail_generation_scales_and_bounds_memory() {
        let limits = DecodeLimits {
            max_thumbnail_dimension: 2,
            ..DecodeLimits::default()
        };
        let bytes = ppm(4, 2);
        let thumb = decode_thumbnail(&bytes, &limits).unwrap();
        assert_eq!(thumb.format, ImageFormat::Ppm);
        assert_eq!(thumb.source_width, 4);
        assert_eq!(thumb.source_height, 2);
        assert_eq!((thumb.width, thumb.height), (2, 1));
        assert_eq!(thumb.pixels.len(), 6);
    }

    #[tokio::test]
    async fn off_thread_decode_rejects_bad_input() {
        let error = decode_thumbnail_off_thread(b"bad".to_vec(), DecodeLimits::default())
            .await
            .unwrap_err();
        assert!(matches!(error, DecodeError::Unsupported(_)));
    }
}
