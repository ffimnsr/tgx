//! `tgx-desktop` application entry point.

mod desktop;

use std::path::PathBuf;

use tgx_core::session::resolve_config_path;
use tgx_desktop::window::WindowState;

use desktop::Desktop;

const APP_ICON_BYTES: &[u8] = include_bytes!("../assets/tgx.png");

fn app_icon() -> Option<iced::window::Icon> {
    let decoded = image::load_from_memory(APP_ICON_BYTES).ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    iced::window::icon::from_rgba(decoded.into_raw(), width, height).ok()
}

fn main() -> iced::Result {
    let _ = dotenvy::dotenv();
    tgx_desktop::fonts::prepare_font_system();
    let config_path = resolve_config_path().unwrap_or_else(|_| PathBuf::from("config.toml"));
    let window_state = WindowState::load(&config_path.with_file_name("window-state.json"));
    let (min_width, min_height) = Desktop::min_window_size();

    iced::application(Desktop::boot, Desktop::update, Desktop::view)
        .title(Desktop::title)
        .default_font(tgx_desktop::fonts::ui_font())
        .theme(Desktop::theme)
        .subscription(Desktop::subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(window_state.width as f32, window_state.height as f32),
            min_size: Some(iced::Size::new(min_width as f32, min_height as f32)),
            icon: app_icon(),
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "tgx".to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .exit_on_close_request(false)
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_app_icon_decodes_to_window_icon() {
        let decoded = image::load_from_memory(APP_ICON_BYTES).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (256, 256));
        assert_eq!(decoded.get_pixel(128, 16).0, [0xE1, 0x1D, 0x48, 0xFF]);
        assert!(app_icon().is_some());
    }
}
