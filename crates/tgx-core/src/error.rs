use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable, user-facing error categories shared by CLI, desktop, and store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCategory {
    Auth,
    Network,
    Permission,
    NotFound,
    Storage,
    Media,
    Internal,
}

impl ErrorCategory {
    /// Stable machine-readable category code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Network => "network",
            Self::Permission => "permission",
            Self::NotFound => "not_found",
            Self::Storage => "storage",
            Self::Media => "media",
            Self::Internal => "internal",
        }
    }

    /// CLI exit code for this category.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Auth => 3,
            Self::Permission => 4,
            Self::Storage => 5,
            Self::Network | Self::NotFound | Self::Media | Self::Internal => 1,
        }
    }

    /// Classify a human-readable error message into a stable category.
    pub fn classify_message(message: &str) -> Self {
        let normalized = message.to_ascii_lowercase();
        if contains_any(&normalized, AUTH_PATTERNS) {
            Self::Auth
        } else if contains_any(&normalized, PERMISSION_PATTERNS) {
            Self::Permission
        } else if contains_any(&normalized, STORAGE_PATTERNS) {
            Self::Storage
        } else if contains_any(&normalized, NOT_FOUND_PATTERNS) {
            Self::NotFound
        } else if contains_any(&normalized, MEDIA_PATTERNS) {
            Self::Media
        } else if contains_any(&normalized, NETWORK_PATTERNS) {
            Self::Network
        } else {
            Self::Internal
        }
    }
}

const AUTH_PATTERNS: &[&str] = &[
    "not logged in",
    "phone_code_invalid",
    "phone_code_expired",
    "phone_number_invalid",
    "phone_number_banned",
    "phone_number_flood",
    "phone_number_occupied",
    "phone_number_unoccupied",
    "api_id_invalid",
    "api_hash_invalid",
    "api_id_published_flood",
    "password_hash_invalid",
    "session_password_needed",
    "two-factor authentication failed",
    "session_revoked",
    "session_expired",
    "auth_key_unregistered",
    "auth key",
    "unauthorized",
    "already in use by another tgx process",
    "sign_up_required",
    "signup required",
];

const PERMISSION_PATTERNS: &[&str] = &[
    "access denied",
    "channel_private",
    "chat_admin_required",
    "invite_request_sent",
    "forbidden",
];

const STORAGE_PATTERNS: &[&str] = &[
    "temporary download file",
    "refusing to overwrite existing file",
    "database is locked",
    "sqlite",
    "disk full",
    "no space left",
    "permission denied",
    "read-only file system",
];

const NOT_FOUND_PATTERNS: &[&str] = &[
    "could not find a chat with id=",
    "username not found",
    "message id=",
    "not found",
    "peer id invalid",
    "invalid peer",
];

const MEDIA_PATTERNS: &[&str] = &[
    "this message does not contain downloadable media",
    "unsupported media type",
    "file_reference_expired",
    "file_reference_invalid",
    "download error",
];

const NETWORK_PATTERNS: &[&str] = &[
    "flood wait",
    "flood_wait",
    "rpc call fail",
    "timeout",
    "timed out",
    "connection reset",
    "connection aborted",
    "connection refused",
    "network",
    "temporarily unavailable",
    "transport",
    "broken pipe",
    "unexpected eof",
    "disconnected",
    "interrupted by peer",
];

fn contains_any(normalized: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|pattern| normalized.contains(pattern))
}

/// Typed core error with a stable category mapping.
#[derive(Debug, Error)]
pub enum CoreError {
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
}

impl CoreError {
    /// Build a typed error by classifying an error message.
    pub fn from_message(message: impl Into<String>) -> Self {
        let message = message.into();
        match ErrorCategory::classify_message(&message) {
            ErrorCategory::Auth => Self::Auth(message),
            ErrorCategory::Network => Self::Network(message),
            ErrorCategory::Permission => Self::Permission(message),
            ErrorCategory::NotFound => Self::NotFound(message),
            ErrorCategory::Storage => Self::Storage(message),
            ErrorCategory::Media => Self::Media(message),
            ErrorCategory::Internal => Self::Internal(message),
        }
    }

