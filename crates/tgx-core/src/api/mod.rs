use crate::error::{CoreError, ErrorCategory};
pub use crate::model::RequestId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod commands;
pub mod events;
pub mod raw_tl;
pub mod raw_tl_admin;
pub mod raw_tl_auth;
pub mod raw_tl_bots;
mod raw_tl_call_convert;
pub mod raw_tl_calls;
pub mod raw_tl_contacts;
pub mod raw_tl_permissions;
pub mod raw_tl_reactions;
pub mod raw_tl_scheduled;
pub mod raw_tl_search;
pub mod raw_tl_stream;
pub mod search;

pub use commands::{Command, CommandEnvelope, HistoryDirection};
pub use events::{AuthState, ConnectionState, Event};
pub use search::{GlobalPeerKind, GlobalSearchFilter, PostsSearchFlood, SearchPage};

/// Alias used by runtime consumers; events are the normalized runtime output.
pub type RuntimeEvent = Event;

/// Bounded command channel capacity shared by runtime handles.
pub const COMMAND_CHANNEL_CAPACITY: usize = 64;
/// Bounded event channel capacity shared by runtime actors.
pub const EVENT_CHANNEL_CAPACITY: usize = 256;

/// Typed error crossing the command/event boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "category", content = "message", rename_all = "snake_case")]
pub enum ApiError {
    #[error("{0}")]
    Auth(String),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Permission(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Storage(String),
    #[error("{0}")]
    Media(String),
    #[error("{0}")]
    Internal(String),
    #[error("{0}")]
    Unsupported(String),
}

impl ApiError {
    pub fn category(&self) -> ErrorCategory {
        match self {
            Self::Auth(_) => ErrorCategory::Auth,
            Self::Network(_) => ErrorCategory::Network,
            Self::Permission(_) => ErrorCategory::Permission,
            Self::NotFound(_) => ErrorCategory::NotFound,
            Self::Storage(_) => ErrorCategory::Storage,
            Self::Media(_) => ErrorCategory::Media,
            Self::Internal(_) | Self::Unsupported(_) => ErrorCategory::Internal,
        }
    }

    pub fn unsupported(what: impl Into<String>) -> Self {
        Self::Unsupported(format!("Unsupported in MVP: {}", what.into()))
    }
}

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::Auth(message) => Self::Auth(message),
            CoreError::Network(message) => Self::Network(message),
            CoreError::Permission(message) => Self::Permission(message),
            CoreError::NotFound(message) => Self::NotFound(message),
            CoreError::Storage(message) => Self::Storage(message),
            CoreError::Media(message) => Self::Media(message),
            CoreError::Internal(message) => Self::Internal(message),
        }
    }
}

/// Transport-agnostic command/event boundary shared by the real runtime and fakes.
pub trait TelegramApi: Send {
    fn execute(&mut self, request_id: RequestId, command: Command) -> Result<(), ApiError>;
    fn poll_events(&mut self, max: usize) -> Vec<Event>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_api_error_category_mapping() {
        assert_eq!(ApiError::Auth("x".into()).category(), ErrorCategory::Auth);
        assert_eq!(
            ApiError::unsupported("SignUp").category(),
            ErrorCategory::Internal
        );
    }

    #[test]
    fn test_api_error_serialization() {
        let error = ApiError::Network("timeout".to_string());
        let json = serde_json::to_string(&error).unwrap();
        let decoded: ApiError = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, error);
    }
}
