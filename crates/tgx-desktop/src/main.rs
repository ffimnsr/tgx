//! `tgx-desktop` application entry point.

mod desktop;

use std::path::PathBuf;

use tgx_core::session::resolve_config_path;
use tgx_desktop::window::WindowState;

use desktop::Desktop;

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
            ..Default::default()
        })
        .exit_on_close_request(false)
        .run()
}
