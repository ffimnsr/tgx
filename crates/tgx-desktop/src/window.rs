//! Persisted window geometry with display clamping.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MIN_WIDTH: u32 = 480;
pub const MIN_HEIGHT: u32 = 360;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: 80,
            y: 80,
            width: 1024,
            height: 720,
            maximized: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl WindowState {
    /// Clamp saved geometry to the available displays.
    ///
    /// Invalid sizes fall back to defaults, oversized windows shrink to the
    /// chosen display, and off-screen positions snap inside that display.
    pub fn clamp_to_displays(self, displays: &[DisplayBounds]) -> Self {
        let mut state = self;
        if state.width == 0 || state.height == 0 {
            let defaults = Self::default();
            state.width = defaults.width;
            state.height = defaults.height;
        }
        let Some(display) = choose_display(&state, displays) else {
            state.width = state.width.max(MIN_WIDTH);
            state.height = state.height.max(MIN_HEIGHT);
            return state;
        };

        let max_width = display.width.max(1);
        let max_height = display.height.max(1);
        state.width = state.width.clamp(MIN_WIDTH.min(max_width), max_width);
        state.height = state.height.clamp(MIN_HEIGHT.min(max_height), max_height);
        let max_x = display.x + (display.width.saturating_sub(state.width)) as i32;
        let max_y = display.y + (display.height.saturating_sub(state.height)) as i32;
        state.x = state.x.clamp(display.x, max_x);
        state.y = state.y.clamp(display.y, max_y);
        state
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<WindowState>(&raw).ok())
            .map(|state| state.clamp_to_displays(&[]))
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let rendered = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temp = path.with_extension(format!(
            "tmp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos()
        ));
        fs::write(&temp, rendered)?;
        fs::rename(&temp, path)
    }
}

fn choose_display(state: &WindowState, displays: &[DisplayBounds]) -> Option<DisplayBounds> {
    if displays.is_empty() {
        return None;
    }
    let right = i64::from(state.x) + i64::from(state.width);
    let bottom = i64::from(state.y) + i64::from(state.height);
    displays
        .iter()
        .max_by_key(|display| {
            let dx0 = i64::from(state.x).max(i64::from(display.x));
            let dy0 = i64::from(state.y).max(i64::from(display.y));
            let dx1 = right.min(i64::from(display.x) + i64::from(display.width));
            let dy1 = bottom.min(i64::from(display.y) + i64::from(display.height));
            let overlap = (dx1 - dx0).max(0) * (dy1 - dy0).max(0);
            (
                overlap,
                std::cmp::Reverse(display.x),
                std::cmp::Reverse(display.y),
            )
        })
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(x: i32, y: i32, width: u32, height: u32) -> DisplayBounds {
        DisplayBounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn offscreen_restore_is_clamped_to_display() {
        let displays = [display(0, 0, 1920, 1080)];
        let saved = WindowState {
            x: 9000,
            y: -400,
            width: 1200,
            height: 900,
            maximized: true,
        };
        let clamped = saved.clamp_to_displays(&displays);
        assert_eq!(clamped.x, 720);
        assert_eq!(clamped.y, 0);
        assert_eq!(clamped.width, 1200);
        assert_eq!(clamped.height, 900);
        assert!(clamped.maximized);
    }

    #[test]
    fn oversized_window_and_zero_size_are_safe() {
        let displays = [display(0, 0, 1024, 768)];
        let clamped = WindowState {
            x: 0,
            y: 0,
            width: 5000,
            height: 4000,
            maximized: false,
        }
        .clamp_to_displays(&displays);
        assert_eq!(clamped.width, 1024);
        assert_eq!(clamped.height, 768);

        let zero = WindowState {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            maximized: false,
        }
        .clamp_to_displays(&displays);
        assert!(zero.width >= MIN_WIDTH && zero.width <= 1024);
        assert!(zero.height >= MIN_HEIGHT && zero.height <= 768);
    }

    #[test]
    fn roundtrip_and_invalid_file_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window-state.json");
        let state = WindowState {
            x: 120,
            y: 140,
            width: 1280,
            height: 800,
            maximized: true,
        };
        state.save(&path).unwrap();
        assert_eq!(WindowState::load(&path), state);

        fs::write(&path, b"not json").unwrap();
        assert_eq!(WindowState::load(&path), WindowState::default());
    }
}