    pub fn category(&self) -> ErrorCategory {
        match self {
            Self::Auth(_) => ErrorCategory::Auth,
            Self::Network(_) => ErrorCategory::Network,
            Self::Permission(_) => ErrorCategory::Permission,
            Self::NotFound(_) => ErrorCategory::NotFound,
            Self::Storage(_) => ErrorCategory::Storage,
            Self::Media(_) => ErrorCategory::Media,
            Self::Internal(_) => ErrorCategory::Internal,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Auth(message)
            | Self::Network(message)
            | Self::Permission(message)
            | Self::NotFound(message)
            | Self::Storage(message)
            | Self::Media(message)
            | Self::Internal(message) => message,
        }
    }

    pub fn exit_code(&self) -> u8 {
        self.category().exit_code()
    }
}

/// Classify an `anyhow::Error` into a stable user-facing category.
pub fn classify_anyhow(error: &anyhow::Error) -> ErrorCategory {
    ErrorCategory::classify_message(&format!("{:#}", error))
}

/// Map a grammers sign-in error to a typed auth error.
pub fn auth_error_from_sign_in(error: &grammers_client::SignInError) -> CoreError {
    use grammers_client::SignInError;

    let message = match error {
        SignInError::SignUpRequired => "SIGN_UP_REQUIRED: sign up is required".to_string(),
        SignInError::PasswordRequired(_) => {
            "SESSION_PASSWORD_NEEDED: two-factor password required".to_string()
        }
        SignInError::InvalidCode => "PHONE_CODE_INVALID: invalid login code".to_string(),
        SignInError::InvalidPassword(_) => {
            "PASSWORD_HASH_INVALID: invalid two-factor password".to_string()
        }
        SignInError::Other(error) => error.to_string(),
    };
    CoreError::Auth(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_category_mapping_is_stable() {
        assert_eq!(ErrorCategory::Auth.code(), "auth");
        assert_eq!(ErrorCategory::Network.code(), "network");
        assert_eq!(ErrorCategory::Permission.code(), "permission");
        assert_eq!(ErrorCategory::NotFound.code(), "not_found");
        assert_eq!(ErrorCategory::Storage.code(), "storage");
        assert_eq!(ErrorCategory::Media.code(), "media");
        assert_eq!(ErrorCategory::Internal.code(), "internal");
    }

    #[test]
    fn test_auth_error_mapping() {
        assert_eq!(
            CoreError::from_message("PHONE_CODE_INVALID").category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            CoreError::from_message("rpc error 401: SESSION_REVOKED").category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            CoreError::from_message("AUTH_KEY_UNREGISTERED").category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            CoreError::from_message("Session 'x' is already in use by another tgx process.")
                .category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            auth_error_from_sign_in(&grammers_client::SignInError::InvalidCode).category(),
            ErrorCategory::Auth
        );
        assert_eq!(
            auth_error_from_sign_in(&grammers_client::SignInError::SignUpRequired).category(),
            ErrorCategory::Auth
        );
    }

    #[test]
    fn test_permission_and_storage_mapping() {
        assert_eq!(
            CoreError::from_message("CHANNEL_PRIVATE").category(),
            ErrorCategory::Permission
        );
        assert_eq!(
            CoreError::from_message("Refusing to overwrite existing file").category(),
            ErrorCategory::Storage
        );
        assert_eq!(ErrorCategory::Storage.exit_code(), 5);
        assert_eq!(ErrorCategory::Auth.exit_code(), 3);
        assert_eq!(ErrorCategory::Permission.exit_code(), 4);
    }

    #[test]
    fn test_network_and_media_mapping() {
        assert_eq!(
            CoreError::from_message("FLOOD_WAIT_12").category(),
            ErrorCategory::Network
        );
        assert_eq!(
            CoreError::from_message("FILE_REFERENCE_EXPIRED").category(),
            ErrorCategory::Media
        );
    }
}
