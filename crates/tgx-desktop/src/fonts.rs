//! Preferred UI font discovery.
//!
//! `iced` and `cosmic-text` load system fonts, but the generic `sans-serif`
//! fallback can resolve CJK glyphs to a Japanese or older fallback face. Pick a
//! high-quality Simplified Chinese sans family when one is installed and use it
//! consistently for every text weight, including chat bubbles.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use iced::font::Family;
use iced::Font;

/// Ordered `(font file, family name)` candidates for CJK-capable sans faces.
const LINUX_CANDIDATES: &[(&str, &str)] = &[
    (
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "Noto Sans CJK SC",
    ),
    (
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "Noto Sans CJK SC",
    ),
    (
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "Noto Sans CJK SC",
    ),
    (
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "Noto Sans CJK SC",
    ),
    (
        "/usr/share/fonts/noto-cjk/NotoSansSC-Regular.otf",
        "Noto Sans SC",
    ),
    (
        "/usr/share/fonts/opentype/noto/NotoSansSC-Regular.otf",
        "Noto Sans SC",
    ),
    (
        "/usr/share/fonts/adobe-source-han-sans/SourceHanSans.ttc",
        "Source Han Sans SC",
    ),
    (
        "/usr/share/fonts/opentype/adobe-source-han-sans/SourceHanSans.ttc",
        "Source Han Sans SC",
    ),
    (
        "/usr/share/fonts/opentype/adobe-source-han-sans/SourceHanSansSC-Regular.otf",
        "Source Han Sans SC",
    ),
    (
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "WenQuanYi Micro Hei",
    ),
    (
        "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
        "WenQuanYi Micro Hei",
    ),
];

const MACOS_CANDIDATES: &[(&str, &str)] = &[
    ("/System/Library/Fonts/PingFang.ttc", "PingFang SC"),
    (
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "Hiragino Sans GB",
    ),
    ("/System/Library/Fonts/STHeiti Light.ttc", "Heiti SC"),
];

const WINDOWS_CANDIDATES: &[(&str, &str)] = &[
    ("Fonts\\msyh.ttc", "Microsoft YaHei"),
    ("Fonts\\msyhbd.ttc", "Microsoft YaHei"),
    ("Fonts\\simhei.ttf", "SimHei"),
];

fn preferred_candidates() -> Vec<(PathBuf, &'static str)> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if cfg!(target_os = "windows") {
        let root = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        for (relative, family) in WINDOWS_CANDIDATES {
            candidates.push((root.join(relative), *family));
        }
        return candidates;
    }
    if cfg!(target_os = "macos") {
        for (path, family) in MACOS_CANDIDATES {
            candidates.push((PathBuf::from(path), *family));
            if let Some(home) = std::env::var_os("HOME") {
                let file = Path::new(path)
                    .file_name()
                    .map(PathBuf::from)
                    .unwrap_or_default();
                candidates.push((
                    PathBuf::from(home).join("Library/Fonts").join(file),
                    *family,
                ));
            }
        }
        return candidates;
    }
    for (path, family) in LINUX_CANDIDATES {
        candidates.push((PathBuf::from(path), *family));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        for (relative, family) in [
            (
                ".local/share/fonts/NotoSansCJK-Regular.ttc",
                "Noto Sans CJK SC",
            ),
            (".fonts/NotoSansCJK-Regular.ttc", "Noto Sans CJK SC"),
            (".local/share/fonts/SourceHanSans.ttc", "Source Han Sans SC"),
            (".fonts/SourceHanSans.ttc", "Source Han Sans SC"),
        ] {
            candidates.push((home.join(relative), family));
        }
    }
    candidates
}

fn pick_family(
    candidates: &[(PathBuf, &'static str)],
    exists: impl Fn(&Path) -> bool,
) -> Option<&'static str> {
    candidates
        .iter()
        .find_map(|(path, family)| exists(path).then_some(*family))
}

/// Installed preferred CJK-capable sans family, if one is available.
pub fn preferred_family_name() -> Option<&'static str> {
    static FAMILY: OnceLock<Option<&'static str>> = OnceLock::new();
    *FAMILY.get_or_init(|| pick_family(&preferred_candidates(), |path| path.is_file()))
}

/// Families whose bitmap color glyph tables cannot be rasterized by the
/// current text renderer. Leaving them first in fallback order makes emoji
/// render as blank glyphs.
const UNSUPPORTED_EMOJI_FAMILIES: &[&str] = &["Noto Color Emoji"];

/// Drop unsupported bitmap emoji faces from the global font database before
/// first shaping so cosmic-text falls through to monochrome/vector emoji fonts.
pub fn prepare_font_system() {
    let mut guard = iced::advanced::graphics::text::font_system()
        .write()
        .expect("write font system");
    let db = guard.raw().db_mut();
    let has_supported_emoji = db.faces().any(|face| {
        face.families.iter().any(|(name, _)| {
            name.to_ascii_lowercase().contains("emoji")
                && !UNSUPPORTED_EMOJI_FAMILIES
                    .iter()
                    .any(|family| name == family)
        })
    });
    if !has_supported_emoji {
        return;
    }
    let face_ids: Vec<_> = db
        .faces()
        .filter(|face| {
            face.families.iter().any(|(name, _)| {
                UNSUPPORTED_EMOJI_FAMILIES
                    .iter()
                    .any(|family| name == family)
            })
        })
        .map(|face| face.id)
        .collect();
    for face_id in face_ids {
        db.remove_face(face_id);
    }
}

/// Preferred UI family, falling back to generic sans-serif.
pub fn preferred_family() -> Family {
    match preferred_family_name() {
        Some(name) => Family::Name(name),
        None => Family::SansSerif,
    }
}

/// Base UI font using the preferred family and normal weight.
pub fn ui_font() -> Font {
    Font {
        family: preferred_family(),
        ..Font::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_picker_follows_declared_preference_order() {
        let candidates = vec![
            (PathBuf::from("/fonts/a.ttc"), "First Family"),
            (PathBuf::from("/fonts/b.ttc"), "Second Family"),
        ];
        assert_eq!(
            pick_family(&candidates, |path| path.ends_with("b.ttc")),
            Some("Second Family")
        );
        assert_eq!(
            pick_family(&candidates, |path| {
                path.ends_with("a.ttc") || path.ends_with("b.ttc")
            }),
            Some("First Family")
        );
        assert_eq!(pick_family(&candidates, |_| false), None);
    }

    #[test]
    fn ui_font_uses_selected_family_when_present() {
        let expected = preferred_family_name()
            .map(Family::Name)
            .unwrap_or(Family::SansSerif);
        assert_eq!(ui_font().family, expected);
    }
}
