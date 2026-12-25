//! `tgx-desktop` application entry point.

mod desktop;

use desktop::Root;

fn main() -> iced::Result {
    let _ = dotenvy::dotenv();
    tgx_desktop::fonts::prepare_font_system();
    iced::daemon(Root::boot, Root::update, Root::view)
        .title(Root::title)
        .default_font(tgx_desktop::fonts::ui_font())
        .theme(Root::theme)
        .subscription(Root::subscription)
        .run()
}
