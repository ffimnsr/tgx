//! App-level error boundary and startup recovery screen.

use std::path::PathBuf;

use crate::i18n::MessageKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupFailure {
    StoreCorrupt { backup_path: Option<PathBuf> },
    StoreOpen { detail: String },
    RuntimeStart { detail: String },
    Migration { detail: String },
}

impl StartupFailure {
    pub fn title_key(&self) -> MessageKey {
        match self {
            Self::StoreCorrupt { .. } => MessageKey::MainRecoveryStoreCorrupt,
            Self::StoreOpen { .. } | Self::Migration { .. } => MessageKey::MainRecoveryStoreOpen,
            Self::RuntimeStart { .. } => MessageKey::MainRecoveryRuntimeStart,
        }
    }

    pub fn detail(&self) -> &str {
        match self {
            Self::StoreCorrupt { .. } => "local cache database was corrupt",
            Self::StoreOpen { detail }
            | Self::RuntimeStart { detail }
            | Self::Migration { detail } => detail,
        }
    }

    pub fn backup_path(&self) -> Option<&PathBuf> {
        match self {
            Self::StoreCorrupt { backup_path } => backup_path.as_ref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryAction {
    Retry,
    Quit,
    ClearCache,
}

impl RecoveryAction {
    pub const ALL: &'static [RecoveryAction] = &[Self::Retry, Self::Quit, Self::ClearCache];

    pub fn label_key(self) -> MessageKey {
        match self {
            Self::Retry => MessageKey::Retry,
            Self::Quit => MessageKey::MainRecoveryQuit,
            Self::ClearCache => MessageKey::MainRecoveryClearCache,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryScreen {
    pub failure: StartupFailure,
    pub actions: Vec<RecoveryAction>,
    pub attempts: u32,
}

impl RecoveryScreen {
    pub fn new(failure: StartupFailure) -> Self {
        Self {
            failure,
            actions: RecoveryAction::ALL.to_vec(),
            attempts: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Retry,
    Quit,
    ClearCacheRequested,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_offers_retry_quit_and_clear_cache() {
        let screen = RecoveryScreen::new(StartupFailure::RuntimeStart {
            detail: "bind failed".into(),
        });
        assert_eq!(screen.actions, RecoveryAction::ALL);
        assert_eq!(
            screen.failure.title_key(),
            MessageKey::MainRecoveryRuntimeStart
        );
        for action in RecoveryAction::ALL {
            assert!(!action.label_key().id().is_empty());
        }
        let corrupt = StartupFailure::StoreCorrupt {
            backup_path: Some(PathBuf::from("/tmp/store-corrupt.db")),
        };
        assert_eq!(corrupt.title_key(), MessageKey::MainRecoveryStoreCorrupt);
    }
}
