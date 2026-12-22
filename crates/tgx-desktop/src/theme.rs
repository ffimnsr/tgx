//! Theme tokens and live system/light/dark switching.
//!
//! The palette is intentionally plain data so the future `iced` views can map
//! it to `iced::Theme` without re-deriving tokens per widget.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemTheme {
    #[default]
    Light,
    Dark,
}

impl SystemTheme {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Self::Dark,
            _ => Self::Light,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDirection {
    #[default]
    Ltr,
    Rtl,
}

/// WCAG relative luminance for an 0xRRGGBB color.
pub fn relative_luminance(color: u32) -> f64 {
    let channel = |shift: u32| -> f64 {
        let value = ((color >> shift) & 0xFF) as f64 / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// WCAG contrast ratio between two 0xRRGGBB colors.
pub fn contrast_ratio(foreground: u32, background: u32) -> f64 {
    let a = relative_luminance(foreground);
    let b = relative_luminance(background);
    let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorPalette {
    pub background: u32,
    pub surface: u32,
    pub surface_alt: u32,
    pub surface_hover: u32,
    pub border: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub accent: u32,
    pub chat_active: u32,
    pub rail_background: u32,
    pub rail_icon: u32,
    pub rail_active: u32,
    pub badge_muted: u32,
    pub bubble_incoming: u32,
    pub bubble_outgoing: u32,
    pub status_online: u32,
    pub status_offline: u32,
    pub status_error: u32,
    pub status_warning: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub colors: ColorPalette,
    /// Spacing scale: 4, 8, 12, 16, 24.
    pub spacing: [u32; 5],
    pub radius_small: u32,
    pub radius_medium: u32,
    pub radius_large: u32,
    pub control_height: u32,
    pub icon_size: u32,
    pub font_body: u32,
    pub font_title: u32,
    pub font_mono: u32,
}

impl ThemePalette {
    /// Minimum contrast pairs required by the accessibility checklist.
    pub fn contrast_pairs(&self) -> [(f64, f64, f64, f64); 4] {
        [
            (
                contrast_ratio(self.colors.text_primary, self.colors.background),
                4.5,
                contrast_ratio(self.colors.text_primary, self.colors.surface),
                4.5,
            ),
            (
                contrast_ratio(self.colors.text_secondary, self.colors.background),
                4.5,
                contrast_ratio(self.colors.text_secondary, self.colors.surface),
                4.5,
            ),
            (
                contrast_ratio(self.colors.accent, self.colors.surface),
                3.0,
                contrast_ratio(self.colors.accent, self.colors.background),
                3.0,
            ),
            (
                contrast_ratio(self.colors.status_error, self.colors.surface),
                3.0,
                contrast_ratio(self.colors.status_online, self.colors.surface),
                3.0,
            ),
        ]
    }

    pub fn contrast_ok(&self) -> bool {
        self.contrast_pairs()
            .iter()
            .all(|(a, min_a, b, min_b)| *a >= *min_a && *b >= *min_b)
    }

    pub fn for_theme(theme: ResolvedTheme) -> Self {
        match theme {
            ResolvedTheme::Light => Self {
                colors: ColorPalette {
                    background: 0xE6EBEE,
                    surface: 0xFFFF_FFFF,
                    surface_alt: 0xF1F3F5,
                    surface_hover: 0xF4F5F7,
                    border: 0xE4E7EB,
                    text_primary: 0x111827,
                    text_secondary: 0x5B6773,
                    accent: 0x2481CC,
                    chat_active: 0x419FD9,
                    rail_background: 0x293A4C,
                    rail_icon: 0x8FA1B3,
                    rail_active: 0x5EB5F7,
                    badge_muted: 0xBFC6CC,
                    bubble_incoming: 0xFFFF_FFFF,
                    bubble_outgoing: 0xEFFDDE,
                    status_online: 0x16A34A,
                    status_offline: 0x6C7883,
                    status_error: 0xDC2626,
                    status_warning: 0xD97706,
                },
                spacing: [4, 8, 12, 16, 24],
                radius_small: 4,
                radius_medium: 8,
                radius_large: 16,
                control_height: 36,
                icon_size: 20,
                font_body: 14,
                font_title: 18,
                font_mono: 13,
            },
            ResolvedTheme::Dark => Self {
                colors: ColorPalette {
                    background: 0x0E1621,
                    surface: 0x17212B,
                    surface_alt: 0x242F3D,
                    surface_hover: 0x202B36,
                    border: 0x1F2C3A,
                    text_primary: 0xF5F5F5,
                    text_secondary: 0x8A9AA9,
                    accent: 0x5EB5F7,
                    chat_active: 0x2B5278,
                    rail_background: 0x0E1621,
                    rail_icon: 0x6C7883,
                    rail_active: 0x5EB5F7,
                    badge_muted: 0x3E546A,
                    bubble_incoming: 0x182533,
                    bubble_outgoing: 0x2B5278,
                    status_online: 0x4ADE80,
                    status_offline: 0x7F91A4,
                    status_error: 0xF87171,
                    status_warning: 0xFBBF24,
                },
                spacing: [4, 8, 12, 16, 24],
                radius_small: 4,
                radius_medium: 8,
                radius_large: 16,
                control_height: 36,
                icon_size: 20,
                font_body: 14,
                font_title: 18,
                font_mono: 13,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThemeState {
    mode: ThemeMode,
    system: SystemTheme,
    accent: Option<u32>,
    wallpaper: Option<String>,
    font_scale_percent: u32,
    reduced_motion: bool,
    right_to_left: bool,
}

impl ThemeState {
    pub fn new(mode: ThemeMode) -> Self {
        Self {
            mode,
            system: SystemTheme::default(),
            accent: None,
            wallpaper: None,
            font_scale_percent: 100,
            reduced_motion: false,
            right_to_left: false,
        }
    }

    pub fn from_quick_settings(theme: &str, system: SystemTheme) -> Self {
        Self {
            mode: ThemeMode::parse(theme),
            system,
            accent: None,
            wallpaper: None,
            font_scale_percent: 100,
            reduced_motion: false,
            right_to_left: false,
        }
    }

    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
    }

    pub fn right_to_left(&self) -> bool {
        self.right_to_left
    }

    pub fn set_right_to_left(&mut self, rtl: bool) {
        self.right_to_left = rtl;
    }

    pub fn text_direction(&self) -> TextDirection {
        if self.right_to_left {
            TextDirection::Rtl
        } else {
            TextDirection::Ltr
        }
    }

    pub fn accent(&self) -> Option<u32> {
        self.accent
    }

    pub fn wallpaper(&self) -> Option<&str> {
        self.wallpaper.as_deref()
    }

    pub fn font_scale_percent(&self) -> u32 {
        self.font_scale_percent
    }

    pub fn set_accent(&mut self, accent: Option<u32>) {
        self.accent = accent;
    }

    pub fn set_wallpaper(&mut self, wallpaper: Option<String>) {
        self.wallpaper = wallpaper;
    }

    pub fn set_font_scale_percent(&mut self, percent: u32) {
        self.font_scale_percent = percent.clamp(75, 150);
    }

    pub fn mode(&self) -> ThemeMode {
        self.mode
    }

    pub fn system(&self) -> SystemTheme {
        self.system
    }

    pub fn resolved(&self) -> ResolvedTheme {
        match self.mode {
            ThemeMode::System => match self.system {
                SystemTheme::Light => ResolvedTheme::Light,
                SystemTheme::Dark => ResolvedTheme::Dark,
            },
            ThemeMode::Light => ResolvedTheme::Light,
            ThemeMode::Dark => ResolvedTheme::Dark,
        }
    }

    pub fn palette(&self) -> ThemePalette {
        let mut palette = ThemePalette::for_theme(self.resolved());
        if let Some(accent) = self.accent {
            palette.colors.accent = accent;
        }
        let scale = |value: u32| -> u32 {
            ((value as u64 * self.font_scale_percent as u64) / 100).max(1) as u32
        };
        palette.font_body = scale(palette.font_body);
        palette.font_title = scale(palette.font_title);
        palette.font_mono = scale(palette.font_mono);
        palette
    }

    /// Change the persisted mode. Returns true when the resolved palette changed.
    pub fn set_mode(&mut self, mode: ThemeMode) -> bool {
        let before = self.resolved();
        self.mode = mode;
        before != self.resolved()
    }

    /// Apply an OS theme event without a restart. Returns true when the
    /// resolved palette changed.
    pub fn on_os_theme_changed(&mut self, system: SystemTheme) -> bool {
        let before = self.resolved();
        self.system = system;
        before != self.resolved()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_theme_tracks_os_events_without_restart() {
        let mut state = ThemeState::new(ThemeMode::System);
        assert_eq!(state.resolved(), ResolvedTheme::Light);
        assert!(state.on_os_theme_changed(SystemTheme::Dark));
        assert_eq!(state.resolved(), ResolvedTheme::Dark);
        let dark = state.palette();
        assert!(!state.on_os_theme_changed(SystemTheme::Dark));
        assert_eq!(state.palette(), dark);
    }

    #[test]
    fn explicit_mode_overrides_os_theme() {
        let mut state = ThemeState::new(ThemeMode::Light);
        state.on_os_theme_changed(SystemTheme::Dark);
        assert_eq!(state.resolved(), ResolvedTheme::Light);
        assert!(state.set_mode(ThemeMode::Dark));
        assert_eq!(state.palette().colors.background, 0x0E1621);
    }

    #[test]
    fn palette_tokens_are_complete() {
        let palette = ThemePalette::for_theme(ResolvedTheme::Dark);
        assert_eq!(palette.spacing, [4, 8, 12, 16, 24]);
        assert!(palette.control_height > 0);
        assert_ne!(
            palette.colors.surface,
            ThemePalette::for_theme(ResolvedTheme::Light).colors.surface
        );
    }
}
