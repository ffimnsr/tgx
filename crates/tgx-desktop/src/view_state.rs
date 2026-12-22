//! Loading, empty, and blocking-error render states for main screens.

use crate::i18n::MessageKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneStatus {
    Loading {
        skeleton_rows: usize,
    },
    Empty {
        message: MessageKey,
    },
    Error {
        message: MessageKey,
        retryable: bool,
    },
    Ready,
}

impl PaneStatus {
    pub fn loading(skeleton_rows: usize) -> Self {
        Self::Loading { skeleton_rows }
    }

    pub fn empty(message: MessageKey) -> Self {
        Self::Empty { message }
    }

    pub fn error(message: MessageKey, retryable: bool) -> Self {
        Self::Error { message, retryable }
    }

    pub fn is_blocking(&self) -> bool {
        matches!(self, Self::Error { .. } | Self::Loading { .. })
    }

    pub fn message_key(&self) -> Option<MessageKey> {
        match self {
            Self::Empty { message } | Self::Error { message, .. } => Some(*message),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MainPane {
    FolderRail,
    ChatList,
    ChatPane,
    InfoPanel,
    Settings,
}

impl MainPane {
    pub const ALL: &'static [MainPane] = &[
        Self::FolderRail,
        Self::ChatList,
        Self::ChatPane,
        Self::InfoPanel,
        Self::Settings,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainScreenStates {
    pub folder_rail: PaneStatus,
    pub chat_list: PaneStatus,
    pub chat_pane: PaneStatus,
    pub info_panel: PaneStatus,
    pub settings: PaneStatus,
}

impl Default for MainScreenStates {
    fn default() -> Self {
        Self {
            folder_rail: PaneStatus::Ready,
            chat_list: PaneStatus::loading(8),
            chat_pane: PaneStatus::empty(MessageKey::MainChatEmpty),
            info_panel: PaneStatus::empty(MessageKey::MainInfoEmpty),
            settings: PaneStatus::Ready,
        }
    }
}

impl MainScreenStates {
    pub fn get(&self, pane: MainPane) -> &PaneStatus {
        match pane {
            MainPane::FolderRail => &self.folder_rail,
            MainPane::ChatList => &self.chat_list,
            MainPane::ChatPane => &self.chat_pane,
            MainPane::InfoPanel => &self.info_panel,
            MainPane::Settings => &self.settings,
        }
    }

    pub fn set(&mut self, pane: MainPane, status: PaneStatus) {
        match pane {
            MainPane::FolderRail => self.folder_rail = status,
            MainPane::ChatList => self.chat_list = status,
            MainPane::ChatPane => self.chat_pane = status,
            MainPane::InfoPanel => self.info_panel = status,
            MainPane::Settings => self.settings = status,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_main_screen_defines_loading_empty_and_error_rendering() {
        for pane in MainPane::ALL {
            let mut states = MainScreenStates::default();
            states.set(*pane, PaneStatus::loading(3));
            assert!(states.get(*pane).is_blocking());
            states.set(*pane, PaneStatus::empty(MessageKey::MainNoChats));
            assert_eq!(
                states.get(*pane).message_key(),
                Some(MessageKey::MainNoChats)
            );
            states.set(*pane, PaneStatus::error(MessageKey::Offline, true));
            assert!(matches!(
                states.get(*pane),
                PaneStatus::Error {
                    retryable: true,
                    ..
                }
            ));
            states.set(*pane, PaneStatus::Ready);
            assert!(!states.get(*pane).is_blocking());
        }
    }
}
