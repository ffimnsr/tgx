//! Passcode-encryption hooks for app-owned settings/cache payloads.
//!
//! # Limitation
//!
//! These hooks only encrypt app-owned payloads such as the settings file or
//! cached metadata blobs. The Telegram session database (including auth keys)
//! is owned by grammers and is **not** encrypted by this interface. Full
//! passcode encryption for settings, cache, and session is tracked in
//! TD-302/TD-303.
//!
//! The store does not ship a cryptographic implementation here; callers provide
//! a `PasscodeCipher` backed by a vetted library (for example
//! `chacha20poly1305` or `argon2` for key derivation).

use crate::error::{StoreError, StoreResult};

/// Interface implemented by a passcode-derived cipher.
pub trait PasscodeCipher: Send + Sync {
    fn encrypt(&self, plaintext: &[u8]) -> StoreResult<Vec<u8>>;
    fn decrypt(&self, ciphertext: &[u8]) -> StoreResult<Vec<u8>>;
}

/// Optional encryption hook applied to app-owned settings/cache payloads.
pub struct EncryptionHook {
    cipher: Option<Box<dyn PasscodeCipher>>,
}

impl Default for EncryptionHook {
    fn default() -> Self {
        Self::disabled()
    }
}

impl EncryptionHook {
    /// No encryption; payloads are passed through unchanged.
    pub fn disabled() -> Self {
        Self { cipher: None }
    }

    pub fn with_cipher(cipher: Box<dyn PasscodeCipher>) -> Self {
        Self {
            cipher: Some(cipher),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.cipher.is_some()
    }

    /// Encrypt an app-owned payload when enabled.
    pub fn protect(&self, payload: &[u8]) -> StoreResult<Vec<u8>> {
        match &self.cipher {
            Some(cipher) => cipher.encrypt(payload),
            None => Ok(payload.to_vec()),
        }
    }

    /// Decrypt an app-owned payload when enabled.
    pub fn unprotect(&self, payload: &[u8]) -> StoreResult<Vec<u8>> {
        match &self.cipher {
            Some(cipher) => cipher.decrypt(payload),
            None => Ok(payload.to_vec()),
        }
    }
}

/// Validate that a hook is configured before exposing encrypted flows.
pub fn require_enabled(hook: &EncryptionHook) -> StoreResult<()> {
    if hook.is_enabled() {
        Ok(())
    } else {
        Err(StoreError::Encryption(
            "passcode encryption hook is not configured".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestXor(u8);

    impl PasscodeCipher for TestXor {
        fn encrypt(&self, plaintext: &[u8]) -> StoreResult<Vec<u8>> {
            Ok(plaintext.iter().map(|b| b ^ self.0).collect())
        }

        fn decrypt(&self, ciphertext: &[u8]) -> StoreResult<Vec<u8>> {
            self.encrypt(ciphertext)
        }
    }

    #[test]
    fn test_disabled_hook_passes_through() {
        let hook = EncryptionHook::disabled();
        assert!(!hook.is_enabled());
        assert_eq!(hook.protect(b"plain").unwrap(), b"plain");
        assert_eq!(hook.unprotect(b"plain").unwrap(), b"plain");
        assert!(require_enabled(&hook).is_err());
    }

    #[test]
    fn test_cipher_hook_roundtrip() {
        let hook = EncryptionHook::with_cipher(Box::new(TestXor(0x5a)));
        assert!(hook.is_enabled());
        require_enabled(&hook).unwrap();
        let encrypted = hook.protect(b"settings-secret").unwrap();
        assert_ne!(encrypted, b"settings-secret");
        assert_eq!(hook.unprotect(&encrypted).unwrap(), b"settings-secret");
    }
}
