//! App/profile menu and settings entry routing.

use crate::i18n::MessageKey;
use crate::overlay::OverlayKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsSection {
    Account,
    Appearance,
    Notifications,
    PrivacySecurity,
    Contacts,
    DataStorage,
    Language,
    Network,
    About,
}

impl SettingsSection {
    pub const ALL: &'static [SettingsSection] = &[
        Self::Account,
        Self::Appearance,
        Self::Notifications,
        Self::PrivacySecurity,
        Self::Contacts,
        Self::DataStorage,
        Self::Language,
        Self::Network,
        Self::About,
    ];

    pub fn title_key(self) -> MessageKey {
        match self {
            Self::Account => MessageKey::SettingsAccount,
            Self::Appearance => MessageKey::SettingsAppearance,
            Self::Notifications => MessageKey::SettingsNotifications,
            Self::PrivacySecurity => MessageKey::SettingsPrivacy,
            Self::Contacts => MessageKey::SettingsContacts,
            Self::DataStorage => MessageKey::SettingsDataStorage,
            Self::Language => MessageKey::SettingsLanguage,
            Self::Network => MessageKey::SettingsNetwork,
            Self::About => MessageKey::SettingsAbout,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuAction {
    Profile,
    Settings,
    Accounts,
    Logout,
    ClearCache,
    About,
}

impl MenuAction {
    pub const ALL: &'static [MenuAction] = &[
        Self::Profile,
        Self::Settings,
        Self::Accounts,
        Self::Logout,
        Self::ClearCache,
        Self::About,
    ];

    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Profile => MessageKey::MainMenuProfile,
            Self::Settings => MessageKey::MainMenuSettings,
            Self::Accounts => MessageKey::MainMenuAccounts,
            Self::Logout => MessageKey::MainMenuLogout,
            Self::ClearCache => MessageKey::MainMenuClearCache,
            Self::About => MessageKey::MainMenuAbout,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem {
    pub action: MenuAction,
    pub label: MessageKey,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppMenu {
    pub open: bool,
    pub focused_index: usize,
}

impl AppMenu {
    pub fn items(&self) -> Vec<MenuItem> {
        MenuAction::ALL
            .iter()
            .map(|action| MenuItem {
                action: *action,
                label: action.label_key(),
                enabled: true,
            })
            .collect()
    }

    pub fn open(&mut self) {
        self.open = true;
        self.focused_index = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.focused_index = 0;
    }

    pub fn move_focus(&mut self, delta: i32) {
        let len = MenuAction::ALL.len() as i32;
        let next = (self.focused_index as i32 + delta).rem_euclid(len);
        self.focused_index = next as usize;
    }

    pub fn focused_action(&self) -> MenuAction {
        MenuAction::ALL[self.focused_index.min(MenuAction::ALL.len() - 1)]
    }

    pub fn activate(&mut self, action: MenuAction) -> MenuRoute {
        self.close();
        match action {
            MenuAction::Profile => MenuRoute::Overlay(OverlayKind::ProfileEditor),
            MenuAction::Settings => MenuRoute::Settings(SettingsSection::Account),
            MenuAction::Accounts => MenuRoute::Overlay(OverlayKind::AccountSwitcher),
            MenuAction::Logout => MenuRoute::LogoutPrompt,
            MenuAction::ClearCache => MenuRoute::Overlay(OverlayKind::ConfirmClearCache),
            MenuAction::About => MenuRoute::Settings(SettingsSection::About),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuRoute {
    Overlay(OverlayKind),
    Settings(SettingsSection),
    LogoutPrompt,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_actions_route_to_settings_account_and_overlays() {
        let mut menu = AppMenu::default();
        menu.open();
        assert!(menu.open);
        assert_eq!(menu.focused_action(), MenuAction::Profile);
        menu.move_focus(1);
        assert_eq!(menu.focused_action(), MenuAction::Settings);

        assert_eq!(
            menu.activate(MenuAction::Settings),
            MenuRoute::Settings(SettingsSection::Account)
        );
        assert!(!menu.open);
        assert_eq!(
            menu.activate(MenuAction::Profile),
            MenuRoute::Overlay(OverlayKind::ProfileEditor)
        );
        assert_eq!(
            menu.activate(MenuAction::Accounts),
            MenuRoute::Overlay(OverlayKind::AccountSwitcher)
        );
        assert_eq!(
            menu.activate(MenuAction::ClearCache),
            MenuRoute::Overlay(OverlayKind::ConfirmClearCache)
        );
        assert_eq!(menu.activate(MenuAction::Logout), MenuRoute::LogoutPrompt);
        assert_eq!(
            menu.activate(MenuAction::About),
            MenuRoute::Settings(SettingsSection::About)
        );
    }

    #[test]
    fn every_settings_section_has_a_title() {
        for section in SettingsSection::ALL {
            assert!(!section.title_key().id().is_empty());
        }
    }
}
