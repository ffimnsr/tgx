//! Settings framework: section registry, row registry, search, and navigation
//! history.

pub mod appearance;
pub mod persistence;
pub mod profile;

pub use appearance::AppearanceSettings;
pub use persistence::{PasscodeEntryState, StorageSettings};
pub use profile::ProfileEditorState;

use crate::i18n::MessageKey;
use crate::menu::SettingsSection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsRowId {
    Profile,
    Sessions,
    Theme,
    Accent,
    Wallpaper,
    FontScale,
    Notifications,
    Mute,
    Passcode,
    Cache,
    DownloadDir,
    Retention,
    Language,
    NetworkDeferred,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsRow {
    pub id: SettingsRowId,
    pub section: SettingsSection,
    pub label: MessageKey,
}

pub const SETTINGS_ROWS: &[SettingsRow] = &[
    SettingsRow {
        id: SettingsRowId::Profile,
        section: SettingsSection::Account,
        label: MessageKey::SettingsRowProfile,
    },
    SettingsRow {
        id: SettingsRowId::Sessions,
        section: SettingsSection::PrivacySecurity,
        label: MessageKey::SettingsRowSessions,
    },
    SettingsRow {
        id: SettingsRowId::Theme,
        section: SettingsSection::Appearance,
        label: MessageKey::SettingsRowTheme,
    },
    SettingsRow {
        id: SettingsRowId::Accent,
        section: SettingsSection::Appearance,
        label: MessageKey::SettingsRowAccent,
    },
    SettingsRow {
        id: SettingsRowId::Wallpaper,
        section: SettingsSection::Appearance,
        label: MessageKey::SettingsRowWallpaper,
    },
    SettingsRow {
        id: SettingsRowId::FontScale,
        section: SettingsSection::Appearance,
        label: MessageKey::SettingsRowFontScale,
    },
    SettingsRow {
        id: SettingsRowId::Notifications,
        section: SettingsSection::Notifications,
        label: MessageKey::SettingsRowNotifications,
    },
    SettingsRow {
        id: SettingsRowId::Mute,
        section: SettingsSection::Notifications,
        label: MessageKey::SettingsRowMute,
    },
    SettingsRow {
        id: SettingsRowId::Passcode,
        section: SettingsSection::PrivacySecurity,
        label: MessageKey::SettingsRowPasscode,
    },
    SettingsRow {
        id: SettingsRowId::Cache,
        section: SettingsSection::DataStorage,
        label: MessageKey::SettingsRowCache,
    },
    SettingsRow {
        id: SettingsRowId::DownloadDir,
        section: SettingsSection::DataStorage,
        label: MessageKey::SettingsRowDownloadDir,
    },
    SettingsRow {
        id: SettingsRowId::Retention,
        section: SettingsSection::DataStorage,
        label: MessageKey::SettingsRowRetention,
    },
    SettingsRow {
        id: SettingsRowId::Language,
        section: SettingsSection::Language,
        label: MessageKey::SettingsRowLanguage,
    },
    SettingsRow {
        id: SettingsRowId::NetworkDeferred,
        section: SettingsSection::Network,
        label: MessageKey::SettingsRowNetworkDeferred,
    },
    SettingsRow {
        id: SettingsRowId::About,
        section: SettingsSection::About,
        label: MessageKey::SettingsAbout,
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsSearchResult {
    pub section: SettingsSection,
    pub row: Option<SettingsRowId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsState {
    pub section: Option<SettingsSection>,
    pub query: String,
    pub selected_row: usize,
    pub status: Option<MessageKey>,
    history: Vec<SettingsSection>,
}

impl SettingsState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sections() -> &'static [SettingsSection] {
        SettingsSection::ALL
    }

    pub fn section_label(section: SettingsSection) -> MessageKey {
        match section {
            SettingsSection::Account => MessageKey::SettingsAccount,
            SettingsSection::Appearance => MessageKey::SettingsAppearance,
            SettingsSection::Notifications => MessageKey::SettingsNotifications,
            SettingsSection::PrivacySecurity => MessageKey::SettingsPrivacy,
            SettingsSection::Contacts => MessageKey::SettingsContacts,
            SettingsSection::DataStorage => MessageKey::SettingsDataStorage,
            SettingsSection::Language => MessageKey::SettingsLanguage,
            SettingsSection::Network => MessageKey::SettingsNetwork,
            SettingsSection::About => MessageKey::SettingsAbout,
        }
    }

    pub fn rows_for(section: SettingsSection) -> Vec<SettingsRow> {
        SETTINGS_ROWS
            .iter()
            .copied()
            .filter(|row| row.section == section)
            .collect()
    }

    pub fn open(&mut self, section: SettingsSection) {
        if let Some(current) = self.section {
            if current != section {
                self.history.push(current);
                if self.history.len() > 32 {
                    self.history.remove(0);
                }
            }
        }
        self.section = Some(section);
        self.selected_row = 0;
    }

    pub fn close(&mut self) {
        self.section = None;
        self.query.clear();
        self.selected_row = 0;
    }

    pub fn back(&mut self) -> bool {
        let Some(previous) = self.history.pop() else {
            return false;
        };
        self.section = Some(previous);
        self.selected_row = 0;
        true
    }

    pub fn history(&self) -> &[SettingsSection] {
        &self.history
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.selected_row = 0;
    }

    pub fn is_searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Search section titles and row labels using English fallback text plus
    /// stable identifiers (deterministic, case-insensitive).
    pub fn search(&self, query: &str) -> Vec<SettingsSearchResult> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        for section in SettingsSection::ALL {
            let section_text = Self::section_label(*section).english().to_ascii_lowercase();
            if section_text.contains(&needle) {
                results.push(SettingsSearchResult {
                    section: *section,
                    row: None,
                });
            }
            for row in Self::rows_for(*section) {
                let row_text = row.label.english().to_ascii_lowercase();
                if row_text.contains(&needle)
                    || format!("{:?}", row.id)
                        .to_ascii_lowercase()
                        .contains(&needle)
                {
                    results.push(SettingsSearchResult {
                        section: *section,
                        row: Some(row.id),
                    });
                }
            }
        }
        results
    }

    pub fn visible_rows(&self) -> Vec<SettingsRow> {
        let Some(section) = self.section else {
            return Vec::new();
        };
        if !self.is_searching() {
            return Self::rows_for(section);
        }
        let needle = self.query.trim().to_ascii_lowercase();
        Self::rows_for(section)
            .into_iter()
            .filter(|row| {
                row.label.english().to_ascii_lowercase().contains(&needle)
                    || format!("{:?}", row.id)
                        .to_ascii_lowercase()
                        .contains(&needle)
            })
            .collect()
    }

    pub fn select_next(&mut self) -> bool {
        let count = self.visible_rows().len();
        if count == 0 {
            return false;
        }
        self.selected_row = (self.selected_row + 1).min(count - 1);
        true
    }

    pub fn select_previous(&mut self) -> bool {
        let count = self.visible_rows().len();
        if count == 0 {
            return false;
        }
        self.selected_row = self.selected_row.saturating_sub(1);
        true
    }

    pub fn selected(&self) -> Option<SettingsRow> {
        let rows = self.visible_rows();
        rows.get(self.selected_row).copied()
    }

    pub fn activate_selected(&mut self) -> Option<SettingsRow> {
        self.selected()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_registry_search_and_navigation_history() {
        assert_eq!(SettingsState::sections().len(), 9);
        assert_eq!(
            SettingsState::rows_for(SettingsSection::Appearance).len(),
            4
        );
        let mut state = SettingsState::new();
        state.open(SettingsSection::Account);
        state.open(SettingsSection::Appearance);
        state.open(SettingsSection::DataStorage);
        assert_eq!(state.section, Some(SettingsSection::DataStorage));
        assert_eq!(
            state.history(),
            &[SettingsSection::Account, SettingsSection::Appearance]
        );
        assert!(state.back());
        assert_eq!(state.section, Some(SettingsSection::Appearance));
        assert!(state.back());
        assert_eq!(state.section, Some(SettingsSection::Account));
        assert!(!state.back());

        let results = state.search("theme");
        assert!(results
            .iter()
            .any(|result| result.row == Some(SettingsRowId::Theme)));
        assert!(state
            .search("sessions")
            .iter()
            .any(|result| result.row == Some(SettingsRowId::Sessions)));
        assert!(state.search("zzzz").is_empty());

        state.open(SettingsSection::Appearance);
        state.set_query("accent");
        let rows = state.visible_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, SettingsRowId::Accent);
        assert!(state.activate_selected().is_some());
    }
}
