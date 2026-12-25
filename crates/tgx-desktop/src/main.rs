//! `tgx-desktop` application entry point.

mod desktop;

use desktop::Root;

fn main() -> iced::Result {
    let _ = dotenvy::dotenv();
    #[cfg(target_os = "linux")]
    silence_mesa_conformance_warning();
    tgx_desktop::fonts::prepare_font_system();
    iced::daemon(Root::boot, Root::update, Root::view)
        .title(Root::title)
        .default_font(tgx_desktop::fonts::ui_font())
        .theme(Root::theme)
        .subscription(Root::subscription)
        .run()
}

/// Mesa's Haswell Vulkan driver logs a conformance warning on startup.
/// It is informational; set Mesa's opt-out by default unless the user already
/// configured it explicitly.
#[cfg(target_os = "linux")]
fn silence_mesa_conformance_warning() {
    if should_set_mesa_conformance_warning(std::env::var_os("MESA_VK_IGNORE_CONFORMANCE_WARNING")) {
        std::env::set_var("MESA_VK_IGNORE_CONFORMANCE_WARNING", "1");
    }
}

#[cfg(target_os = "linux")]
fn should_set_mesa_conformance_warning(existing: Option<std::ffi::OsString>) -> bool {
    existing.is_none()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn mesa_warning_override_defaults_only_when_unset() {
        assert!(should_set_mesa_conformance_warning(None));
        assert!(!should_set_mesa_conformance_warning(Some("0".into())));
        assert!(!should_set_mesa_conformance_warning(Some("1".into())));
    }
}
