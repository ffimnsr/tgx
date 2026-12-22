//! Appearance settings: theme mode, accent, wallpaper, and font scale.

use serde::{Deserialize, Serialize};

use crate::theme::{ThemeMode, ThemeState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: String,
    pub accent: Option<u32>,
    pub wallpaper: Option<String>,
    pub font_scale_percent: u32,
    pub reduced_motion: bool,
    pub right_to_left: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            accent: None,
            wallpaper: None,
            font_scale_percent: 100,
            reduced_motion: false,
            right_to_left: false,
        }
    }
}

impl AppearanceSettings {
    pub fn theme_mode(&self) -> ThemeMode {
        ThemeMode::parse(&self.theme)
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        self.theme = mode.as_str().to_string();
    }

    pub fn set_accent(&mut self, accent: Option<u32>) {
        self.accent = accent;
    }

    pub fn set_wallpaper(&mut self, wallpaper: Option<String>) {
        self.wallpaper = wallpaper.filter(|value| !value.trim().is_empty());
    }

    pub fn set_font_scale_percent(&mut self, percent: u32) {
        self.font_scale_percent = percent.clamp(75, 150);
    }

    pub fn apply(&self, theme: &mut ThemeState) {
        theme.set_mode(self.theme_mode());
        theme.set_accent(self.accent);
        theme.set_wallpaper(self.wallpaper.clone());
        theme.set_font_scale_percent(self.font_scale_percent);
        theme.set_reduced_motion(self.reduced_motion);
        theme.set_right_to_left(self.right_to_left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ResolvedTheme;

    #[test]
    fn appearance_settings_apply_live_and_clamp_font_scale() {
        let mut settings = AppearanceSettings::default();
        let mut theme = ThemeState::new(ThemeMode::System);
        settings.set_theme(ThemeMode::Dark);
        settings.set_accent(Some(0xABCDEF));
        settings.set_wallpaper(Some("gradient".into()));
        settings.set_font_scale_percent(500);
        assert_eq!(settings.font_scale_percent, 150);
        settings.apply(&mut theme);
        assert_eq!(theme.mode(), ThemeMode::Dark);
        assert_eq!(theme.resolved(), ResolvedTheme::Dark);
        assert_eq!(theme.palette().colors.accent, 0xABCDEF);
        assert_eq!(theme.wallpaper(), Some("gradient"));
        assert!(theme.palette().font_body > 14);
        settings.set_font_scale_percent(1);
        assert_eq!(settings.font_scale_percent, 75);
        settings.set_wallpaper(Some("  ".into()));
        assert!(settings.wallpaper.is_none());
    }
}
